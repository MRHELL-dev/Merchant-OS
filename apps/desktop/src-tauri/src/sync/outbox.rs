use crate::sync::error::SyncError;
use crate::sync::models::*;
use rusqlite::{params, Connection};
use std::time::SystemTime;

pub struct OutboxRepository;

impl OutboxRepository {
    /// Checks if the sync_outbox table exists in the current database connection.
    pub fn is_outbox_available(conn: &Connection) -> bool {
        conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'sync_outbox'",
            [],
            |r| r.get::<_, i64>(0).map(|c| c > 0),
        )
        .unwrap_or(false)
    }

    /// Resolves local synchronization context (merchant_account_id, business_id, device_id).
    pub fn resolve_local_sync_context(conn: &Connection) -> (String, String, String) {
        let merchant_account_id = {
            let sys_m: Option<String> = conn
                .query_row(
                    "SELECT value FROM system_metadata WHERE key = 'merchant_account_id'",
                    [],
                    |r| r.get(0),
                )
                .ok()
                .and_then(|v: String| {
                    let t = v.trim().to_string();
                    if t.is_empty() { None } else { Some(t) }
                });

            sys_m
                .or_else(|| {
                    conn.query_row(
                        "SELECT id FROM merchant_accounts WHERE status = 'ACTIVE' LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .ok()
                })
                .or_else(|| {
                    conn.query_row(
                        "SELECT merchant_account_id FROM devices LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .ok()
                })
                .or_else(|| {
                    conn.query_row(
                        "SELECT id FROM merchant_accounts LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .ok()
                })
                .or_else(|| {
                    conn.query_row(
                        "SELECT id FROM cloud_merchant_accounts WHERE status = 'ACTIVE' LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .ok()
                })
                .or_else(|| {
                    conn.query_row(
                        "SELECT id FROM cloud_merchant_accounts LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .ok()
                })
                .unwrap_or_else(|| "cma_default".to_string())
        };

        let business_id = {
            let sys_b: Option<String> = conn
                .query_row(
                    "SELECT value FROM system_metadata WHERE key = 'business_id'",
                    [],
                    |r| r.get(0),
                )
                .ok()
                .and_then(|v: String| {
                    let t = v.trim().to_string();
                    if t.is_empty() { None } else { Some(t) }
                });

            sys_b
                .or_else(|| {
                    conn.query_row(
                        "SELECT id FROM businesses LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .ok()
                })
                .or_else(|| {
                    conn.query_row(
                        "SELECT business_id FROM business_users LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .ok()
                })
                .or_else(|| {
                    conn.query_row(
                        "SELECT id FROM cloud_businesses LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .ok()
                })
                .unwrap_or_else(|| "biz_default".to_string())
        };

        let device_id = {
            let sys_d: Option<String> = conn
                .query_row(
                    "SELECT value FROM system_metadata WHERE key = 'device_id'",
                    [],
                    |r| r.get(0),
                )
                .ok()
                .and_then(|v: String| {
                    let t = v.trim().to_string();
                    if t.is_empty() { None } else { Some(t) }
                });

            sys_d
                .or_else(|| {
                    conn.query_row(
                        "SELECT id FROM devices WHERE status = 'ACTIVE' LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .ok()
                })
                .or_else(|| {
                    conn.query_row(
                        "SELECT id FROM devices LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .ok()
                })
                .or_else(|| {
                    conn.query_row(
                        "SELECT id FROM cloud_devices WHERE status = 'ACTIVE' LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .ok()
                })
                .or_else(|| {
                    conn.query_row(
                        "SELECT id FROM cloud_devices LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .ok()
                })
                .unwrap_or_else(|| "dev_local".to_string())
        };

        (merchant_account_id, business_id, device_id)
    }

    /// Atomically creates and records a customer synchronization event in sync_outbox.
    /// Can be executed within an active transaction.
    /// Safely no-ops if the sync_outbox table is not present.
    pub fn record_customer_mutation(
        conn: &Connection,
        customer_id: &str,
        operation: SyncOperation,
    ) -> Result<(), SyncError> {
        if !Self::is_outbox_available(conn) {
            return Ok(());
        }

        let customer_row = conn.query_row(
            "SELECT id, name, phone, address, current_credit_cents, is_active, created_at, updated_at
             FROM customers WHERE id = ?1",
            params![customer_id],
            |row| {
                Ok(CustomerSyncPayload {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    phone: row.get(2)?,
                    address: row.get(3)?,
                    current_credit_cents: row.get(4)?,
                    is_active: row.get::<_, i64>(5)? == 1,
                    version: 1,
                    created_at: row.get(6)?,
                    updated_at: row.get(7)?,
                })
            },
        );

        let mut payload = match customer_row {
            Ok(p) => p,
            Err(rusqlite::Error::QueryReturnedNoRows) => {
                if operation == SyncOperation::Delete {
                    let (merchant_account_id, business_id, device_id) = Self::resolve_local_sync_context(conn);
                    let event_id = format!("evt_{}", uuid_simple());
                    let now = format!("{:?}", SystemTime::now());
                    let delete_json = serde_json::json!({
                        "id": customer_id,
                        "deleted": true
                    }).to_string();

                    let event = SyncEvent {
                        event_id,
                        merchant_account_id,
                        business_id,
                        device_id: device_id.clone(),
                        origin_device_id: device_id,
                        entity_type: "CUSTOMER".to_string(),
                        entity_id: customer_id.to_string(),
                        operation: SyncOperation::Delete,
                        payload: delete_json,
                        schema_version: 1,
                        sequence_number: None,
                        created_at: now,
                    };
                    return Self::record_outbox_event(conn, &event);
                }
                return Ok(());
            }
            Err(e) => return Err(SyncError::from(e)),
        };

        // Determine event version from previous outbox entries for this customer
        let prev_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sync_outbox WHERE entity_type = 'CUSTOMER' AND entity_id = ?1",
                params![customer_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        payload.version = prev_count + 1;

        let payload_json = serde_json::to_string(&payload)
            .map_err(|e| SyncError::Internal(format!("Failed to serialize CustomerSyncPayload: {}", e)))?;

        let (merchant_account_id, business_id, device_id) = Self::resolve_local_sync_context(conn);
        let event_id = format!("evt_{}", uuid_simple());
        let now = format!("{:?}", SystemTime::now());

        let event = SyncEvent {
            event_id,
            merchant_account_id,
            business_id,
            device_id: device_id.clone(),
            origin_device_id: device_id,
            entity_type: "CUSTOMER".to_string(),
            entity_id: customer_id.to_string(),
            operation,
            payload: payload_json,
            schema_version: 1,
            sequence_number: None,
            created_at: now,
        };

        Self::record_outbox_event(conn, &event)
    }

    /// Inserts an outbox event atomically. Can be executed within an active transaction.
    pub fn record_outbox_event(
        conn: &Connection,
        event: &SyncEvent,
    ) -> Result<(), SyncError> {
        let outbox_id = format!("obx_{}", uuid_simple());
        let now = format!("{:?}", SystemTime::now());

        conn.execute(
            "INSERT INTO sync_outbox (
                id, event_id, merchant_account_id, business_id, device_id,
                entity_type, entity_id, operation, payload, status,
                retry_count, last_error, next_retry_at, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'PENDING', 0, NULL, NULL, ?10, ?10)",
            params![
                outbox_id,
                event.event_id,
                event.merchant_account_id,
                event.business_id,
                event.device_id,
                event.entity_type,
                event.entity_id,
                event.operation.as_str(),
                event.payload,
                now,
            ],
        )?;

        Ok(())
    }

    /// Fetches pending or retryable outbox entries in chronological order.
    pub fn get_pending_outbox_events(
        conn: &Connection,
        merchant_account_id: &str,
        limit: usize,
    ) -> Result<Vec<OutboxEntry>, SyncError> {
        let mut stmt = conn.prepare(
            "SELECT id, event_id, merchant_account_id, business_id, device_id,
                    entity_type, entity_id, operation, payload, status,
                    retry_count, last_error, next_retry_at, created_at, updated_at
             FROM sync_outbox
             WHERE merchant_account_id = ?1 AND status IN ('PENDING', 'FAILED')
             ORDER BY created_at ASC
             LIMIT ?2",
        )?;

        let rows = stmt.query_map(params![merchant_account_id, limit as i64], |row| {
            let op_str: String = row.get(7)?;
            let status_str: String = row.get(9)?;
            let operation = SyncOperation::from_str(&op_str).unwrap_or(SyncOperation::Create);
            let status = OutboxStatus::from_str(&status_str).unwrap_or(OutboxStatus::Pending);

            Ok(OutboxEntry {
                id: row.get(0)?,
                event_id: row.get(1)?,
                merchant_account_id: row.get(2)?,
                business_id: row.get(3)?,
                device_id: row.get(4)?,
                entity_type: row.get(5)?,
                entity_id: row.get(6)?,
                operation,
                payload: row.get(8)?,
                status,
                retry_count: row.get(10)?,
                last_error: row.get(11)?,
                next_retry_at: row.get(12)?,
                created_at: row.get(13)?,
                updated_at: row.get(14)?,
            })
        })?;

        let mut list = Vec::new();
        for entry in rows {
            list.push(entry?);
        }
        Ok(list)
    }

    /// Fetches only PENDING events that are ready to be dispatched now (next_retry_at <= now or NULL).
    pub fn get_ready_outbox_events(
        conn: &Connection,
        merchant_account_id: &str,
        device_id: Option<&str>,
        current_time: SystemTime,
        limit: usize,
    ) -> Result<Vec<OutboxEntry>, SyncError> {
        use std::time::UNIX_EPOCH;
        let now_millis = current_time.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        let now_str = format!("{:020}", now_millis);

        let mut stmt = conn.prepare(
            "SELECT id, event_id, merchant_account_id, business_id, device_id,
                    entity_type, entity_id, operation, payload, status,
                    retry_count, last_error, next_retry_at, created_at, updated_at
             FROM sync_outbox
             WHERE merchant_account_id = ?1 
               AND status = 'PENDING'
               AND (?2 IS NULL OR device_id = ?2)
               AND (next_retry_at IS NULL OR next_retry_at <= ?3)
             ORDER BY created_at ASC
             LIMIT ?4",
        )?;

        let rows = stmt.query_map(params![merchant_account_id, device_id, now_str, limit as i64], |row| {
            let op_str: String = row.get(7)?;
            let status_str: String = row.get(9)?;
            let operation = SyncOperation::from_str(&op_str).unwrap_or(SyncOperation::Create);
            let status = OutboxStatus::from_str(&status_str).unwrap_or(OutboxStatus::Pending);

            Ok(OutboxEntry {
                id: row.get(0)?,
                event_id: row.get(1)?,
                merchant_account_id: row.get(2)?,
                business_id: row.get(3)?,
                device_id: row.get(4)?,
                entity_type: row.get(5)?,
                entity_id: row.get(6)?,
                operation,
                payload: row.get(8)?,
                status,
                retry_count: row.get(10)?,
                last_error: row.get(11)?,
                next_retry_at: row.get(12)?,
                created_at: row.get(13)?,
                updated_at: row.get(14)?,
            })
        })?;

        let mut list = Vec::new();
        for entry in rows {
            list.push(entry?);
        }
        Ok(list)
    }

    /// Transitions outbox entries to IN_FLIGHT.
    pub fn mark_in_flight(
        conn: &Connection,
        event_ids: &[String],
    ) -> Result<(), SyncError> {
        let now = format!("{:?}", SystemTime::now());
        for event_id in event_ids {
            conn.execute(
                "UPDATE sync_outbox SET status = 'IN_FLIGHT', updated_at = ?1 WHERE event_id = ?2",
                params![now, event_id],
            )?;
        }
        Ok(())
    }

    /// Transitions outbox entries to ACKNOWLEDGED.
    pub fn mark_acknowledged(
        conn: &Connection,
        event_ids: &[String],
    ) -> Result<(), SyncError> {
        let now = format!("{:?}", SystemTime::now());
        for event_id in event_ids {
            conn.execute(
                "UPDATE sync_outbox SET status = 'ACKNOWLEDGED', updated_at = ?1 WHERE event_id = ?2",
                params![now, event_id],
            )?;
        }
        Ok(())
    }

    /// Transitions outbox entries to FAILED with error diagnostic and incremented retry count.
    pub fn mark_failed(
        conn: &Connection,
        event_ids: &[String],
        error: &str,
    ) -> Result<(), SyncError> {
        let now = format!("{:?}", SystemTime::now());
        for event_id in event_ids {
            conn.execute(
                "UPDATE sync_outbox 
                 SET status = 'FAILED', retry_count = retry_count + 1, last_error = ?1, updated_at = ?2 
                 WHERE event_id = ?3",
                params![error, now, event_id],
            )?;
        }
        Ok(())
    }

    /// Records failure according to BUILD 06D retry schedule:
    /// Attempt 1: immediate (delay 0s)
    /// Attempt 2: 1 min (delay 60s)
    /// Attempt 3: 5 min (delay 300s)
    /// Attempt 4: 15 min (delay 900s)
    /// Attempt 5: 1 hour (delay 3600s)
    /// After maximum retries (> 5 attempts): status = FAILED
    pub fn record_retry_failure(
        conn: &Connection,
        event_id: &str,
        error: &str,
        current_time: SystemTime,
    ) -> Result<OutboxStatus, SyncError> {
        use std::time::UNIX_EPOCH;
        let current_retry_count: i64 = conn.query_row(
            "SELECT retry_count FROM sync_outbox WHERE event_id = ?1",
            params![event_id],
            |r| r.get(0),
        ).unwrap_or(0);

        let next_attempt = current_retry_count + 1;
        let now_repr = format!("{:?}", current_time);

        if let Some(delay_secs) = calculate_retry_delay_seconds(next_attempt) {
            let retry_time = current_time + std::time::Duration::from_secs(delay_secs);
            let retry_millis = retry_time.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
            let next_retry_at = format!("{:020}", retry_millis);

            conn.execute(
                "UPDATE sync_outbox 
                 SET status = 'PENDING', retry_count = ?1, last_error = ?2, next_retry_at = ?3, updated_at = ?4 
                 WHERE event_id = ?5",
                params![next_attempt, error, next_retry_at, now_repr, event_id],
            )?;
            Ok(OutboxStatus::Pending)
        } else {
            conn.execute(
                "UPDATE sync_outbox 
                 SET status = 'FAILED', retry_count = ?1, last_error = ?2, next_retry_at = NULL, updated_at = ?3 
                 WHERE event_id = ?4",
                params![next_attempt, error, now_repr, event_id],
            )?;
            Ok(OutboxStatus::Failed)
        }
    }

    /// Resets all FAILED events for a merchant back to PENDING with retry_count = 0 and next_retry_at = NULL.
    pub fn reset_failed_events(
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<usize, SyncError> {
        let now = format!("{:?}", SystemTime::now());
        let count = conn.execute(
            "UPDATE sync_outbox 
             SET status = 'PENDING', retry_count = 0, next_retry_at = NULL, last_error = NULL, updated_at = ?1 
             WHERE merchant_account_id = ?2 AND status = 'FAILED'",
            params![now, merchant_account_id],
        )?;
        Ok(count)
    }

    /// Retrieves count of pending and failed entries for a given merchant account.
    pub fn get_outbox_counts(
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<(usize, usize), SyncError> {
        let pending: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sync_outbox WHERE merchant_account_id = ?1 AND status = 'PENDING'",
            params![merchant_account_id],
            |r| r.get(0),
        ).unwrap_or(0);

        let failed: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sync_outbox WHERE merchant_account_id = ?1 AND status = 'FAILED'",
            params![merchant_account_id],
            |r| r.get(0),
        ).unwrap_or(0);

        Ok((pending as usize, failed as usize))
    }

    /// Gets the current local pull cursor for this merchant account.
    pub fn get_local_pull_cursor(
        conn: &Connection,
        merchant_account_id: &str,
    ) -> Result<i64, SyncError> {
        let mut stmt = conn.prepare(
            "SELECT last_sequence FROM sync_local_cursors WHERE merchant_account_id = ?1 AND cursor_type = 'PULL'",
        )?;
        let mut rows = stmt.query(params![merchant_account_id])?;
        if let Some(row) = rows.next()? {
            Ok(row.get(0)?)
        } else {
            Ok(0)
        }
    }

    /// Sets or updates the local pull cursor for this merchant account.
    pub fn set_local_pull_cursor(
        conn: &Connection,
        merchant_account_id: &str,
        sequence: i64,
    ) -> Result<(), SyncError> {
        let now = format!("{:?}", SystemTime::now());
        let cursor_id = format!("cur_{}_{}", merchant_account_id, "pull");
        conn.execute(
            "INSERT INTO sync_local_cursors (id, merchant_account_id, cursor_type, last_sequence, updated_at)
             VALUES (?1, ?2, 'PULL', ?3, ?4)
             ON CONFLICT(merchant_account_id, cursor_type)
             DO UPDATE SET last_sequence = excluded.last_sequence, updated_at = excluded.updated_at",
            params![cursor_id, merchant_account_id, sequence, now],
        )?;
        Ok(())
    }
}

/// Helper for generating unique local outbox ID.
fn uuid_simple() -> String {
    use std::time::UNIX_EPOCH;
    let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    format!("{:x}", t)
}

/// Computes retry backoff according to BUILD 06D:
/// Attempt 1: immediate (0s)
/// Attempt 2: 1 min (60s)
/// Attempt 3: 5 min (300s)
/// Attempt 4: 15 min (900s)
/// Attempt 5: 1 hour (3600s)
/// After maximum retries (> 5 attempts): None -> FAILED
pub fn calculate_retry_delay_seconds(attempt: i64) -> Option<u64> {
    match attempt {
        1 => Some(0),     // Attempt 1: immediate
        2 => Some(60),    // Attempt 2: 1 min
        3 => Some(300),   // Attempt 3: 5 min
        4 => Some(900),   // Attempt 4: 15 min
        5 => Some(3600),  // Attempt 5: 1 hour
        _ => None,        // After max retries: None
    }
}
