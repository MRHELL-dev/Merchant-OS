use crate::cloud::service::CloudService;
use crate::db::DatabaseManager;
use crate::sync::error::SyncError;
use crate::sync::models::*;
use crate::sync::outbox::OutboxRepository;
use crate::sync::service::SyncService;
pub use crate::sync::models::WorkerHealthStatus;
use rusqlite::{params, Connection};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

static GLOBAL_WORKER: OnceLock<Arc<SyncWorker>> = OnceLock::new();

pub fn get_global_sync_worker() -> &'static Arc<SyncWorker> {
    GLOBAL_WORKER.get_or_init(|| Arc::new(SyncWorker::new()))
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerTickResult {
    pub is_offline: bool,
    pub is_stopped: bool,
    pub pushed_count: usize,
    pub duplicate_count: usize,
    pub rejected_count: usize,
    pub pulled_count: usize,
    pub applied_count: usize,
    pub conflicts_count: usize,
    pub cursor: i64,
}

impl WorkerTickResult {
    pub fn empty_offline() -> Self {
        Self {
            is_offline: true,
            is_stopped: false,
            pushed_count: 0,
            duplicate_count: 0,
            rejected_count: 0,
            pulled_count: 0,
            applied_count: 0,
            conflicts_count: 0,
            cursor: 0,
        }
    }

    pub fn empty_stopped() -> Self {
        Self {
            is_offline: false,
            is_stopped: true,
            pushed_count: 0,
            duplicate_count: 0,
            rejected_count: 0,
            pulled_count: 0,
            applied_count: 0,
            conflicts_count: 0,
            cursor: 0,
        }
    }
}

pub struct SyncWorker {
    pub token: Mutex<Option<String>>,
    pub is_running: AtomicBool,
    pub is_online: AtomicBool,
    pub status: Mutex<WorkerHealthStatus>,
    pub last_run_at: Mutex<Option<String>>,
    pub last_success_at: Mutex<Option<String>>,
    pub last_error: Mutex<Option<String>>,
    pub stop_reason: Mutex<Option<String>>,
    pub interval_secs: AtomicU64,
}

impl Default for SyncWorker {
    fn default() -> Self {
        Self::new()
    }
}

impl SyncWorker {
    pub fn new() -> Self {
        Self {
            token: Mutex::new(None),
            is_running: AtomicBool::new(false),
            is_online: AtomicBool::new(true),
            status: Mutex::new(WorkerHealthStatus::Connected),
            last_run_at: Mutex::new(None),
            last_success_at: Mutex::new(None),
            last_error: Mutex::new(None),
            stop_reason: Mutex::new(None),
            interval_secs: AtomicU64::new(30),
        }
    }

    pub fn set_token(&self, token: Option<String>) {
        let mut t = self.token.lock().unwrap();
        *t = token;
    }

    pub fn get_token(&self) -> Option<String> {
        self.token.lock().unwrap().clone()
    }

    pub fn set_online(&self, online: bool) {
        self.is_online.store(online, Ordering::SeqCst);
        let mut s = self.status.lock().unwrap();
        if !online {
            *s = WorkerHealthStatus::Offline;
        } else if *s == WorkerHealthStatus::Offline {
            *s = WorkerHealthStatus::Connected;
        }
    }

    pub fn is_online(&self) -> bool {
        self.is_online.load(Ordering::SeqCst)
    }

    pub fn set_interval_secs(&self, secs: u64) {
        self.interval_secs.store(secs.max(1), Ordering::SeqCst);
    }

    pub fn get_interval_secs(&self) -> u64 {
        self.interval_secs.load(Ordering::SeqCst)
    }

    pub fn is_running(&self) -> bool {
        self.is_running.load(Ordering::SeqCst)
    }

    pub fn get_health_status(&self) -> WorkerHealthStatus {
        *self.status.lock().unwrap()
    }

    pub fn get_stop_reason(&self) -> Option<String> {
        self.stop_reason.lock().unwrap().clone()
    }

    pub fn start(&self) -> Result<(), String> {
        self.is_running.store(true, Ordering::SeqCst);
        {
            let mut sr = self.stop_reason.lock().unwrap();
            *sr = None;
        }
        {
            let mut le = self.last_error.lock().unwrap();
            *le = None;
        }
        {
            let mut s = self.status.lock().unwrap();
            if self.is_online.load(Ordering::SeqCst) {
                *s = WorkerHealthStatus::Connected;
            } else {
                *s = WorkerHealthStatus::Offline;
            }
        }
        Ok(())
    }

    pub fn stop(&self, reason: Option<&str>) {
        self.is_running.store(false, Ordering::SeqCst);
        if let Some(r) = reason {
            let mut sr = self.stop_reason.lock().unwrap();
            *sr = Some(r.to_string());
        }
    }

    /// Explicitly pauses the background sync worker when authentication is required (e.g. session expired).
    /// Prevents endless retry loops while keeping pending outbox entries completely intact.
    pub fn pause_for_auth(&self, reason: Option<&str>) {
        self.is_running.store(false, Ordering::SeqCst);
        let reason_str = reason.unwrap_or("Authentication required: Session expired");
        {
            let mut sr = self.stop_reason.lock().unwrap();
            *sr = Some(reason_str.to_string());
        }
        {
            let mut s = self.status.lock().unwrap();
            *s = WorkerHealthStatus::AuthRequired;
        }
        {
            let mut le = self.last_error.lock().unwrap();
            *le = Some(reason_str.to_string());
        }
    }

    /// Resumes background sync execution after a human operator successfully authenticates.
    pub fn resume_after_auth(&self, new_token: String) -> Result<(), String> {
        self.set_token(Some(new_token));
        self.start()
    }

    pub fn get_status_dto(&self, conn: &Connection) -> SyncWorkerStatusDto {
        let status = *self.status.lock().unwrap();
        let is_online = self.is_online.load(Ordering::SeqCst);
        let is_running = self.is_running.load(Ordering::SeqCst);
        let last_run_at = self.last_run_at.lock().unwrap().clone();
        let last_success_at = self.last_success_at.lock().unwrap().clone();
        let last_error = self.last_error.lock().unwrap().clone();
        let stop_reason = self.stop_reason.lock().unwrap().clone();

        let mut pending_count = 0;
        let mut failed_count = 0;
        let mut conflict_count = 0;
        let mut current_cursor = 0;
        let mut cloud_sequence = 0;

        let token_opt = self.get_token();
        if let Some(token) = token_opt {
            let cloud_service = CloudService::new();
            if let Ok(ctx) = cloud_service.validate_session(conn, &token) {
                let (p, f) = OutboxRepository::get_outbox_counts(conn, &ctx.merchant_account.id).unwrap_or((0, 0));
                pending_count = p;
                failed_count = f;

                let conf: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM sync_conflicts WHERE merchant_account_id = ?1 AND resolution_status = 'UNRESOLVED'",
                        params![ctx.merchant_account.id],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                conflict_count = conf as usize;

                current_cursor = OutboxRepository::get_local_pull_cursor(conn, &ctx.merchant_account.id).unwrap_or(0);

                let max_cloud: i64 = conn
                    .query_row(
                        "SELECT MAX(cloud_sequence) FROM cloud_sync_events WHERE merchant_account_id = ?1",
                        params![ctx.merchant_account.id],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                cloud_sequence = max_cloud;
            }
        }

        SyncWorkerStatusDto {
            status,
            is_online,
            is_running,
            last_run_at,
            last_success_at,
            last_error,
            pending_count,
            failed_count,
            conflict_count,
            current_cursor,
            cloud_sequence,
            stop_reason,
        }
    }

    /// Single non-blocking tick on an active DatabaseManager.
    pub fn tick_with_db(
        &self,
        db: &DatabaseManager,
        current_time: Option<SystemTime>,
    ) -> Result<WorkerTickResult, SyncError> {
        let mut result = Err(SyncError::Internal("Tick failed to execute".to_string()));
        let _ = db.with_connection(|conn| {
            result = self.tick_with_conn(conn, current_time);
            Ok(())
        });
        result
    }

    /// Single non-blocking tick on a SQLite Connection.
    /// Responsibilities:
    /// 1. Run if active
    /// 2. Check internet availability (if offline -> graceful OFFLINE state without failing pending items)
    /// 3. Push pending outbox events (respecting backoff retry schedule)
    /// 4. Pull cloud events & materialize locally
    /// 5. Acknowledge cursor
    /// 6. Update sync status
    /// 7. Automatically stop on:
    ///    - Device revoked (403 DEVICE_REVOKED)
    ///    - Merchant suspended (403 ACCOUNT_INACTIVE)
    ///    - Session expired (401 TOKEN_EXPIRED)
    pub fn tick_with_conn(
        &self,
        conn: &Connection,
        current_time: Option<SystemTime>,
    ) -> Result<WorkerTickResult, SyncError> {
        let now_time = current_time.unwrap_or_else(SystemTime::now);
        let now_str = format!("{:?}", now_time);

        {
            let mut lr = self.last_run_at.lock().unwrap();
            *lr = Some(now_str.clone());
        }

        // 1. If not running, exit early
        if !self.is_running.load(Ordering::SeqCst) {
            return Ok(WorkerTickResult::empty_stopped());
        }

        // 2. Network connectivity check
        if !self.is_online.load(Ordering::SeqCst) {
            let mut s = self.status.lock().unwrap();
            *s = WorkerHealthStatus::Offline;
            return Ok(WorkerTickResult::empty_offline());
        }

        // 3. Token check
        let token = match self.get_token() {
            Some(t) if !t.trim().is_empty() => t,
            _ => {
                self.pause_for_auth(Some("Authentication required: No auth token"));
                return Err(SyncError::Unauthorized("No auth token available for background sync".to_string()));
            }
        };

        let sync_service = SyncService::new();
        let cloud_service = CloudService::new();

        // 4. Validate Session Context
        let ctx = match cloud_service.validate_session(conn, &token) {
            Ok(c) => c,
            Err(err) => {
                let err_str = err.to_string();
                if err_str.contains("revoked") || err_str.contains("DEVICE_REVOKED") {
                    self.stop(Some("Device revoked"));
                    let mut s = self.status.lock().unwrap();
                    *s = WorkerHealthStatus::Failed;
                    let mut le = self.last_error.lock().unwrap();
                    *le = Some(err_str.clone());
                    return Err(SyncError::DeviceRevoked(err_str));
                } else if err_str.contains("suspended") || err_str.contains("not active") || err_str.contains("ACCOUNT_INACTIVE") {
                    self.stop(Some("Merchant suspended"));
                    let mut s = self.status.lock().unwrap();
                    *s = WorkerHealthStatus::Failed;
                    let mut le = self.last_error.lock().unwrap();
                    *le = Some(err_str.clone());
                    return Err(SyncError::Forbidden(err_str));
                } else if err_str.contains("expired") || err_str.contains("TOKEN_EXPIRED") || err_str.contains("Session expired") {
                    self.pause_for_auth(Some("Authentication required: Session expired"));
                    return Err(SyncError::Unauthorized(err_str));
                } else {
                    let mut s = self.status.lock().unwrap();
                    *s = WorkerHealthStatus::Failed;
                    let mut le = self.last_error.lock().unwrap();
                    *le = Some(err_str.clone());
                    return Err(SyncError::Internal(err_str));
                }
            }
        };

        // Transition to SYNCING
        {
            let mut s = self.status.lock().unwrap();
            *s = WorkerHealthStatus::Syncing;
        }

        // 5. Push pending outbox events (respecting backoff retry schedule)
        let ready_entries = match OutboxRepository::get_ready_outbox_events(conn, &ctx.merchant_account.id, Some(&ctx.device.id), now_time, 100) {
            Ok(e) => e,
            Err(e) => {
                let mut s = self.status.lock().unwrap();
                *s = WorkerHealthStatus::Failed;
                return Err(e);
            }
        };

        let mut pushed_count = 0;
        let mut duplicate_count = 0;
        let mut rejected_count = 0;
        let mut conflicts_count = 0;

        if !ready_entries.is_empty() {
            let event_ids: Vec<String> = ready_entries.iter().map(|e| e.event_id.clone()).collect();
            let events_to_push: Vec<SyncEvent> = ready_entries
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

            let _ = OutboxRepository::mark_in_flight(conn, &event_ids);

            match sync_service.process_push(conn, &ctx, push_req) {
                Ok(push_resp) => {
                    pushed_count = push_resp.accepted_events.len();
                    duplicate_count = push_resp.duplicate_events.len();
                    rejected_count = push_resp.rejected_events.len();
                    conflicts_count = push_resp.conflicts.len();

                    let mut ack_ids = push_resp.accepted_events;
                    ack_ids.extend(push_resp.duplicate_events);
                    if !ack_ids.is_empty() {
                        let _ = OutboxRepository::mark_acknowledged(conn, &ack_ids);
                    }

                    // For rejected events: record retry backoff failure
                    for rej in push_resp.rejected_events {
                        let _ = OutboxRepository::record_retry_failure(conn, &rej.event_id, &rej.reason, now_time);
                    }
                }
                Err(err) => {
                    // Push network / server failure: record retry backoff failure for each event
                    let err_msg = err.to_string();
                    for id in &event_ids {
                        let _ = OutboxRepository::record_retry_failure(conn, id, &err_msg, now_time);
                    }
                    let mut le = self.last_error.lock().unwrap();
                    *le = Some(err_msg);
                }
            }
        }

        // 6. Pull cloud updates
        let local_cursor = OutboxRepository::get_local_pull_cursor(conn, &ctx.merchant_account.id).unwrap_or(0);
        let pull_resp = match sync_service.process_pull(conn, &ctx, local_cursor, Some(100)) {
            Ok(p) => p,
            Err(e) => {
                let mut s = self.status.lock().unwrap();
                *s = WorkerHealthStatus::Failed;
                return Err(e);
            }
        };

        let pulled_count = pull_resp.events.len();
        let applied_count = sync_service.apply_pulled_events_locally(conn, &pull_resp.events, &ctx.device.id).unwrap_or(0);

        // 7. Advance local pull cursor & acknowledge on cloud
        let next_cursor = if pull_resp.next_cursor > local_cursor {
            let _ = OutboxRepository::set_local_pull_cursor(conn, &ctx.merchant_account.id, pull_resp.next_cursor);
            let _ = sync_service.process_ack(conn, &ctx, SyncAckRequest {
                device_id: ctx.device.id.clone(),
                cursor: pull_resp.next_cursor,
                event_ids: None,
            });
            pull_resp.next_cursor
        } else {
            local_cursor
        };

        // 8. Update status to CONNECTED
        {
            let mut s = self.status.lock().unwrap();
            *s = WorkerHealthStatus::Connected;
            let mut ls = self.last_success_at.lock().unwrap();
            *ls = Some(now_str);
            let mut le = self.last_error.lock().unwrap();
            *le = None;
        }

        Ok(WorkerTickResult {
            is_offline: false,
            is_stopped: false,
            pushed_count,
            duplicate_count,
            rejected_count,
            pulled_count,
            applied_count,
            conflicts_count,
            cursor: next_cursor,
        })
    }
}
