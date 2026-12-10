use crate::cloud::service::CloudService;
use crate::commands::AuthSession;
use crate::db::DatabaseManager;
use crate::sync::models::*;
use crate::sync::outbox::OutboxRepository;
use crate::sync::service::SyncService;
use crate::sync::worker::{get_global_sync_worker, SyncWorker, WorkerTickResult};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::State;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCustomerWithSyncInput {
    pub name: String,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub merchant_account_id: String,
    pub business_id: String,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCustomerWithSyncResult {
    pub customer_id: String,
    pub name: String,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub event_id: String,
    pub outbox_status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncCycleResult {
    pub pushed_count: usize,
    pub duplicate_count: usize,
    pub rejected_count: usize,
    pub conflicts_detected: usize,
    pub pulled_count: usize,
    pub applied_count: usize,
    pub next_cursor: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveConflictInput {
    pub conflict_id: String,
    pub resolution_status: ConflictResolutionStatus,
    pub resolution_payload: Option<String>,
    pub resolved_by: String,
}

// ================================================================================================
// TESTABLE INNER FUNCTIONS
// ================================================================================================

/// Atomically creates a customer in SQLite and queues the change in the local sync outbox.
/// Strictly enforces that the business mutation and outbox record commit together or fail together.
pub fn sync_create_customer_inner(
    db: &DatabaseManager,
    input: CreateCustomerWithSyncInput,
) -> Result<CreateCustomerWithSyncResult, String> {
    let trimmed_name = input.name.trim();
    if trimmed_name.is_empty() {
        return Err("Customer name cannot be empty".to_string());
    }

    let customer_id = format!(
        "cust_{}_{}",
        trimmed_name.to_lowercase().replace(' ', "_"),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()
    );

    let event_id = format!("evt_{}", uuid_string());
    let now = format!("{:?}", SystemTime::now());

    let payload = CustomerSyncPayload {
        id: customer_id.clone(),
        name: trimmed_name.to_string(),
        phone: input.phone.clone(),
        address: input.address.clone(),
        current_credit_cents: 0,
        is_active: true,
        version: 1,
        created_at: now.clone(),
        updated_at: now.clone(),
    };

    let payload_json = serde_json::to_string(&payload)
        .map_err(|e| format!("Failed to serialize payload: {}", e))?;

    let sync_event = SyncEvent {
        event_id: event_id.clone(),
        merchant_account_id: input.merchant_account_id.clone(),
        business_id: input.business_id.clone(),
        device_id: input.device_id.clone(),
        origin_device_id: input.device_id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: customer_id.clone(),
        operation: SyncOperation::Create,
        payload: payload_json,
        schema_version: 1,
        sequence_number: None,
        created_at: now.clone(),
    };

    let mut res: Result<CreateCustomerWithSyncResult, String> = Err("Database error".to_string());

    let _ = db.with_connection(|conn| {
        // Rusqlite with_connection can execute immediate statements within a transaction block
        if let Err(e) = conn.execute("BEGIN IMMEDIATE", []) {
            res = Err(e.to_string());
            return Ok(());
        }

        let inner_res = (|| -> Result<(), rusqlite::Error> {
            // 1. Update business operational state (customers table)
            conn.execute(
                "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 0, 1, ?5, ?5)",
                params![customer_id, trimmed_name, input.phone, input.address, now],
            )?;

            // 2. Insert outbox entry
            let outbox_id = format!("obx_{}", uuid_string());
            conn.execute(
                "INSERT INTO sync_outbox (
                    id, event_id, merchant_account_id, business_id, device_id,
                    entity_type, entity_id, operation, payload, status,
                    retry_count, last_error, created_at, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'PENDING', 0, NULL, ?10, ?10)",
                params![
                    outbox_id,
                    sync_event.event_id,
                    sync_event.merchant_account_id,
                    sync_event.business_id,
                    sync_event.device_id,
                    sync_event.entity_type,
                    sync_event.entity_id,
                    sync_event.operation.as_str(),
                    sync_event.payload,
                    now,
                ],
            )?;

            Ok(())
        })();

        match inner_res {
            Ok(()) => {
                if let Err(e) = conn.execute("COMMIT", []) {
                    res = Err(e.to_string());
                } else {
                    res = Ok(CreateCustomerWithSyncResult {
                        customer_id,
                        name: trimmed_name.to_string(),
                        phone: input.phone,
                        address: input.address,
                        event_id,
                        outbox_status: "PENDING".to_string(),
                    });
                }
            }
            Err(e) => {
                let _ = conn.execute("ROLLBACK", []);
                res = Err(e.to_string());
            }
        }

        Ok(())
    });

    res
}

/// Executes a complete client sync cycle:
/// 1. Pushes pending outbox events to cloud
/// 2. Updates outbox status to ACKNOWLEDGED upon cloud receipt
/// 3. Pulls remote updates since local cursor
/// 4. Materializes remote changes to local SQLite database
/// 5. Advances local pull cursor
pub fn sync_run_cycle_inner(
    db: &DatabaseManager,
    token: &str,
) -> Result<SyncCycleResult, String> {
    let sync_service = SyncService::new();
    let cloud_service = CloudService::new();

    let mut res: Result<SyncCycleResult, String> = Err("Database error".to_string());

    let _ = db.with_connection(|conn| {
        // Validate Cloud Session
        let ctx = match cloud_service.validate_session(conn, token) {
            Ok(c) => c,
            Err(e) => {
                res = Err(format!("Session validation failed: {}", e));
                return Ok(());
            }
        };

        // 1. Read pending outbox events
        let pending_entries = match OutboxRepository::get_pending_outbox_events(conn, &ctx.merchant_account.id, 100) {
            Ok(p) => p,
            Err(e) => {
                res = Err(e.to_string());
                return Ok(());
            }
        };

        let mut pushed_count = 0;
        let mut duplicate_count = 0;
        let mut rejected_count = 0;
        let mut conflicts_detected = 0;

        if !pending_entries.is_empty() {
            let events_to_push: Vec<SyncEvent> = pending_entries
                .iter()
                .map(|e| SyncEvent {
                    event_id: e.event_id.clone(),
                    merchant_account_id: e.merchant_account_id.clone(),
                    business_id: e.business_id.clone(),
                    device_id: e.device_id.clone(),
                    origin_device_id: e.device_id.clone(),
                    entity_type: e.entity_type.clone(),
                    entity_id: e.entity_id.clone(),
                    operation: e.operation,
                    payload: e.payload.clone(),
                    schema_version: 1,
                    sequence_number: None,
                    created_at: e.created_at.clone(),
                })
                .collect();

            let push_req = SyncPushRequest {
                events: events_to_push,
                device_id: ctx.device.id.clone(),
                cursor: None,
                schema_version: Some(1),
            };

            // Transition to IN_FLIGHT
            let event_ids: Vec<String> = pending_entries.iter().map(|e| e.event_id.clone()).collect();
            if let Err(e) = OutboxRepository::mark_in_flight(conn, &event_ids) {
                res = Err(e.to_string());
                return Ok(());
            }

            match sync_service.process_push(conn, &ctx, push_req) {
                Ok(resp) => {
                    pushed_count = resp.accepted_events.len();
                    duplicate_count = resp.duplicate_events.len();
                    rejected_count = resp.rejected_events.len();
                    conflicts_detected = resp.conflicts.len();

                    // Mark accepted and duplicate events as ACKNOWLEDGED
                    let mut ack_ids = resp.accepted_events;
                    ack_ids.extend(resp.duplicate_events);
                    if !ack_ids.is_empty() {
                        let _ = OutboxRepository::mark_acknowledged(conn, &ack_ids);
                    }

                    // Mark rejected events as FAILED
                    for rej in resp.rejected_events {
                        let _ = OutboxRepository::mark_failed(conn, &[rej.event_id], &rej.reason);
                    }
                }
                Err(err) => {
                    // Network / server failure: revert in-flight events to FAILED with retry count incremented
                    let _ = OutboxRepository::mark_failed(conn, &event_ids, &err.to_string());
                }
            }
        }

        // 2. Pull remote events since local cursor
        let local_cursor = match OutboxRepository::get_local_pull_cursor(conn, &ctx.merchant_account.id) {
            Ok(c) => c,
            Err(e) => {
                res = Err(e.to_string());
                return Ok(());
            }
        };

        let pull_resp = match sync_service.process_pull(conn, &ctx, local_cursor, Some(100)) {
            Ok(p) => p,
            Err(e) => {
                res = Err(e.to_string());
                return Ok(());
            }
        };

        let pulled_count = pull_resp.events.len();

        // 3. Apply pulled events locally
        let applied_count = match sync_service.apply_pulled_events_locally(conn, &pull_resp.events, &ctx.device.id) {
            Ok(a) => a,
            Err(e) => {
                res = Err(e.to_string());
                return Ok(());
            }
        };

        // 4. Update local pull cursor
        if pull_resp.next_cursor > local_cursor {
            let _ = OutboxRepository::set_local_pull_cursor(conn, &ctx.merchant_account.id, pull_resp.next_cursor);
        }

        res = Ok(SyncCycleResult {
            pushed_count,
            duplicate_count,
            rejected_count,
            conflicts_detected,
            pulled_count,
            applied_count,
            next_cursor: pull_resp.next_cursor,
        });

        Ok(())
    });

    res
}

pub fn sync_push_events_inner(
    db: &DatabaseManager,
    token: &str,
    req: SyncPushRequest,
) -> Result<SyncPushResponse, String> {
    let sync_service = SyncService::new();
    let cloud_service = CloudService::new();

    let mut res: Result<SyncPushResponse, String> = Err("Database error".to_string());
    let _ = db.with_connection(|conn| {
        let ctx = match cloud_service.validate_session(conn, token) {
            Ok(c) => c,
            Err(e) => {
                res = Err(format!("Unauthorized: {}", e));
                return Ok(());
            }
        };
        res = sync_service.process_push(conn, &ctx, req).map_err(|e| e.to_string());
        Ok(())
    });
    res
}

pub fn sync_pull_events_inner(
    db: &DatabaseManager,
    token: &str,
    cursor: i64,
    limit: Option<usize>,
) -> Result<SyncPullResponse, String> {
    let sync_service = SyncService::new();
    let cloud_service = CloudService::new();

    let mut res: Result<SyncPullResponse, String> = Err("Database error".to_string());
    let _ = db.with_connection(|conn| {
        let ctx = match cloud_service.validate_session(conn, token) {
            Ok(c) => c,
            Err(e) => {
                res = Err(format!("Unauthorized: {}", e));
                return Ok(());
            }
        };
        res = sync_service.process_pull(conn, &ctx, cursor, limit).map_err(|e| e.to_string());
        Ok(())
    });
    res
}

pub fn sync_get_status_inner(
    db: &DatabaseManager,
    token: &str,
) -> Result<SyncStatusDto, String> {
    let sync_service = SyncService::new();
    let cloud_service = CloudService::new();

    let mut res: Result<SyncStatusDto, String> = Err("Database error".to_string());
    let _ = db.with_connection(|conn| {
        let ctx = match cloud_service.validate_session(conn, token) {
            Ok(c) => c,
            Err(e) => {
                res = Err(format!("Unauthorized: {}", e));
                return Ok(());
            }
        };
        res = sync_service.get_status(conn, &ctx).map_err(|e| e.to_string());
        Ok(())
    });
    res
}

pub fn sync_resolve_conflict_inner(
    db: &DatabaseManager,
    token: &str,
    input: ResolveConflictInput,
) -> Result<(), String> {
    let cloud_service = CloudService::new();

    let mut res: Result<(), String> = Err("Database error".to_string());
    let _ = db.with_connection(|conn| {
        let ctx = match cloud_service.validate_session(conn, token) {
            Ok(c) => c,
            Err(e) => {
                res = Err(format!("Unauthorized: {}", e));
                return Ok(());
            }
        };

        let now = format!("{:?}", SystemTime::now());

        // Fetch existing conflict
        let conflict_row = conn.query_row(
            "SELECT entity_id, local_payload, remote_payload FROM sync_conflicts WHERE id = ?1 AND merchant_account_id = ?2",
            params![input.conflict_id, ctx.merchant_account.id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?)),
        );

        let (entity_id, _local_payload_str, remote_payload_str) = match conflict_row {
            Ok(r) => r,
            Err(e) => {
                res = Err(format!("Conflict not found: {}", e));
                return Ok(());
            }
        };

        match input.resolution_status {
            ConflictResolutionStatus::ResolvedRemote => {
                // Apply cloud version into local SQLite table
                if let Some(rem_str) = remote_payload_str {
                    if let Ok(cust) = serde_json::from_str::<CustomerSyncPayload>(&rem_str) {
                        let _ = conn.execute(
                            "UPDATE customers SET
                                name = ?1,
                                phone = ?2,
                                address = ?3,
                                current_credit_cents = ?4,
                                is_active = ?5,
                                updated_at = ?6
                             WHERE id = ?7",
                            params![
                                cust.name,
                                cust.phone,
                                cust.address,
                                cust.current_credit_cents,
                                if cust.is_active { 1 } else { 0 },
                                now,
                                entity_id,
                            ],
                        );
                    }
                }
            }
            ConflictResolutionStatus::ResolvedMerged => {
                // Apply merged version into local SQLite table and queue sync outbox event
                if let Some(merged_str) = &input.resolution_payload {
                    if let Ok(cust) = serde_json::from_str::<CustomerSyncPayload>(merged_str) {
                        let _ = conn.execute(
                            "UPDATE customers SET
                                name = ?1,
                                phone = ?2,
                                address = ?3,
                                current_credit_cents = ?4,
                                is_active = ?5,
                                updated_at = ?6
                             WHERE id = ?7",
                            params![
                                cust.name,
                                cust.phone,
                                cust.address,
                                cust.current_credit_cents,
                                if cust.is_active { 1 } else { 0 },
                                now,
                                entity_id,
                            ],
                        );

                        // Queue an outbox event so cloud receives the merged customer state
                        let evt_id = format!("evt_{}", uuid_string());
                        let sync_evt = SyncEvent {
                            event_id: evt_id,
                            merchant_account_id: ctx.merchant_account.id.clone(),
                            business_id: ctx.business.id.clone(),
                            device_id: ctx.device.id.clone(),
                            origin_device_id: ctx.device.id.clone(),
                            entity_type: "CUSTOMER".to_string(),
                            entity_id: entity_id.clone(),
                            operation: SyncOperation::Update,
                            payload: merged_str.clone(),
                            schema_version: 1,
                            sequence_number: None,
                            created_at: now.clone(),
                        };
                        let _ = OutboxRepository::record_outbox_event(conn, &sync_evt);
                    }
                }
            }
            ConflictResolutionStatus::ResolvedLocal => {
                // Keep local SQLite version unchanged
            }
            ConflictResolutionStatus::Unresolved => {}
        }

        res = conn.execute(
            "UPDATE sync_conflicts SET
                resolution_status = ?1,
                resolution_payload = ?2,
                resolved_at = ?3,
                resolved_by = ?4
             WHERE id = ?5 AND merchant_account_id = ?6",
            params![
                input.resolution_status.as_str(),
                input.resolution_payload,
                now,
                input.resolved_by,
                input.conflict_id,
                ctx.merchant_account.id,
            ],
        )
        .map(|_| ())
        .map_err(|e| e.to_string());

        Ok(())
    });
    res
}

pub fn sync_list_conflicts_inner(
    db: &DatabaseManager,
    token: &str,
) -> Result<Vec<ConflictDetailDto>, String> {
    let cloud_service = CloudService::new();
    let mut res: Result<Vec<ConflictDetailDto>, String> = Err("Database error".to_string());

    let _ = db.with_connection(|conn| {
        let ctx = match cloud_service.validate_session(conn, token) {
            Ok(c) => c,
            Err(e) => {
                res = Err(format!("Unauthorized: {}", e));
                return Ok(());
            }
        };

        let mut stmt = match conn.prepare(
            "SELECT c.id, c.entity_type, c.entity_id, c.detected_at, c.resolution_status,
                    c.local_payload, c.remote_payload,
                    COALESCE(cust.name, 'Customer') as customer_name
             FROM sync_conflicts c
             LEFT JOIN customers cust ON cust.id = c.entity_id
             WHERE c.merchant_account_id = ?1
             ORDER BY c.detected_at DESC"
        ) {
            Ok(s) => s,
            Err(e) => {
                res = Err(e.to_string());
                return Ok(());
            }
        };

        let rows = stmt.query_map(params![ctx.merchant_account.id], |row| {
            let conflict_id: String = row.get(0)?;
            let entity_type: String = row.get(1)?;
            let entity_id: String = row.get(2)?;
            let detected_at: String = row.get(3)?;
            let status_str: String = row.get(4)?;
            let local_payload_raw: Option<String> = row.get(5)?;
            let remote_payload_raw: Option<String> = row.get(6)?;
            let customer_name: String = row.get(7)?;

            let resolution_status = ConflictResolutionStatus::from_str(&status_str)
                .unwrap_or(ConflictResolutionStatus::Unresolved);

            let local_cust: Option<CustomerSyncPayload> = local_payload_raw
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok());
            let remote_cust: Option<CustomerSyncPayload> = remote_payload_raw
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok());

            let display_name = local_cust.as_ref().map(|c| c.name.clone())
                .or_else(|| remote_cust.as_ref().map(|c| c.name.clone()))
                .unwrap_or(customer_name);

            let local_change = local_cust.as_ref().map(|c| {
                format!("Name: {}, Phone: {}", c.name, c.phone.as_deref().unwrap_or("None"))
            }).unwrap_or_else(|| "Local modification".to_string());

            let cloud_change = remote_cust.as_ref().map(|c| {
                format!("Name: {}, Phone: {}", c.name, c.phone.as_deref().unwrap_or("None"))
            }).unwrap_or_else(|| "Cloud incoming modification".to_string());

            Ok(ConflictDetailDto {
                conflict_id,
                entity_type,
                entity_id,
                customer_name: display_name,
                local_change,
                cloud_change,
                local_payload: local_cust,
                remote_payload: remote_cust,
                detected_at,
                resolution_status,
            })
        });

        match rows {
            Ok(mapped) => {
                let mut list = Vec::new();
                for item in mapped {
                    if let Ok(c) = item {
                        list.push(c);
                    }
                }
                res = Ok(list);
            }
            Err(e) => {
                res = Err(e.to_string());
            }
        }

        Ok(())
    });

    res
}

pub fn sync_get_device_statuses_inner(
    db: &DatabaseManager,
    token: &str,
) -> Result<Vec<DeviceSyncStatusDto>, String> {
    let cloud_service = CloudService::new();
    let mut res: Result<Vec<DeviceSyncStatusDto>, String> = Err("Database error".to_string());

    let _ = db.with_connection(|conn| {
        let ctx = match cloud_service.validate_session(conn, token) {
            Ok(c) => c,
            Err(e) => {
                res = Err(format!("Unauthorized: {}", e));
                return Ok(());
            }
        };

        let mut stmt = match conn.prepare(
            "SELECT d.id, d.device_name, d.device_type, d.status, d.last_seen_at, c.updated_at
             FROM cloud_devices d
             LEFT JOIN cloud_sync_cursors c ON c.merchant_account_id = d.merchant_account_id AND c.device_id = d.id
             WHERE d.merchant_account_id = ?1
             ORDER BY d.device_name ASC"
        ) {
            Ok(s) => s,
            Err(e) => {
                res = Err(e.to_string());
                return Ok(());
            }
        };

        let rows = stmt.query_map(params![ctx.merchant_account.id], |row| {
            let device_id: String = row.get(0)?;
            let device_name: String = row.get(1)?;
            let device_type: String = row.get(2)?;
            let status: String = row.get(3)?;
            let last_seen_at: Option<String> = row.get(4)?;
            let last_sync_at: Option<String> = row.get(5)?;

            let sync_health = if status == "REVOKED" {
                "REVOKED".to_string()
            } else if last_sync_at.is_some() || last_seen_at.is_some() {
                "HEALTHY".to_string()
            } else {
                "OFFLINE".to_string()
            };

            Ok(DeviceSyncStatusDto {
                device_id,
                device_name,
                device_type,
                last_seen_at,
                last_sync_at,
                sync_health,
            })
        });

        match rows {
            Ok(mapped) => {
                let mut list = Vec::new();
                for item in mapped {
                    if let Ok(d) = item {
                        list.push(d);
                    }
                }
                res = Ok(list);
            }
            Err(e) => {
                res = Err(e.to_string());
            }
        }

        Ok(())
    });

    res
}

pub fn control_center_get_merchant_sync_observability_inner(
    db: &DatabaseManager,
    admin_token: &str,
    merchant_id: &str,
) -> Result<MerchantSyncObservabilityDto, String> {
    let mut res: Result<MerchantSyncObservabilityDto, String> = Err("Database error".to_string());

    let _ = db.with_connection(|conn| {
        let token_hash = crate::cloud::crypto::hash_cloud_token(admin_token);
        let admin_exists: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM platform_admin_sessions WHERE session_token_hash = ?1 AND status = 'ACTIVE'",
                params![token_hash],
                |r| r.get::<_, i64>(0).map(|c| c > 0),
            )
            .unwrap_or(false);

        if !admin_exists {
            res = Err("Unauthorized: Invalid admin session".to_string());
            return Ok(());
        }

        let merchant_name: Option<String> = conn
            .query_row(
                "SELECT display_name FROM cloud_merchant_accounts WHERE id = ?1",
                params![merchant_id],
                |r| r.get(0),
            )
            .ok();

        let device_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM cloud_devices WHERE merchant_account_id = ?1 AND status = 'ACTIVE'",
                params![merchant_id],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let (pending_events, failed_events) = OutboxRepository::get_outbox_counts(conn, merchant_id).unwrap_or((0, 0));

        let conflict_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sync_conflicts WHERE merchant_account_id = ?1 AND resolution_status = 'UNRESOLVED'",
                params![merchant_id],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let last_cloud_sequence: i64 = conn
            .query_row(
                "SELECT MAX(cloud_sequence) FROM cloud_sync_events WHERE merchant_account_id = ?1",
                params![merchant_id],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let last_sync_at: Option<String> = conn
            .query_row(
                "SELECT MAX(updated_at) FROM cloud_sync_cursors WHERE merchant_account_id = ?1",
                params![merchant_id],
                |r| r.get(0),
            )
            .ok();

        res = Ok(MerchantSyncObservabilityDto {
            merchant_account_id: merchant_id.to_string(),
            merchant_name,
            last_sync_at,
            device_count: device_count as usize,
            pending_events,
            failed_events,
            conflict_count: conflict_count as usize,
            last_cloud_sequence,
        });

        Ok(())
    });

    res
}

pub fn sync_worker_start_inner(worker: &SyncWorker, token: &str) -> Result<(), String> {
    worker.set_token(Some(token.to_string()));
    worker.set_online(true);
    worker.start()
}

pub fn sync_worker_resume_inner(worker: &SyncWorker, token: &str) -> Result<(), String> {
    worker.resume_after_auth(token.to_string())
}

pub fn sync_worker_stop_inner(worker: &SyncWorker) -> Result<(), String> {
    worker.stop(Some("User requested stop"));
    Ok(())
}

pub fn sync_worker_get_status_inner(
    db: &DatabaseManager,
    worker: &SyncWorker,
) -> Result<SyncWorkerStatusDto, String> {
    let mut res: Result<SyncWorkerStatusDto, String> = Err("Database error".to_string());
    let _ = db.with_connection(|conn| {
        res = Ok(worker.get_status_dto(conn));
        Ok(())
    });
    res
}

pub fn sync_worker_tick_now_inner(
    db: &DatabaseManager,
    worker: &SyncWorker,
) -> Result<WorkerTickResult, String> {
    worker.tick_with_db(db, None).map_err(|e| e.to_string())
}

pub fn sync_worker_set_online_inner(
    worker: &SyncWorker,
    online: bool,
) -> Result<(), String> {
    worker.set_online(online);
    Ok(())
}

pub fn sync_retry_failed_events_inner(
    db: &DatabaseManager,
    token: &str,
) -> Result<usize, String> {
    let cloud_service = CloudService::new();
    let mut res: Result<usize, String> = Err("Database error".to_string());

    let _ = db.with_connection(|conn| {
        let ctx = match cloud_service.validate_session(conn, token) {
            Ok(c) => c,
            Err(e) => {
                res = Err(format!("Unauthorized: {}", e));
                return Ok(());
            }
        };

        res = OutboxRepository::reset_failed_events(conn, &ctx.merchant_account.id)
            .map_err(|e| e.to_string());
        Ok(())
    });

    res
}

// ================================================================================================
// IPC COMMAND WRAPPERS
// ================================================================================================

#[tauri::command]
pub fn sync_create_customer(
    db: State<'_, DatabaseManager>,
    _session: State<'_, AuthSession>,
    input: CreateCustomerWithSyncInput,
) -> Result<CreateCustomerWithSyncResult, String> {
    sync_create_customer_inner(&db, input)
}

#[tauri::command]
pub fn sync_run_cycle(
    db: State<'_, DatabaseManager>,
    token: String,
) -> Result<SyncCycleResult, String> {
    sync_run_cycle_inner(&db, &token)
}

#[tauri::command]
pub fn sync_push_events(
    db: State<'_, DatabaseManager>,
    token: String,
    req: SyncPushRequest,
) -> Result<SyncPushResponse, String> {
    sync_push_events_inner(&db, &token, req)
}

#[tauri::command]
pub fn sync_pull_events(
    db: State<'_, DatabaseManager>,
    token: String,
    cursor: i64,
    limit: Option<usize>,
) -> Result<SyncPullResponse, String> {
    sync_pull_events_inner(&db, &token, cursor, limit)
}

#[tauri::command]
pub fn sync_get_status(
    db: State<'_, DatabaseManager>,
    token: String,
) -> Result<SyncStatusDto, String> {
    sync_get_status_inner(&db, &token)
}

#[tauri::command]
pub fn sync_resolve_conflict(
    db: State<'_, DatabaseManager>,
    token: String,
    input: ResolveConflictInput,
) -> Result<(), String> {
    sync_resolve_conflict_inner(&db, &token, input)
}

#[tauri::command]
pub fn sync_list_conflicts(
    db: State<'_, DatabaseManager>,
    token: String,
) -> Result<Vec<ConflictDetailDto>, String> {
    sync_list_conflicts_inner(&db, &token)
}

#[tauri::command]
pub fn sync_get_device_statuses(
    db: State<'_, DatabaseManager>,
    token: String,
) -> Result<Vec<DeviceSyncStatusDto>, String> {
    sync_get_device_statuses_inner(&db, &token)
}

#[tauri::command]
pub fn control_center_get_merchant_sync_observability(
    db: State<'_, DatabaseManager>,
    admin_token: String,
    merchant_id: String,
) -> Result<MerchantSyncObservabilityDto, String> {
    control_center_get_merchant_sync_observability_inner(&db, &admin_token, &merchant_id)
}

#[tauri::command]
pub fn sync_worker_start(
    token: String,
) -> Result<(), String> {
    let worker = get_global_sync_worker();
    sync_worker_start_inner(worker, &token)
}

#[tauri::command]
pub fn sync_worker_resume(
    token: String,
) -> Result<(), String> {
    let worker = get_global_sync_worker();
    sync_worker_resume_inner(worker, &token)
}

#[tauri::command]
pub fn sync_worker_stop() -> Result<(), String> {
    let worker = get_global_sync_worker();
    sync_worker_stop_inner(worker)
}

#[tauri::command]
pub fn sync_worker_get_status(
    db: State<'_, DatabaseManager>,
) -> Result<SyncWorkerStatusDto, String> {
    let worker = get_global_sync_worker();
    sync_worker_get_status_inner(&db, worker)
}

#[tauri::command]
pub fn sync_worker_tick_now(
    db: State<'_, DatabaseManager>,
) -> Result<WorkerTickResult, String> {
    let worker = get_global_sync_worker();
    sync_worker_tick_now_inner(&db, worker)
}

#[tauri::command]
pub fn sync_worker_set_online(
    online: bool,
) -> Result<(), String> {
    let worker = get_global_sync_worker();
    sync_worker_set_online_inner(worker, online)
}

#[tauri::command]
pub fn sync_retry_failed_events(
    db: State<'_, DatabaseManager>,
    token: String,
) -> Result<usize, String> {
    sync_retry_failed_events_inner(&db, &token)
}

fn uuid_string() -> String {
    let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    format!("{:x}", t)
}
