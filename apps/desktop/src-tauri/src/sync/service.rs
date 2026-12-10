use crate::cloud::models::*;
use crate::sync::error::SyncError;
use crate::sync::models::*;
use crate::sync::outbox::OutboxRepository;
use rusqlite::{params, Connection};
use std::time::SystemTime;

pub struct SyncService;

impl SyncService {
    pub fn new() -> Self {
        Self
    }

    /// Validates that merchant account, device, and subscription are active and valid.
    pub fn verify_account_and_subscription(conn: &Connection, ctx: &CloudSessionContext) -> Result<(), SyncError> {
        if ctx.merchant_account.status != CloudMerchantAccountStatus::Active {
            return Err(SyncError::Forbidden("Merchant account is not active".to_string()));
        }
        if ctx.device.status != CloudDeviceStatus::Active {
            return Err(SyncError::DeviceRevoked("Device access has been revoked".to_string()));
        }

        // Verify cloud subscription status if subscription record exists
        let sub_res: rusqlite::Result<(String, Option<String>)> = conn.query_row(
            "SELECT status, expires_at FROM cloud_subscriptions WHERE merchant_account_id = ?1 ORDER BY created_at DESC LIMIT 1",
            params![ctx.merchant_account.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        );

        if let Ok((status, expires_at)) = sub_res {
            if status == "EXPIRED" || status == "CANCELLED" {
                return Err(SyncError::Forbidden("Merchant account subscription has expired or is cancelled".to_string()));
            }
            if let Some(exp) = expires_at {
                if crate::cloud::crypto::is_expired(&exp) {
                    return Err(SyncError::Forbidden("Merchant account subscription has expired".to_string()));
                }
            }
        }

        Ok(())
    }

    // ============================================================================================
    // 1. CLOUD PUSH PROCESSING
    // ============================================================================================

    /// Processes incoming push events from a device.
    /// Strictly enforces:
    /// - Active merchant account & active device validation
    /// - Cross-account isolation (rejecting foreign merchant account IDs)
    /// - Device binding validation
    /// - Server-side idempotency / deduplication
    /// - Monotonic server sequence assignment
    /// - Concurrency & conflict detection
    pub fn process_push(
        &self,
        conn: &Connection,
        ctx: &CloudSessionContext,
        req: SyncPushRequest,
    ) -> Result<SyncPushResponse, SyncError> {
        // 1. Account, Device & Subscription Status Verifications
        Self::verify_account_and_subscription(conn, ctx)?;

        let mut accepted_events = Vec::new();
        let mut duplicate_events = Vec::new();
        let mut rejected_events = Vec::new();
        let mut conflicts = Vec::new();

        let now = format!("{:?}", SystemTime::now());

        for event in req.events {
            // 2. Account Isolation Check
            if event.merchant_account_id != ctx.merchant_account.id {
                rejected_events.push(RejectedEvent {
                    event_id: event.event_id.clone(),
                    reason: "Cross-account sync attempt rejected: merchant account ID mismatch".to_string(),
                    error_code: "CROSS_ACCOUNT_FORBIDDEN".to_string(),
                });
                continue;
            }

            // 3. Device Isolation Check
            if event.device_id != ctx.device.id {
                rejected_events.push(RejectedEvent {
                    event_id: event.event_id.clone(),
                    reason: "Event device_id does not match authenticated device".to_string(),
                    error_code: "DEVICE_MISMATCH".to_string(),
                });
                continue;
            }

            // 4. Schema Version Check
            if event.schema_version != 1 {
                rejected_events.push(RejectedEvent {
                    event_id: event.event_id.clone(),
                    reason: format!("Unsupported schema version: {}", event.schema_version),
                    error_code: "INVALID_SCHEMA".to_string(),
                });
                continue;
            }

            // 5. Server-Side Idempotency Check
            let already_exists: bool = conn
                .query_row(
                    "SELECT COUNT(*) FROM cloud_sync_events WHERE event_id = ?1",
                    params![event.event_id],
                    |row| row.get::<_, i64>(0).map(|c| c > 0),
                )
                .unwrap_or(false);

            if already_exists {
                duplicate_events.push(event.event_id.clone());
                continue;
            }

            // 6. Domain-Specific Conflict Detection (Customer Domain)
            if event.entity_type == "CUSTOMER" {
                match self.handle_customer_cloud_mutation(conn, ctx, &event) {
                    Ok(Some(conflict)) => {
                        conflicts.push(conflict);
                        // Record event in event log as conflict-flagged but do not update operational table
                        self.insert_cloud_sync_event(conn, &event, &now)?;
                        accepted_events.push(event.event_id.clone());
                        continue;
                    }
                    Ok(None) => {
                        // Successfully applied to cloud_customers
                    }
                    Err(e) => {
                        rejected_events.push(RejectedEvent {
                            event_id: event.event_id.clone(),
                            reason: e.to_string(),
                            error_code: "DOMAIN_MUTATION_FAILED".to_string(),
                        });
                        continue;
                    }
                }
            }

            // 7. Insert into Cloud Immutable Event Store
            self.insert_cloud_sync_event(conn, &event, &now)?;
            accepted_events.push(event.event_id.clone());
        }

        // 8. Resolve Max Cloud Sequence & Update Cloud Sync Cursor
        let max_seq = self.get_max_cloud_sequence(conn, &ctx.merchant_account.id)?;
        self.update_cloud_cursor(conn, &ctx.merchant_account.id, &ctx.device.id, max_seq)?;

        Ok(SyncPushResponse {
            accepted_events,
            duplicate_events,
            rejected_events,
            conflicts,
            next_cursor: max_seq,
        })
    }

    // ============================================================================================
    // 2. CLOUD PULL PROCESSING
    // ============================================================================================

    /// Pulls new changes for a device starting strictly after the provided cursor.
    pub fn process_pull(
        &self,
        conn: &Connection,
        ctx: &CloudSessionContext,
        cursor: i64,
        limit: Option<usize>,
    ) -> Result<SyncPullResponse, SyncError> {
        Self::verify_account_and_subscription(conn, ctx)?;

        let page_size = limit.unwrap_or(100).min(500);

        let mut stmt = conn.prepare(
            "SELECT cloud_sequence, event_id, merchant_account_id, business_id, device_id,
                    origin_device_id, entity_type, entity_id, operation, payload,
                    schema_version, received_at
             FROM cloud_sync_events
             WHERE merchant_account_id = ?1 AND cloud_sequence > ?2
             ORDER BY cloud_sequence ASC
             LIMIT ?3",
        )?;

        let rows = stmt.query_map(
            params![ctx.merchant_account.id, cursor, (page_size + 1) as i64],
            |row| {
                let seq: i64 = row.get(0)?;
                let op_str: String = row.get(8)?;
                let operation = SyncOperation::from_str(&op_str).unwrap_or(SyncOperation::Create);

                Ok(SyncEvent {
                    sequence_number: Some(seq),
                    event_id: row.get(1)?,
                    merchant_account_id: row.get(2)?,
                    business_id: row.get(3)?,
                    device_id: row.get(4)?,
                    origin_device_id: row.get(5)?,
                    entity_type: row.get(6)?,
                    entity_id: row.get(7)?,
                    operation,
                    payload: row.get(9)?,
                    schema_version: row.get(10)?,
                    created_at: row.get(11)?,
                })
            },
        )?;

        let mut events = Vec::new();
        for item in rows {
            events.push(item?);
        }

        let has_more = events.len() > page_size;
        if has_more {
            events.truncate(page_size);
        }

        let next_cursor = events
            .last()
            .and_then(|e| e.sequence_number)
            .unwrap_or(cursor);

        Ok(SyncPullResponse {
            events,
            next_cursor,
            has_more,
        })
    }

    // ============================================================================================
    // 3. CLOUD ACKNOWLEDGEMENT PROCESSING
    // ============================================================================================

    /// Updates cloud-side checkpoint cursor for the device.
    pub fn process_ack(
        &self,
        conn: &Connection,
        ctx: &CloudSessionContext,
        req: SyncAckRequest,
    ) -> Result<SyncAckResponse, SyncError> {
        Self::verify_account_and_subscription(conn, ctx)?;

        self.update_cloud_cursor(conn, &ctx.merchant_account.id, &ctx.device.id, req.cursor)?;

        Ok(SyncAckResponse {
            success: true,
            cursor: req.cursor,
        })
    }

    // ============================================================================================
    // 4. SYNC STATUS OVERVIEW
    // ============================================================================================

    pub fn get_status(
        &self,
        conn: &Connection,
        ctx: &CloudSessionContext,
    ) -> Result<SyncStatusDto, SyncError> {
        let max_seq = self.get_max_cloud_sequence(conn, &ctx.merchant_account.id)?;
        let (pending_count, failed_count) =
            OutboxRepository::get_outbox_counts(conn, &ctx.merchant_account.id)?;

        let conflict_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sync_conflicts WHERE merchant_account_id = ?1 AND resolution_status = 'UNRESOLVED'",
                params![ctx.merchant_account.id],
                |r| r.get(0),
            )
            .unwrap_or(0);

        Ok(SyncStatusDto {
            merchant_account_id: ctx.merchant_account.id.clone(),
            device_id: ctx.device.id.clone(),
            last_cloud_sequence: max_seq,
            pending_outbox_count: pending_count,
            failed_outbox_count: failed_count,
            conflict_count: conflict_count as usize,
            last_sync_at: Some(format!("{:?}", SystemTime::now())),
        })
    }

    // ============================================================================================
    // 5. LOCAL CLIENT-SIDE MATERIALIZATION (Pull applier)
    // ============================================================================================

    /// Applies pulled sync events into local SQLite tables.
    /// Preserves local SQLite authority and checks for concurrent local changes.
    pub fn apply_pulled_events_locally(
        &self,
        conn: &Connection,
        events: &[SyncEvent],
        current_device_id: &str,
    ) -> Result<usize, SyncError> {
        let mut applied_count = 0;
        let now = format!("{:?}", SystemTime::now());

        for event in events {
            // Skip events that originated on THIS device (already applied locally at creation time!)
            if event.origin_device_id == current_device_id {
                continue;
            }

            if event.entity_type == "CUSTOMER" {
                let payload: CustomerSyncPayload = match serde_json::from_str(&event.payload) {
                    Ok(p) => p,
                    Err(e) => {
                        eprintln!("[Sync] Skipping corrupt customer payload: {}", e);
                        continue;
                    }
                };

                match event.operation {
                    SyncOperation::Create => {
                        conn.execute(
                            "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                             ON CONFLICT(id) DO UPDATE SET
                                name = excluded.name,
                                phone = excluded.phone,
                                address = excluded.address,
                                current_credit_cents = excluded.current_credit_cents,
                                is_active = excluded.is_active,
                                updated_at = excluded.updated_at",
                            params![
                                payload.id,
                                payload.name,
                                payload.phone,
                                payload.address,
                                payload.current_credit_cents,
                                if payload.is_active { 1 } else { 0 },
                                payload.created_at,
                                payload.updated_at,
                            ],
                        )?;
                        applied_count += 1;
                    }
                    SyncOperation::Update => {
                        // Check if local device has pending unsynced changes to the same customer
                        let has_pending_local_change: bool = conn
                            .query_row(
                                "SELECT COUNT(*) FROM sync_outbox 
                                 WHERE entity_type = 'CUSTOMER' AND entity_id = ?1 AND status IN ('PENDING', 'IN_FLIGHT')",
                                params![payload.id],
                                |r| r.get::<_, i64>(0).map(|c| c > 0),
                            )
                            .unwrap_or(false);

                        if has_pending_local_change {
                            // Record conflict in local conflict registry!
                            let conflict_id = format!("cfl_{}_{}", payload.id, SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis());
                            conn.execute(
                                "INSERT INTO sync_conflicts (
                                    id, merchant_account_id, business_id, entity_type, entity_id,
                                    local_event_id, remote_event_id, detected_at, resolution_status,
                                    local_payload, remote_payload, resolution_payload, resolved_at, resolved_by
                                 ) VALUES (?1, ?2, ?3, 'CUSTOMER', ?4, NULL, ?5, ?6, 'UNRESOLVED', NULL, ?7, NULL, NULL, NULL)",
                                params![
                                    conflict_id,
                                    event.merchant_account_id,
                                    event.business_id,
                                    payload.id,
                                    event.event_id,
                                    now,
                                    event.payload,
                                ],
                            )?;
                        } else {
                            conn.execute(
                                "UPDATE customers SET
                                    name = ?1,
                                    phone = ?2,
                                    address = ?3,
                                    current_credit_cents = ?4,
                                    is_active = ?5,
                                    updated_at = ?6
                                 WHERE id = ?7",
                                params![
                                    payload.name,
                                    payload.phone,
                                    payload.address,
                                    payload.current_credit_cents,
                                    if payload.is_active { 1 } else { 0 },
                                    payload.updated_at,
                                    payload.id,
                                ],
                            )?;
                            applied_count += 1;
                        }
                    }
                    SyncOperation::Delete => {
                        conn.execute(
                            "UPDATE customers SET is_active = 0, updated_at = ?1 WHERE id = ?2",
                            params![now, payload.id],
                        )?;
                        applied_count += 1;
                    }
                }
            }
        }

        Ok(applied_count)
    }

    // ============================================================================================
    // 6. INTERNAL DOMAIN HANDLERS & HELPERS
    // ============================================================================================

    fn insert_cloud_sync_event(
        &self,
        conn: &Connection,
        event: &SyncEvent,
        now: &str,
    ) -> Result<(), SyncError> {
        conn.execute(
            "INSERT INTO cloud_sync_events (
                event_id, merchant_account_id, business_id, device_id,
                origin_device_id, entity_type, entity_id, operation,
                payload, schema_version, received_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                event.event_id,
                event.merchant_account_id,
                event.business_id,
                event.device_id,
                event.origin_device_id,
                event.entity_type,
                event.entity_id,
                event.operation.as_str(),
                event.payload,
                event.schema_version,
                now,
            ],
        )?;
        Ok(())
    }

    fn handle_customer_cloud_mutation(
        &self,
        conn: &Connection,
        ctx: &CloudSessionContext,
        event: &SyncEvent,
    ) -> Result<Option<SyncConflictRecord>, SyncError> {
        let payload: CustomerSyncPayload = serde_json::from_str(&event.payload)
            .map_err(|e| SyncError::BadRequest(format!("Malformed customer payload: {}", e)))?;

        let now = format!("{:?}", SystemTime::now());

        // Check if customer exists in cloud materialized store
        let existing = conn.query_row(
            "SELECT version, last_modified_by_device, last_event_id, name, phone, address, current_credit_cents, is_active
             FROM cloud_customers
             WHERE merchant_account_id = ?1 AND id = ?2",
            params![ctx.merchant_account.id, payload.id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, i64>(6)?,
                    row.get::<_, i64>(7)?,
                ))
            },
        );

        match existing {
            Ok((existing_version, last_device, last_event, name, phone, address, credit, active)) => {
                // If it already exists and is an update or create
                if existing_version > payload.version && last_device != ctx.device.id {
                    // CONFLICT DETECTED: Concurrent or out-of-order update from independent device!
                    let conflict_id = format!("cfl_{}_{}", payload.id, SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis());
                    let local_payload = serde_json::to_string(&CustomerSyncPayload {
                        id: payload.id.clone(),
                        name,
                        phone,
                        address,
                        current_credit_cents: credit,
                        is_active: active == 1,
                        version: existing_version,
                        created_at: now.clone(),
                        updated_at: now.clone(),
                    }).unwrap_or_default();

                    conn.execute(
                        "INSERT INTO sync_conflicts (
                            id, merchant_account_id, business_id, entity_type, entity_id,
                            local_event_id, remote_event_id, detected_at, resolution_status,
                            local_payload, remote_payload, resolution_payload, resolved_at, resolved_by
                         ) VALUES (?1, ?2, ?3, 'CUSTOMER', ?4, ?5, ?6, ?7, 'UNRESOLVED', ?8, ?9, NULL, NULL, NULL)",
                        params![
                            conflict_id,
                            ctx.merchant_account.id,
                            ctx.business.id,
                            payload.id,
                            last_event,
                            event.event_id,
                            now,
                            local_payload,
                            event.payload,
                        ],
                    )?;

                    return Ok(Some(SyncConflictRecord {
                        id: conflict_id,
                        merchant_account_id: ctx.merchant_account.id.clone(),
                        business_id: ctx.business.id.clone(),
                        entity_type: "CUSTOMER".to_string(),
                        entity_id: payload.id,
                        local_event_id: Some(last_event),
                        remote_event_id: Some(event.event_id.clone()),
                        detected_at: now,
                        resolution_status: ConflictResolutionStatus::Unresolved,
                        local_payload: Some(local_payload),
                        remote_payload: Some(event.payload.clone()),
                        resolution_payload: None,
                        resolved_at: None,
                        resolved_by: None,
                    }));
                }

                // Safe update: increment version
                let new_version = existing_version.max(payload.version) + 1;
                conn.execute(
                    "UPDATE cloud_customers SET
                        name = ?1, phone = ?2, address = ?3, current_credit_cents = ?4,
                        is_active = ?5, version = ?6, last_modified_by_device = ?7,
                        last_event_id = ?8, updated_at = ?9
                     WHERE merchant_account_id = ?10 AND id = ?11",
                    params![
                        payload.name,
                        payload.phone,
                        payload.address,
                        payload.current_credit_cents,
                        if payload.is_active { 1 } else { 0 },
                        new_version,
                        ctx.device.id,
                        event.event_id,
                        now,
                        ctx.merchant_account.id,
                        payload.id,
                    ],
                )?;
            }
            Err(_) => {
                // Customer does not exist in cloud yet -> create
                conn.execute(
                    "INSERT INTO cloud_customers (
                        id, merchant_account_id, business_id, name, phone, address,
                        current_credit_cents, is_active, version, last_modified_by_device,
                        last_event_id, created_at, updated_at
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, ?9, ?10, ?11, ?11)",
                    params![
                        payload.id,
                        ctx.merchant_account.id,
                        ctx.business.id,
                        payload.name,
                        payload.phone,
                        payload.address,
                        payload.current_credit_cents,
                        if payload.is_active { 1 } else { 0 },
                        ctx.device.id,
                        event.event_id,
                        now,
                    ],
                )?;
            }
        }

        Ok(None)
    }

    fn get_max_cloud_sequence(&self, conn: &Connection, merchant_account_id: &str) -> Result<i64, SyncError> {
        let max_seq: Option<i64> = conn
            .query_row(
                "SELECT MAX(cloud_sequence) FROM cloud_sync_events WHERE merchant_account_id = ?1",
                params![merchant_account_id],
                |r| r.get(0),
            )
            .unwrap_or(None);

        Ok(max_seq.unwrap_or(0))
    }

    fn update_cloud_cursor(
        &self,
        conn: &Connection,
        merchant_account_id: &str,
        device_id: &str,
        sequence: i64,
    ) -> Result<(), SyncError> {
        let now = format!("{:?}", SystemTime::now());
        let cursor_id = format!("cur_{}_{}", merchant_account_id, device_id);

        conn.execute(
            "INSERT INTO cloud_sync_cursors (id, merchant_account_id, device_id, last_synced_sequence, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(merchant_account_id, device_id)
             DO UPDATE SET last_synced_sequence = excluded.last_synced_sequence, updated_at = excluded.updated_at",
            params![cursor_id, merchant_account_id, device_id, sequence, now],
        )?;

        Ok(())
    }
}
