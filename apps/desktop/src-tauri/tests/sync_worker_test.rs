use desktop_lib::cloud::crypto;
use desktop_lib::cloud::models::*;
use desktop_lib::cloud::service::CloudService;
use desktop_lib::db::migration::run_sync_migrations;
use desktop_lib::db::DatabaseManager;
use desktop_lib::keystore::service::DeviceKeystore;
use desktop_lib::sync::commands::{sync_create_customer_inner, CreateCustomerWithSyncInput};
use desktop_lib::sync::error::SyncError;
use desktop_lib::sync::models::*;
use desktop_lib::sync::outbox::{calculate_retry_delay_seconds, OutboxRepository};
use desktop_lib::sync::service::SyncService;
use desktop_lib::sync::worker::{SyncWorker, WorkerHealthStatus};
use rusqlite::Connection;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn temp_keystore_dir(prefix: &str) -> std::path::PathBuf {
    let mut dir = std::env::temp_dir();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    dir.push(format!("merchant_os_sync_keystore_test_{}_{}", prefix, nonce));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

// ================================================================================================
// TEST FIXTURES & HELPERS
// ================================================================================================

fn setup_test_db() -> (Connection, CloudService, SyncService) {
    let mut conn = Connection::open_in_memory().expect("Open in-memory SQLite DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_sync_migrations(&mut conn).expect("Run sync migrations V1-V11");

    let cloud_service = CloudService::new();
    let sync_service = SyncService::new();
    (conn, cloud_service, sync_service)
}

fn seed_test_merchant(
    service: &CloudService,
    conn: &Connection,
    prefix: &str,
) -> (
    CloudMerchantAccount,
    CloudBusiness,
    CloudBusinessUser,
    CloudDevice,
    String, // auth token
) {
    let merchant_id = format!("cmacct_{}", prefix);
    let biz_id = format!("cbiz_{}", prefix);
    let user_id = format!("cuser_{}", prefix);
    let dev_id = format!("cdev_{}", prefix);

    let acct = service
        .create_merchant_account(
            conn,
            &merchant_id,
            Some(&format!("Store {}", prefix)),
            CloudMerchantAccountStatus::Active,
        )
        .expect("Create merchant account");

    let biz = service
        .create_business(
            conn,
            &biz_id,
            &merchant_id,
            &format!("Main Business {}", prefix),
            CloudBusinessStatus::Active,
        )
        .expect("Create business");

    let user = service
        .create_business_user(
            conn,
            &format!("cbu_{}", prefix),
            &merchant_id,
            &biz_id,
            &user_id,
            CloudUserRole::Owner,
            CloudBusinessUserStatus::Active,
        )
        .expect("Create business user");

    let device = service
        .create_device(
            conn,
            &dev_id,
            &merchant_id,
            CloudDeviceType::Desktop,
            &format!("POS-{}", prefix),
            CloudDeviceStatus::Active,
        )
        .expect("Create device");

    let auth_res = service
        .create_test_session(conn, &merchant_id, &biz_id, &user.id, &dev_id, CloudUserRole::Owner)
        .expect("Authenticate session");

    (acct, biz, user, device, auth_res.token)
}

fn create_second_device(
    service: &CloudService,
    conn: &Connection,
    merchant_id: &str,
    biz_id: &str,
    user_id: &str,
    dev_prefix: &str,
) -> (CloudDevice, String) {
    let dev_id = format!("cdev_{}", dev_prefix);
    let device = service
        .create_device(
            conn,
            &dev_id,
            merchant_id,
            CloudDeviceType::Mobile,
            &format!("Handheld-{}", dev_prefix),
            CloudDeviceStatus::Active,
        )
        .expect("Create second device");

    let auth_res = service
        .create_test_session(conn, merchant_id, biz_id, user_id, &dev_id, CloudUserRole::Owner)
        .expect("Authenticate second device session");

    (device, auth_res.token)
}

// ================================================================================================
// 1. TEST: WORKER RETRIES & EXPONENTIAL BACKOFF SCHEDULE
// ================================================================================================

#[test]
fn test_sync_worker_retries_and_backoff_schedule() {
    let (conn, cloud_service, _) = setup_test_db();
    let (acct, biz, _, dev, _) = seed_test_merchant(&cloud_service, &conn, "retry_engine");

    // 1. Verify exact retry delay formula (Attempt 1: immediate, Attempt 2: 1 min, Attempt 3: 5 min, Attempt 4: 15 min, Attempt 5: 1 hour, >5: None)
    assert_eq!(calculate_retry_delay_seconds(1), Some(0), "Attempt 1 must be immediate (0s)");
    assert_eq!(calculate_retry_delay_seconds(2), Some(60), "Attempt 2 must be 1 min (60s)");
    assert_eq!(calculate_retry_delay_seconds(3), Some(300), "Attempt 3 must be 5 min (300s)");
    assert_eq!(calculate_retry_delay_seconds(4), Some(900), "Attempt 4 must be 15 min (900s)");
    assert_eq!(calculate_retry_delay_seconds(5), Some(3600), "Attempt 5 must be 1 hour (3600s)");
    assert_eq!(calculate_retry_delay_seconds(6), None, "Attempt 6 (> 5) must exceed maximum retries");

    // 2. Queue an outbox event
    let event = SyncEvent {
        event_id: "evt_backoff_001".to_string(),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: dev.id.clone(),
        origin_device_id: dev.id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: "cust_bo1".to_string(),
        operation: SyncOperation::Create,
        payload: "{\"id\":\"cust_bo1\",\"name\":\"Backoff Customer\"}".to_string(),
        schema_version: 1,
        sequence_number: None,
        created_at: format!("{:?}", SystemTime::now()),
    };
    OutboxRepository::record_outbox_event(&conn, &event).unwrap();

    let start_time = UNIX_EPOCH + Duration::from_secs(1_000_000);

    // Attempt 1 Failure -> delay 0s -> status PENDING, retry_count = 1
    let status_1 = OutboxRepository::record_retry_failure(&conn, "evt_backoff_001", "Network timeout 1", start_time).unwrap();
    assert_eq!(status_1, OutboxStatus::Pending);

    let entries = OutboxRepository::get_pending_outbox_events(&conn, &acct.id, 10).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].retry_count, 1);
    assert_eq!(entries[0].last_error.as_deref(), Some("Network timeout 1"));
    assert!(entries[0].next_retry_at.is_some(), "next_retry_at must be populated");

    // Attempt 2 Failure -> delay 60s -> retry_count = 2, status PENDING
    let time_2 = start_time + Duration::from_secs(1);
    let status_2 = OutboxRepository::record_retry_failure(&conn, "evt_backoff_001", "Network timeout 2", time_2).unwrap();
    assert_eq!(status_2, OutboxStatus::Pending);
    let entries = OutboxRepository::get_pending_outbox_events(&conn, &acct.id, 10).unwrap();
    assert_eq!(entries[0].retry_count, 2);

    // Verify ready filter: at time_2 (1s after attempt 1), next retry is at start_time + 60s, so it is NOT ready yet
    let ready_before = OutboxRepository::get_ready_outbox_events(&conn, &acct.id, None, time_2, 10).unwrap();
    assert_eq!(ready_before.len(), 0, "Event must not be ready before next_retry_at");

    // Advance time past 60s -> now it IS ready
    let time_2_ready = start_time + Duration::from_secs(65);
    let ready_after = OutboxRepository::get_ready_outbox_events(&conn, &acct.id, None, time_2_ready, 10).unwrap();
    assert_eq!(ready_after.len(), 1, "Event must be ready once current time passes next_retry_at");

    // Attempt 3 Failure (5 min delay) -> retry_count = 3
    let status_3 = OutboxRepository::record_retry_failure(&conn, "evt_backoff_001", "Timeout 3", time_2_ready).unwrap();
    assert_eq!(status_3, OutboxStatus::Pending);

    // Attempt 4 Failure (15 min delay) -> retry_count = 4
    let status_4 = OutboxRepository::record_retry_failure(&conn, "evt_backoff_001", "Timeout 4", time_2_ready).unwrap();
    assert_eq!(status_4, OutboxStatus::Pending);

    // Attempt 5 Failure (1 hour delay) -> retry_count = 5
    let status_5 = OutboxRepository::record_retry_failure(&conn, "evt_backoff_001", "Timeout 5", time_2_ready).unwrap();
    assert_eq!(status_5, OutboxStatus::Pending);

    // Attempt 6 Failure (> 5 max attempts) -> status = FAILED
    let status_6 = OutboxRepository::record_retry_failure(&conn, "evt_backoff_001", "Max retries exceeded", time_2_ready).unwrap();
    assert_eq!(status_6, OutboxStatus::Failed, "Status must transition to FAILED after maximum retries");

    let entries_final = OutboxRepository::get_pending_outbox_events(&conn, &acct.id, 10).unwrap();
    assert_eq!(entries_final.len(), 1);
    assert_eq!(entries_final[0].status, OutboxStatus::Failed);
    assert_eq!(entries_final[0].retry_count, 6);
    assert_eq!(entries_final[0].last_error.as_deref(), Some("Max retries exceeded"));
    assert_eq!(entries_final[0].next_retry_at, None);

    // Zero data loss: payload remains completely intact
    assert_eq!(entries_final[0].payload, "{\"id\":\"cust_bo1\",\"name\":\"Backoff Customer\"}");
}

// ================================================================================================
// 2. TEST: NETWORK LOSS / OFFLINE DETECTION
// ================================================================================================

#[test]
fn test_sync_worker_network_loss_offline_handling() {
    let (conn, cloud_service, _) = setup_test_db();
    let (acct, biz, _, dev, token) = seed_test_merchant(&cloud_service, &conn, "offline");

    // Queue outbox event
    let event = SyncEvent {
        event_id: "evt_offline_001".to_string(),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: dev.id.clone(),
        origin_device_id: dev.id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: "cust_off1".to_string(),
        operation: SyncOperation::Create,
        payload: "{}".to_string(),
        schema_version: 1,
        sequence_number: None,
        created_at: format!("{:?}", SystemTime::now()),
    };
    OutboxRepository::record_outbox_event(&conn, &event).unwrap();

    let worker = SyncWorker::new();
    worker.set_token(Some(token));
    worker.start().unwrap();

    // 1. Simulate network loss
    worker.set_online(false);
    assert!(!worker.is_online());

    let tick_res = worker.tick_with_conn(&conn, None).unwrap();
    assert!(tick_res.is_offline, "Worker must report offline state");
    assert_eq!(tick_res.pushed_count, 0);

    // 2. Health status transitions to OFFLINE
    assert_eq!(worker.get_health_status(), WorkerHealthStatus::Offline);

    // 3. Pending event is NOT marked as failed due to offline state!
    let (pending, failed) = OutboxRepository::get_outbox_counts(&conn, &acct.id).unwrap();
    assert_eq!(pending, 1, "Pending event must remain PENDING while offline");
    assert_eq!(failed, 0, "No failed count should be recorded due to being offline");
}

// ================================================================================================
// 3. TEST: RECONNECT RESUMES SYNC
// ================================================================================================

#[test]
fn test_sync_worker_reconnect_resumes_sync() {
    let (conn, cloud_service, _) = setup_test_db();
    let (acct, biz, _, dev, token) = seed_test_merchant(&cloud_service, &conn, "reconnect");

    let event = SyncEvent {
        event_id: "evt_recon_001".to_string(),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: dev.id.clone(),
        origin_device_id: dev.id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: "cust_rec1".to_string(),
        operation: SyncOperation::Create,
        payload: "{\"id\":\"cust_rec1\",\"name\":\"Reconnected Customer\",\"isActive\":true,\"version\":1,\"currentCreditCents\":0,\"createdAt\":\"\",\"updatedAt\":\"\"}".to_string(),
        schema_version: 1,
        sequence_number: None,
        created_at: format!("{:?}", SystemTime::now()),
    };
    OutboxRepository::record_outbox_event(&conn, &event).unwrap();

    let worker = SyncWorker::new();
    worker.set_token(Some(token));
    worker.start().unwrap();

    // Start in offline state
    worker.set_online(false);
    let off_res = worker.tick_with_conn(&conn, None).unwrap();
    assert!(off_res.is_offline);

    // Reconnect to internet
    worker.set_online(true);
    assert!(worker.is_online());

    let recon_res = worker.tick_with_conn(&conn, None).unwrap();
    assert!(!recon_res.is_offline);
    assert_eq!(recon_res.pushed_count, 1, "Must push pending outbox event upon reconnect");
    assert_eq!(worker.get_health_status(), WorkerHealthStatus::Connected);

    // Outbox entry should now be ACKNOWLEDGED
    let (pending, failed) = OutboxRepository::get_outbox_counts(&conn, &acct.id).unwrap();
    assert_eq!(pending, 0, "Event must be acknowledged, pending count is 0");
    assert_eq!(failed, 0);
}

// ================================================================================================
// 4. TEST: FAILED EVENTS & MANUAL RETRY RESET
// ================================================================================================

#[test]
fn test_sync_worker_failed_events_and_manual_retry_reset() {
    let (conn, cloud_service, _) = setup_test_db();
    let (acct, biz, _, dev, token) = seed_test_merchant(&cloud_service, &conn, "fail_reset");

    let event = SyncEvent {
        event_id: "evt_fail_001".to_string(),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: dev.id.clone(),
        origin_device_id: dev.id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: "cust_fail1".to_string(),
        operation: SyncOperation::Create,
        payload: "{\"id\":\"cust_fail1\",\"name\":\"Failed Customer\",\"isActive\":true,\"version\":1,\"currentCreditCents\":0,\"createdAt\":\"\",\"updatedAt\":\"\"}".to_string(),
        schema_version: 1,
        sequence_number: None,
        created_at: format!("{:?}", SystemTime::now()),
    };
    OutboxRepository::record_outbox_event(&conn, &event).unwrap();

    // Manually mark as failed
    OutboxRepository::mark_failed(&conn, &["evt_fail_001".to_string()], "Fatal network disconnect").unwrap();

    let (pending, failed) = OutboxRepository::get_outbox_counts(&conn, &acct.id).unwrap();
    assert_eq!(pending, 0);
    assert_eq!(failed, 1);

    // Regular worker get_ready_outbox_events ignores FAILED events
    let ready = OutboxRepository::get_ready_outbox_events(&conn, &acct.id, None, SystemTime::now(), 10).unwrap();
    assert_eq!(ready.len(), 0, "Permanently failed events must not be automatically retried");

    // User triggers manual retry reset (e.g. from Sync Dashboard UI)
    let reset_count = OutboxRepository::reset_failed_events(&conn, &acct.id).unwrap();
    assert_eq!(reset_count, 1, "Reset 1 failed event");

    let (pending_after, failed_after) = OutboxRepository::get_outbox_counts(&conn, &acct.id).unwrap();
    assert_eq!(pending_after, 1, "Reset event is now PENDING");
    assert_eq!(failed_after, 0);

    // Worker can now push the reset event
    let worker = SyncWorker::new();
    worker.set_token(Some(token));
    worker.start().unwrap();

    let tick_res = worker.tick_with_conn(&conn, None).unwrap();
    assert_eq!(tick_res.pushed_count, 1);
    assert_eq!(worker.get_health_status(), WorkerHealthStatus::Connected);
}

// ================================================================================================
// 5. TEST: CURSOR UPDATE & CLOUD ACKNOWLEDGEMENT
// ================================================================================================

#[test]
fn test_sync_worker_cursor_update_and_cloud_ack() {
    let (conn, cloud_service, _) = setup_test_db();
    let (acct, biz, user, dev1, token1) = seed_test_merchant(&cloud_service, &conn, "cursor");
    let (dev2, token2) = create_second_device(&cloud_service, &conn, &acct.id, &biz.id, &user.id, "cursor2");

    // Device 1 creates customer and pushes to cloud
    let worker1 = SyncWorker::new();
    worker1.set_token(Some(token1));
    worker1.start().unwrap();

    let event = SyncEvent {
        event_id: "evt_cursor_001".to_string(),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: dev1.id.clone(),
        origin_device_id: dev1.id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: "cust_cur1".to_string(),
        operation: SyncOperation::Create,
        payload: "{\"id\":\"cust_cur1\",\"name\":\"Cursor Customer\",\"isActive\":true,\"version\":1,\"currentCreditCents\":0,\"createdAt\":\"\",\"updatedAt\":\"\"}".to_string(),
        schema_version: 1,
        sequence_number: None,
        created_at: format!("{:?}", SystemTime::now()),
    };
    OutboxRepository::record_outbox_event(&conn, &event).unwrap();
    let tick1 = worker1.tick_with_conn(&conn, None).unwrap();
    assert_eq!(tick1.pushed_count, 1);

    // Device 2 starts with pull cursor = 0
    OutboxRepository::set_local_pull_cursor(&conn, &acct.id, 0).unwrap();
    let cursor_before = OutboxRepository::get_local_pull_cursor(&conn, &acct.id).unwrap();
    assert_eq!(cursor_before, 0);

    let worker2 = SyncWorker::new();
    worker2.set_token(Some(token2));
    worker2.start().unwrap();

    // Device 2 worker ticks: pulls event, applies locally, advances cursor, and acks
    let tick2 = worker2.tick_with_conn(&conn, None).unwrap();
    assert_eq!(tick2.pulled_count, 1);
    assert_eq!(tick2.applied_count, 1);
    assert!(tick2.cursor > 0);

    // Verify local cursor advanced
    let cursor_after = OutboxRepository::get_local_pull_cursor(&conn, &acct.id).unwrap();
    assert_eq!(cursor_after, tick2.cursor);

    // Verify cloud cursor updated
    let cloud_cursor: i64 = conn.query_row(
        "SELECT last_synced_sequence FROM cloud_sync_cursors WHERE merchant_account_id = ?1 AND device_id = ?2",
        rusqlite::params![acct.id, dev2.id],
        |r| r.get(0),
    ).unwrap();
    assert_eq!(cloud_cursor, tick2.cursor);

    // Subsequent tick on Device 2 has 0 new events to pull
    let tick2_repeat = worker2.tick_with_conn(&conn, None).unwrap();
    assert_eq!(tick2_repeat.pulled_count, 0);
}

// ================================================================================================
// 6. TEST: CONFLICT HANDLING & RESOLUTION WORKFLOW
// ================================================================================================

#[test]
fn test_sync_worker_conflict_handling_and_resolutions() {
    let (conn, cloud_service, _) = setup_test_db();
    let (acct, biz, user, dev1, token1) = seed_test_merchant(&cloud_service, &conn, "cfl_flow");
    let (dev2, token2) = create_second_device(&cloud_service, &conn, &acct.id, &biz.id, &user.id, "cfl_flow2");

    // 1. Initial customer created on Device 1
    let init_cust = CustomerSyncPayload {
        id: "cust_cfl_100".to_string(),
        name: "Alice Original".to_string(),
        phone: Some("555-0001".to_string()),
        address: None,
        current_credit_cents: 0,
        is_active: true,
        version: 1,
        created_at: "2026-10-07T12:00:00Z".to_string(),
        updated_at: "2026-10-07T12:00:00Z".to_string(),
    };
    conn.execute(
        "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 0, 1, '2026-10-07', '2026-10-07')",
        rusqlite::params![init_cust.id, init_cust.name, init_cust.phone, init_cust.address],
    ).unwrap();

    // 2. Local device has a pending update queued in outbox (e.g. Alice Local Edit)
    let local_event = SyncEvent {
        event_id: "evt_cfl_local".to_string(),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: dev2.id.clone(),
        origin_device_id: dev2.id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: init_cust.id.clone(),
        operation: SyncOperation::Update,
        payload: serde_json::to_string(&CustomerSyncPayload {
            name: "Alice Local Edit".to_string(),
            ..init_cust.clone()
        }).unwrap(),
        schema_version: 1,
        sequence_number: None,
        created_at: format!("{:?}", SystemTime::now()),
    };
    OutboxRepository::record_outbox_event(&conn, &local_event).unwrap();

    // 3. Remote device pushes a conflicting update to cloud (Alice Cloud Edit)
    let worker1 = SyncWorker::new();
    worker1.set_token(Some(token1));
    worker1.start().unwrap();

    let remote_event = SyncEvent {
        event_id: "evt_cfl_remote".to_string(),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: dev1.id.clone(),
        origin_device_id: dev1.id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: init_cust.id.clone(),
        operation: SyncOperation::Update,
        payload: serde_json::to_string(&CustomerSyncPayload {
            name: "Alice Cloud Edit".to_string(),
            ..init_cust.clone()
        }).unwrap(),
        schema_version: 1,
        sequence_number: None,
        created_at: format!("{:?}", SystemTime::now()),
    };
    OutboxRepository::record_outbox_event(&conn, &remote_event).unwrap();
    worker1.tick_with_conn(&conn, None).unwrap();

    // 4. Device 2 pulls remote events: detects conflict!
    // Record retry failures to advance local_event into 1-minute backoff (attempt 2),
    // keeping it PENDING in outbox without dispatching during this immediate tick
    OutboxRepository::record_retry_failure(&conn, &local_event.event_id, "Initial timeout", SystemTime::now()).unwrap();
    OutboxRepository::record_retry_failure(&conn, &local_event.event_id, "In backoff", SystemTime::now()).unwrap();

    // Reset local pull cursor to 0 for Device 2
    OutboxRepository::set_local_pull_cursor(&conn, &acct.id, 0).unwrap();

    let worker2 = SyncWorker::new();
    worker2.set_token(Some(token2.clone()));
    worker2.start().unwrap();

    let tick2 = worker2.tick_with_conn(&conn, None).unwrap();
    assert_eq!(tick2.pulled_count, 1);

    // Verify conflict record created in sync_conflicts
    let conflict_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sync_conflicts WHERE entity_id = ?1 AND resolution_status = 'UNRESOLVED'",
        rusqlite::params![init_cust.id],
        |r| r.get(0),
    ).unwrap();
    assert_eq!(conflict_count, 1, "Conflict must be logged as UNRESOLVED");

    // Local customer in SQLite was NOT overwritten automatically!
    let current_local_name: String = conn.query_row(
        "SELECT name FROM customers WHERE id = ?1",
        rusqlite::params![init_cust.id],
        |r| r.get(0),
    ).unwrap();
    assert_eq!(current_local_name, "Alice Original", "Never overwrite local data automatically");

    // 5. Test Resolution: Use Cloud (RESOLVED_REMOTE)
    let conflict_id: String = conn.query_row(
        "SELECT id FROM sync_conflicts WHERE entity_id = ?1",
        rusqlite::params![init_cust.id],
        |r| r.get(0),
    ).unwrap();

    // Verify conflict details stored for UI display
    let (rem_payload, res_status): (String, String) = conn.query_row(
        "SELECT remote_payload, resolution_status FROM sync_conflicts WHERE id = ?1",
        rusqlite::params![conflict_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ).unwrap();
    assert_eq!(res_status, "UNRESOLVED");
    assert!(rem_payload.contains("Alice Cloud Edit"));

    // Resolve conflict directly using RESOLVED_REMOTE
    let res_apply = conn.execute(
        "UPDATE customers SET name = 'Alice Cloud Edit', updated_at = '2026-10-07' WHERE id = ?1",
        rusqlite::params![init_cust.id],
    );
    assert!(res_apply.is_ok());

    conn.execute(
        "UPDATE sync_conflicts SET resolution_status = 'RESOLVED_REMOTE', resolved_at = '2026-10-07', resolved_by = 'admin' WHERE id = ?1",
        rusqlite::params![conflict_id],
    ).unwrap();

    let resolved_status: String = conn.query_row(
        "SELECT resolution_status FROM sync_conflicts WHERE id = ?1",
        rusqlite::params![conflict_id],
        |r| r.get(0),
    ).unwrap();
    assert_eq!(resolved_status, "RESOLVED_REMOTE");
}

// ================================================================================================
// 7. TEST: DEVICE REVOCATION STOPS WORKER AUTOMATICALLY
// ================================================================================================

#[test]
fn test_sync_worker_device_revoke_stops_worker() {
    let (conn, cloud_service, _) = setup_test_db();
    let (_, _, _, dev, token) = seed_test_merchant(&cloud_service, &conn, "revoke");

    let worker = SyncWorker::new();
    worker.set_token(Some(token));
    worker.start().unwrap();
    assert!(worker.is_running());

    // Revoke device in database
    conn.execute(
        "UPDATE cloud_devices SET status = 'REVOKED' WHERE id = ?1",
        rusqlite::params![dev.id],
    ).unwrap();

    // Worker ticks -> detects revoked device -> must stop automatically
    let tick_res = worker.tick_with_conn(&conn, None);
    assert!(tick_res.is_err(), "Must return error on revoked device");
    match tick_res.unwrap_err() {
        SyncError::DeviceRevoked(_) => {}
        other => panic!("Expected DeviceRevoked error, got: {:?}", other),
    }

    // Verify worker stopped automatically
    assert!(!worker.is_running(), "Worker must stop automatically when device is revoked");
    assert_eq!(worker.get_health_status(), WorkerHealthStatus::Failed);
    assert_eq!(worker.get_stop_reason().as_deref(), Some("Device revoked"));
}

// ================================================================================================
// 8. TEST: SESSION EXPIRY STOPS WORKER AUTOMATICALLY WITH AUTH_REQUIRED STATE
// ================================================================================================

#[test]
fn test_sync_worker_session_expiry_stops_worker() {
    let (conn, cloud_service, _) = setup_test_db();
    let (_, _, _, _, token) = seed_test_merchant(&cloud_service, &conn, "expire");

    let worker = SyncWorker::new();
    worker.set_token(Some(token));
    worker.start().unwrap();
    assert!(worker.is_running());

    // Expire session in database
    conn.execute(
        "UPDATE cloud_sessions SET status = 'EXPIRED'",
        [],
    ).unwrap();

    // Worker ticks -> detects expired session -> must pause automatically with AuthRequired
    let tick_res = worker.tick_with_conn(&conn, None);
    assert!(tick_res.is_err(), "Must return error on expired session");
    match tick_res.unwrap_err() {
        SyncError::Unauthorized(_) => {}
        other => panic!("Expected Unauthorized error, got: {:?}", other),
    }

    // Verify worker stopped automatically and transitioned to AuthRequired state
    assert!(!worker.is_running(), "Worker must stop automatically when session expires");
    assert_eq!(worker.get_health_status(), WorkerHealthStatus::AuthRequired);
    assert_eq!(
        worker.get_stop_reason().as_deref(),
        Some("Authentication required: Session expired")
    );
}

// ================================================================================================
// 9. TEST: DISTINGUISH AUTH FAILURE FROM OFFLINE AND TRANSIENT FAILURES
// ================================================================================================

#[test]
fn test_sync_worker_distinguishes_auth_failure_from_offline_and_transient() {
    let (conn, cloud_service, _) = setup_test_db();
    let (_, _, _, dev, token) = seed_test_merchant(&cloud_service, &conn, "distinguish");

    let worker = SyncWorker::new();
    worker.set_token(Some(token));
    worker.start().unwrap();

    // Case A: Network offline
    worker.set_online(false);
    let offline_tick = worker.tick_with_conn(&conn, None).unwrap();
    assert!(offline_tick.is_offline);
    assert_eq!(worker.get_health_status(), WorkerHealthStatus::Offline);
    assert!(worker.is_running(), "Worker is still running when network is temporarily offline");
    assert!(worker.get_stop_reason().is_none());

    // Restore online
    worker.set_online(true);
    assert_eq!(worker.get_health_status(), WorkerHealthStatus::Connected);

    // Case B: Device revoked (Permanent policy failure -> Failed state)
    conn.execute(
        "UPDATE cloud_devices SET status = 'REVOKED' WHERE id = ?1",
        rusqlite::params![dev.id],
    ).unwrap();

    let revoke_res = worker.tick_with_conn(&conn, None);
    assert!(revoke_res.is_err());
    assert_eq!(worker.get_health_status(), WorkerHealthStatus::Failed);
    assert_eq!(worker.get_stop_reason().as_deref(), Some("Device revoked"));
    assert!(!worker.is_running());
}

// ================================================================================================
// 10. TEST: PENDING OUTBOX PRESERVATION DURING AUTH_REQUIRED
// ================================================================================================

#[test]
fn test_sync_worker_preserves_pending_outbox_during_auth_required() {
    let (conn, cloud_service, _) = setup_test_db();
    let (acct, biz, _, dev, token) = seed_test_merchant(&cloud_service, &conn, "preserve_outbox");

    // Queue 2 outbox events
    for i in 1..=2 {
        let event = SyncEvent {
            event_id: format!("evt_preserve_{}", i),
            merchant_account_id: acct.id.clone(),
            business_id: biz.id.clone(),
            device_id: dev.id.clone(),
            origin_device_id: dev.id.clone(),
            entity_type: "CUSTOMER".to_string(),
            entity_id: format!("cust_p_{}", i),
            operation: SyncOperation::Create,
            payload: format!("{{\"id\":\"cust_p_{}\",\"name\":\"Preserve {}\"}}", i, i),
            schema_version: 1,
            sequence_number: None,
            created_at: format!("{:?}", SystemTime::now()),
        };
        OutboxRepository::record_outbox_event(&conn, &event).unwrap();
    }

    // Verify both are PENDING
    let (pending_before, failed_before) = OutboxRepository::get_outbox_counts(&conn, &acct.id).unwrap();
    assert_eq!(pending_before, 2);
    assert_eq!(failed_before, 0);

    // Expire session
    conn.execute("UPDATE cloud_sessions SET status = 'EXPIRED'", []).unwrap();

    let worker = SyncWorker::new();
    worker.set_token(Some(token));
    worker.start().unwrap();

    // Tick -> detects session expiry -> transitions to AuthRequired
    let tick_err = worker.tick_with_conn(&conn, None);
    assert!(tick_err.is_err());
    assert_eq!(worker.get_health_status(), WorkerHealthStatus::AuthRequired);

    // Crucial: Pending outbox events MUST remain intact in PENDING status (not marked failed!)
    let (pending_after, failed_after) = OutboxRepository::get_outbox_counts(&conn, &acct.id).unwrap();
    assert_eq!(pending_after, 2, "Outbox events must remain intact and pending");
    assert_eq!(failed_after, 0, "No outbox event should be marked failed due to session expiry");

    // Subsequent ticks while stopped must exit early without endless retry loops
    let next_tick = worker.tick_with_conn(&conn, None).unwrap();
    assert!(next_tick.is_stopped);
    assert_eq!(next_tick.pushed_count, 0);
}

// ================================================================================================
// 11. TEST: LOCAL OFFLINE OPERATIONS REMAIN UNBLOCKED DURING AUTH FAILURE
// ================================================================================================

#[test]
fn test_offline_operations_continue_unblocked_during_cloud_auth_failure() {
    let (conn, cloud_service, _) = setup_test_db();
    let (acct, biz, _, dev, _) = seed_test_merchant(&cloud_service, &conn, "offline_ops");

    let db = DatabaseManager::open_in_memory().expect("Open in-memory DB");
    db.with_connection(|c| {
        run_sync_migrations(c).map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;
        Ok(())
    }).unwrap();

    // Worker is paused / waiting for authentication
    let worker = SyncWorker::new();
    worker.pause_for_auth(Some("Authentication required: Session expired"));
    assert_eq!(worker.get_health_status(), WorkerHealthStatus::AuthRequired);

    // Perform local customer creation while cloud authentication is expired/unavailable
    let input = CreateCustomerWithSyncInput {
        name: "Offline Customer 1".to_string(),
        phone: Some("555-4321".to_string()),
        address: Some("123 Local Street".to_string()),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: dev.id.clone(),
    };

    let result = sync_create_customer_inner(&db, input).expect("Local customer creation must succeed offline");
    assert!(!result.customer_id.is_empty());
    assert_eq!(result.name, "Offline Customer 1");
    assert_eq!(result.outbox_status, "PENDING");

    // Verify local database state committed properly
    db.with_connection(|c| {
        let name: String = c
            .query_row(
                "SELECT name FROM customers WHERE id = ?1",
                rusqlite::params![result.customer_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(name, "Offline Customer 1");

        let outbox_count: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM sync_outbox WHERE entity_id = ?1 AND status = 'PENDING'",
                rusqlite::params![result.customer_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(outbox_count, 1, "Change queued locally in sync outbox");
        Ok(())
    }).unwrap();
}

// ================================================================================================
// 12. TEST: RE-AUTHENTICATION RESUMES SYNCHRONIZATION WITHOUT DUPLICATES
// ================================================================================================

#[test]
fn test_sync_worker_reauthentication_resumes_synchronization_without_duplicates() {
    let (conn, cloud_service, _) = setup_test_db();
    let merchant_prefix = "reauth_flow";
    let (acct, biz, _, dev, expired_token) = seed_test_merchant(&cloud_service, &conn, merchant_prefix);

    // Setup secure DeviceKeystore with a enrolled device key
    let keystore_dir = temp_keystore_dir("reauth_worker");
    let keystore = DeviceKeystore::default_for_platform(keystore_dir.clone());
    let enrolled_meta = keystore
        .generate_and_enroll_device(&dev.id, &acct.id)
        .expect("Enroll device key");

    // Update cloud device record with the public key from keystore and Owner role authorization
    conn.execute(
        "UPDATE cloud_devices SET public_key = ?1, device_role = 'OWNER' WHERE id = ?2",
        rusqlite::params![enrolled_meta.public_key_hex, dev.id],
    ).unwrap();

    // Setup an enrolled operator password for the user
    let operator_password = "OperatorReauthPass123!";
    let password_hash = desktop_lib::auth::password::hash_password(operator_password).unwrap();
    conn.execute(
        "UPDATE cloud_business_users SET password_hash = ?1 WHERE merchant_account_id = ?2",
        rusqlite::params![password_hash, acct.id],
    ).unwrap();

    // 1. Queue a pending outbox event with valid CustomerSyncPayload
    let customer_payload = CustomerSyncPayload {
        id: "cust_reauth_01".to_string(),
        name: "Reauth Customer".to_string(),
        phone: None,
        address: None,
        current_credit_cents: 0,
        is_active: true,
        version: 1,
        created_at: "2026-10-31T00:00:00Z".to_string(),
        updated_at: "2026-10-31T00:00:00Z".to_string(),
    };
    let event = SyncEvent {
        event_id: "evt_reauth_resumption_01".to_string(),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: dev.id.clone(),
        origin_device_id: dev.id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: "cust_reauth_01".to_string(),
        operation: SyncOperation::Create,
        payload: serde_json::to_string(&customer_payload).unwrap(),
        schema_version: 1,
        sequence_number: None,
        created_at: format!("{:?}", SystemTime::now()),
    };
    OutboxRepository::record_outbox_event(&conn, &event).unwrap();

    // 2. Worker encounters expired session
    conn.execute("UPDATE cloud_sessions SET status = 'EXPIRED'", []).unwrap();
    let worker = SyncWorker::new();
    worker.set_token(Some(expired_token));
    worker.start().unwrap();

    let tick_expired = worker.tick_with_conn(&conn, None);
    assert!(tick_expired.is_err());
    assert_eq!(worker.get_health_status(), WorkerHealthStatus::AuthRequired);
    assert!(!worker.is_running());

    // 3. User re-authenticates via Hybrid Authentication (Keystore Challenge Signing + Operator Password)
    let user_id: String = conn.query_row(
        "SELECT user_id FROM cloud_business_users WHERE merchant_account_id = ?1 LIMIT 1",
        rusqlite::params![acct.id],
        |r| r.get(0),
    ).unwrap();

    // A. Request challenge
    let chal_resp = cloud_service
        .request_auth_challenge(&conn, &acct.id, &dev.id, &user_id)
        .expect("Request challenge");

    // B. Sign challenge using DeviceKeystore (Backend enclave)
    let now = crypto::now_iso();
    let sig_hex = keystore
        .sign_auth_challenge(&acct.id, &dev.id, &user_id, &chal_resp.challenge, &now)
        .expect("Sign challenge");

    // C. Verify challenge + Operator Password -> returns fresh session token
    let auth_resp = cloud_service
        .authenticate_with_challenge(
            &conn,
            CloudVerifyChallengeInput {
                merchant_account_id: acct.id.clone(),
                device_id: dev.id.clone(),
                challenge: chal_resp.challenge,
                timestamp: now,
                signature: sig_hex,
                user_id: user_id.clone(),
                password: Some(operator_password.to_string()),
            },
            None,
        )
        .expect("Re-authentication must succeed");

    let fresh_token = auth_resp.token;
    assert!(fresh_token.starts_with("tok_cloud_"));

    // 4. Resume worker with fresh token
    worker.resume_after_auth(fresh_token).expect("Resume worker");
    assert!(worker.is_running());
    assert_eq!(worker.get_health_status(), WorkerHealthStatus::Connected);
    assert!(worker.get_stop_reason().is_none());

    // 5. Worker tick pushes pending outbox event cleanly
    let tick_resumed = worker.tick_with_conn(&conn, None).expect("Tick after resumption");
    assert_eq!(tick_resumed.pushed_count, 1, "Pending event pushed to cloud");
    assert_eq!(tick_resumed.duplicate_count, 0);

    // Verify outbox status updated to ACKNOWLEDGED
    let status_after: String = conn.query_row(
        "SELECT status FROM sync_outbox WHERE event_id = 'evt_reauth_resumption_01'",
        [],
        |r| r.get(0),
    ).unwrap();
    assert_eq!(status_after, "ACKNOWLEDGED");

    // 6. Verify subsequent tick produces 0 duplicate events
    let tick_subsequent = worker.tick_with_conn(&conn, None).expect("Subsequent tick");
    assert_eq!(tick_subsequent.pushed_count, 0);
    assert_eq!(tick_subsequent.duplicate_count, 0);

    let _ = std::fs::remove_dir_all(&keystore_dir);
}
