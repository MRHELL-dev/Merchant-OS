use desktop_lib::cloud::api::CloudApiRouter;
use desktop_lib::cloud::models::*;
use desktop_lib::cloud::service::CloudService;
use desktop_lib::db::migration::{run_sync_migrations, SYNC_TABLES};
use desktop_lib::db::DatabaseManager;
use desktop_lib::sync::commands::*;
use desktop_lib::sync::models::*;
use desktop_lib::sync::outbox::OutboxRepository;
use desktop_lib::sync::service::SyncService;
use rusqlite::Connection;
use std::time::SystemTime;

// ================================================================================================
// TEST FIXTURES & HELPERS
// ================================================================================================

fn setup_test_db() -> (Connection, CloudService, SyncService) {
    let mut conn = Connection::open_in_memory().expect("Open in-memory SQLite DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    run_sync_migrations(&mut conn).expect("Run sync migrations V1-V10");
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
    String, // token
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
// TESTS
// ================================================================================================

#[test]
fn test_sync_tables_exist_and_compatible() {
    let (conn, _, _) = setup_test_db();
    for table in SYNC_TABLES {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name = ?1",
                rusqlite::params![table],
                |r| r.get(0),
            )
            .expect("Query table existence");
        assert_eq!(count, 1, "Table '{}' must exist after V10 migration", table);
    }
}

#[test]
fn test_outbox_atomic_customer_creation() {
    let (conn, cloud_service, _) = setup_test_db();
    let (acct, biz, _, dev, _) = seed_test_merchant(&cloud_service, &conn, "atomic1");

    let db = DatabaseManager::open_in_memory().expect("Open manager");
    db.with_connection(|c| {
        run_sync_migrations(c).map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
    }).unwrap();

    let input = CreateCustomerWithSyncInput {
        name: "Acme Grocery".to_string(),
        phone: Some("555-123-4567".to_string()),
        address: Some("123 Market St".to_string()),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: dev.id.clone(),
    };

    let result = sync_create_customer_inner(&db, input).expect("Create customer with sync");
    assert_eq!(result.name, "Acme Grocery");
    assert_eq!(result.outbox_status, "PENDING");
    assert!(!result.customer_id.is_empty());
    assert!(!result.event_id.is_empty());

    // Verify customer exists in operational SQLite table
    let cust_count: i64 = db
        .with_connection(|c| {
            c.query_row(
                "SELECT COUNT(*) FROM customers WHERE id = ?1",
                rusqlite::params![result.customer_id],
                |r| r.get(0),
            )
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
        })
        .unwrap();
    assert_eq!(cust_count, 1);

    // Verify corresponding outbox entry exists with exact event_id
    let outbox_count: i64 = db
        .with_connection(|c| {
            c.query_row(
                "SELECT COUNT(*) FROM sync_outbox WHERE event_id = ?1 AND status = 'PENDING'",
                rusqlite::params![result.event_id],
                |r| r.get(0),
            )
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
        })
        .unwrap();
    assert_eq!(outbox_count, 1);
}

#[test]
fn test_outbox_persistence_across_reconnect() {
    let (conn, cloud_service, _) = setup_test_db();
    let (acct, biz, _, dev, _) = seed_test_merchant(&cloud_service, &conn, "persist1");

    let event = SyncEvent {
        event_id: "evt_persist_001".to_string(),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: dev.id.clone(),
        origin_device_id: dev.id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: "cust_p1".to_string(),
        operation: SyncOperation::Create,
        payload: "{}".to_string(),
        schema_version: 1,
        sequence_number: None,
        created_at: format!("{:?}", SystemTime::now()),
    };

    OutboxRepository::record_outbox_event(&conn, &event).expect("Record outbox event");

    // Read back outbox
    let entries = OutboxRepository::get_pending_outbox_events(&conn, &acct.id, 10).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].event_id, "evt_persist_001");
    assert_eq!(entries[0].status, OutboxStatus::Pending);
}

#[test]
fn test_outbox_state_transitions_and_retry() {
    let (conn, cloud_service, _) = setup_test_db();
    let (acct, biz, _, dev, _) = seed_test_merchant(&cloud_service, &conn, "retry1");

    let event = SyncEvent {
        event_id: "evt_retry_001".to_string(),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: dev.id.clone(),
        origin_device_id: dev.id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: "cust_r1".to_string(),
        operation: SyncOperation::Create,
        payload: "{}".to_string(),
        schema_version: 1,
        sequence_number: None,
        created_at: format!("{:?}", SystemTime::now()),
    };

    OutboxRepository::record_outbox_event(&conn, &event).unwrap();

    // 1. Mark In Flight
    OutboxRepository::mark_in_flight(&conn, &["evt_retry_001".to_string()]).unwrap();
    let (pending, _) = OutboxRepository::get_outbox_counts(&conn, &acct.id).unwrap();
    assert_eq!(pending, 0, "In-flight events are not in PENDING count");

    // 2. Mark Failed (simulating network failure)
    OutboxRepository::mark_failed(&conn, &["evt_retry_001".to_string()], "Network timeout").unwrap();
    let (pending, failed) = OutboxRepository::get_outbox_counts(&conn, &acct.id).unwrap();
    assert_eq!(pending, 0);
    assert_eq!(failed, 1);

    // Verify retry_count incremented and last_error preserved
    let entries = OutboxRepository::get_pending_outbox_events(&conn, &acct.id, 10).unwrap();
    assert_eq!(entries.len(), 1, "Failed events are retried by get_pending_outbox_events");
    assert_eq!(entries[0].retry_count, 1);
    assert_eq!(entries[0].last_error.as_deref(), Some("Network timeout"));

    // 3. Mark Acknowledged
    OutboxRepository::mark_acknowledged(&conn, &["evt_retry_001".to_string()]).unwrap();
    let (pending, failed) = OutboxRepository::get_outbox_counts(&conn, &acct.id).unwrap();
    assert_eq!(pending, 0);
    assert_eq!(failed, 0);

    let entries = OutboxRepository::get_pending_outbox_events(&conn, &acct.id, 10).unwrap();
    assert_eq!(entries.len(), 0, "Acknowledged events are not returned in pending list");
}

#[test]
fn test_idempotency_duplicate_event_handling() {
    let (conn, cloud_service, sync_service) = setup_test_db();
    let (acct, biz, _, dev, token) = seed_test_merchant(&cloud_service, &conn, "idemp1");
    let ctx = cloud_service.validate_session(&conn, &token).unwrap();

    let customer_payload = CustomerSyncPayload {
        id: "cust_idemp_100".to_string(),
        name: "Idempotent Store".to_string(),
        phone: Some("555-999-0000".to_string()),
        address: None,
        current_credit_cents: 0,
        is_active: true,
        version: 1,
        created_at: format!("{:?}", SystemTime::now()),
        updated_at: format!("{:?}", SystemTime::now()),
    };

    let event = SyncEvent {
        event_id: "evt_idemp_stable_123".to_string(),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: dev.id.clone(),
        origin_device_id: dev.id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: customer_payload.id.clone(),
        operation: SyncOperation::Create,
        payload: serde_json::to_string(&customer_payload).unwrap(),
        schema_version: 1,
        sequence_number: None,
        created_at: format!("{:?}", SystemTime::now()),
    };

    // First push: must be ACCEPTED
    let push_req = SyncPushRequest {
        events: vec![event.clone()],
        device_id: dev.id.clone(),
        cursor: None,
        schema_version: Some(1),
    };

    let resp1 = sync_service.process_push(&conn, &ctx, push_req).expect("Push 1");
    assert_eq!(resp1.accepted_events, vec!["evt_idemp_stable_123"]);
    assert!(resp1.duplicate_events.is_empty());

    // Second push with the EXACT same event (simulating client retry / timeout recovery)
    let push_req_retry = SyncPushRequest {
        events: vec![event],
        device_id: dev.id.clone(),
        cursor: None,
        schema_version: Some(1),
    };

    let resp2 = sync_service.process_push(&conn, &ctx, push_req_retry).expect("Push 2 retry");
    assert!(resp2.accepted_events.is_empty());
    assert_eq!(resp2.duplicate_events, vec!["evt_idemp_stable_123"], "Must be recognized as duplicate");
    assert!(resp2.rejected_events.is_empty());

    // Verify only ONE event was stored in cloud_sync_events
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_sync_events WHERE event_id = 'evt_idemp_stable_123'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1, "Idempotency prevents duplicate insertion in cloud ledger");
}

#[test]
fn test_cross_account_isolation_rejected() {
    let (conn, cloud_service, sync_service) = setup_test_db();
    let (_acct_a, _biz_a, _, dev_a, token_a) = seed_test_merchant(&cloud_service, &conn, "acct_a");
    let (acct_b, biz_b, _, _, _) = seed_test_merchant(&cloud_service, &conn, "acct_b");

    let ctx_a = cloud_service.validate_session(&conn, &token_a).unwrap();

    // Device A attempts to push event belonging to Merchant B!
    let malicious_event = SyncEvent {
        event_id: "evt_malicious_cross_account".to_string(),
        merchant_account_id: acct_b.id.clone(), // Cross-account!
        business_id: biz_b.id.clone(),
        device_id: dev_a.id.clone(),
        origin_device_id: dev_a.id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: "cust_cross_1".to_string(),
        operation: SyncOperation::Create,
        payload: "{}".to_string(),
        schema_version: 1,
        sequence_number: None,
        created_at: format!("{:?}", SystemTime::now()),
    };

    let push_req = SyncPushRequest {
        events: vec![malicious_event],
        device_id: dev_a.id.clone(),
        cursor: None,
        schema_version: Some(1),
    };

    let resp = sync_service.process_push(&conn, &ctx_a, push_req).expect("Push");
    assert!(resp.accepted_events.is_empty());
    assert_eq!(resp.rejected_events.len(), 1);
    assert_eq!(resp.rejected_events[0].error_code, "CROSS_ACCOUNT_FORBIDDEN");

    // Verify event was NOT inserted
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_sync_events WHERE event_id = 'evt_malicious_cross_account'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0, "Cross-account event was rejected and never stored");
}

#[test]
fn test_revoked_device_sync_rejected() {
    let (conn, cloud_service, _sync_service) = setup_test_db();
    let (_acct, _biz, _, dev, token) = seed_test_merchant(&cloud_service, &conn, "revoked1");

    // Revoke the device
    conn.execute(
        "UPDATE cloud_devices SET status = 'REVOKED' WHERE id = ?1",
        rusqlite::params![dev.id],
    )
    .expect("Revoke device");

    let push_req = SyncPushRequest {
        events: vec![],
        device_id: dev.id.clone(),
        cursor: None,
        schema_version: Some(1),
    };

    // Validating session for revoked device must fail
    let validate_res = cloud_service.validate_session(&conn, &token);
    assert!(validate_res.is_err(), "Session for revoked device cannot be validated");

    // Calling sync router with revoked device session returns 403 DeviceRevoked
    let router_req = CloudApiRequest {
        path: "/api/v1/sync/push".to_string(),
        method: "POST".to_string(),
        token: Some(token.clone()),
        body: Some(serde_json::to_value(&push_req).unwrap()),
        client_ip: None,
    };

    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &router_req);
    assert_eq!(resp.status_code, 403);
    assert_eq!(resp.error_code, Some("DEVICE_REVOKED".to_string()));
}

#[test]
fn test_device_mismatch_rejected() {
    let (conn, cloud_service, sync_service) = setup_test_db();
    let (acct, biz, _, dev, token) = seed_test_merchant(&cloud_service, &conn, "mismatch1");
    let ctx = cloud_service.validate_session(&conn, &token).unwrap();

    let event = SyncEvent {
        event_id: "evt_mismatch_001".to_string(),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: "some_other_device".to_string(), // Mismatch!
        origin_device_id: dev.id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: "cust_m1".to_string(),
        operation: SyncOperation::Create,
        payload: "{}".to_string(),
        schema_version: 1,
        sequence_number: None,
        created_at: format!("{:?}", SystemTime::now()),
    };

    let push_req = SyncPushRequest {
        events: vec![event],
        device_id: dev.id.clone(),
        cursor: None,
        schema_version: Some(1),
    };

    let resp = sync_service.process_push(&conn, &ctx, push_req).expect("Push");
    assert_eq!(resp.rejected_events.len(), 1);
    assert_eq!(resp.rejected_events[0].error_code, "DEVICE_MISMATCH");
}

#[test]
fn test_monotonic_sequence_and_pull_cursor() {
    let (conn, cloud_service, sync_service) = setup_test_db();
    let (acct, biz, _, dev, token) = seed_test_merchant(&cloud_service, &conn, "seq1");
    let ctx = cloud_service.validate_session(&conn, &token).unwrap();

    // Push 3 events in order
    let mut events = Vec::new();
    for i in 1..=3 {
        let cust = CustomerSyncPayload {
            id: format!("cust_seq_{}", i),
            name: format!("Customer {}", i),
            phone: None,
            address: None,
            current_credit_cents: 0,
            is_active: true,
            version: 1,
            created_at: format!("{:?}", SystemTime::now()),
            updated_at: format!("{:?}", SystemTime::now()),
        };
        events.push(SyncEvent {
            event_id: format!("evt_seq_{}", i),
            merchant_account_id: acct.id.clone(),
            business_id: biz.id.clone(),
            device_id: dev.id.clone(),
            origin_device_id: dev.id.clone(),
            entity_type: "CUSTOMER".to_string(),
            entity_id: cust.id.clone(),
            operation: SyncOperation::Create,
            payload: serde_json::to_string(&cust).unwrap(),
            schema_version: 1,
            sequence_number: None,
            created_at: format!("{:?}", SystemTime::now()),
        });
    }

    let push_resp = sync_service
        .process_push(
            &conn,
            &ctx,
            SyncPushRequest {
                events,
                device_id: dev.id.clone(),
                cursor: None,
                schema_version: Some(1),
            },
        )
        .unwrap();

    assert_eq!(push_resp.accepted_events.len(), 3);
    assert_eq!(push_resp.next_cursor, 3, "Monotonic sequence should reach 3");

    // Pull from cursor 0: should return all 3 events
    let pull1 = sync_service.process_pull(&conn, &ctx, 0, Some(10)).unwrap();
    assert_eq!(pull1.events.len(), 3);
    assert_eq!(pull1.next_cursor, 3);
    assert_eq!(pull1.events[0].sequence_number, Some(1));
    assert_eq!(pull1.events[1].sequence_number, Some(2));
    assert_eq!(pull1.events[2].sequence_number, Some(3));

    // Pull from cursor 2: should return only event 3
    let pull2 = sync_service.process_pull(&conn, &ctx, 2, Some(10)).unwrap();
    assert_eq!(pull2.events.len(), 1);
    assert_eq!(pull2.events[0].event_id, "evt_seq_3");
    assert_eq!(pull2.next_cursor, 3);

    // Pull from cursor 3: should return empty
    let pull3 = sync_service.process_pull(&conn, &ctx, 3, Some(10)).unwrap();
    assert_eq!(pull3.events.len(), 0);
    assert_eq!(pull3.next_cursor, 3);
}

#[test]
fn test_conflict_detection_concurrent_customer_updates() {
    let (conn, cloud_service, sync_service) = setup_test_db();
    let (acct, biz, user, dev_a, token_a) = seed_test_merchant(&cloud_service, &conn, "cfl1");
    let (dev_b, token_b) = create_second_device(&cloud_service, &conn, &acct.id, &biz.id, &user.id, "cfl_b");

    let ctx_a = cloud_service.validate_session(&conn, &token_a).unwrap();
    let ctx_b = cloud_service.validate_session(&conn, &token_b).unwrap();

    // 1. Initial customer created by Device A (version 1)
    let initial_customer = CustomerSyncPayload {
        id: "cust_shared_99".to_string(),
        name: "Initial Name".to_string(),
        phone: Some("111-222-3333".to_string()),
        address: None,
        current_credit_cents: 0,
        is_active: true,
        version: 1,
        created_at: format!("{:?}", SystemTime::now()),
        updated_at: format!("{:?}", SystemTime::now()),
    };

    let init_event = SyncEvent {
        event_id: "evt_init_create".to_string(),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: dev_a.id.clone(),
        origin_device_id: dev_a.id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: initial_customer.id.clone(),
        operation: SyncOperation::Create,
        payload: serde_json::to_string(&initial_customer).unwrap(),
        schema_version: 1,
        sequence_number: None,
        created_at: format!("{:?}", SystemTime::now()),
    };

    sync_service
        .process_push(
            &conn,
            &ctx_a,
            SyncPushRequest {
                events: vec![init_event],
                device_id: dev_a.id.clone(),
                cursor: None,
                schema_version: Some(1),
            },
        )
        .unwrap();

    // 2. Device A updates customer to "Alice from Device A" (advances version to 2)
    let update_a = CustomerSyncPayload {
        id: "cust_shared_99".to_string(),
        name: "Alice from Device A".to_string(),
        phone: Some("111-222-3333".to_string()),
        address: None,
        current_credit_cents: 0,
        is_active: true,
        version: 1, // base version
        created_at: format!("{:?}", SystemTime::now()),
        updated_at: format!("{:?}", SystemTime::now()),
    };

    let event_a = SyncEvent {
        event_id: "evt_update_device_a".to_string(),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: dev_a.id.clone(),
        origin_device_id: dev_a.id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: update_a.id.clone(),
        operation: SyncOperation::Update,
        payload: serde_json::to_string(&update_a).unwrap(),
        schema_version: 1,
        sequence_number: None,
        created_at: format!("{:?}", SystemTime::now()),
    };

    let resp_a = sync_service
        .process_push(
            &conn,
            &ctx_a,
            SyncPushRequest {
                events: vec![event_a],
                device_id: dev_a.id.clone(),
                cursor: None,
                schema_version: Some(1),
            },
        )
        .unwrap();
    assert_eq!(resp_a.accepted_events, vec!["evt_update_device_a"]);
    assert!(resp_a.conflicts.is_empty());

    // 3. Device B (still operating on stale base version 1, unaware of Device A's update)
    // attempts to update customer to "Bob from Device B"
    let update_b = CustomerSyncPayload {
        id: "cust_shared_99".to_string(),
        name: "Bob from Device B".to_string(),
        phone: Some("111-222-3333".to_string()),
        address: None,
        current_credit_cents: 0,
        is_active: true,
        version: 1, // stale base version!
        created_at: format!("{:?}", SystemTime::now()),
        updated_at: format!("{:?}", SystemTime::now()),
    };

    let event_b = SyncEvent {
        event_id: "evt_update_device_b".to_string(),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: dev_b.id.clone(),
        origin_device_id: dev_b.id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: update_b.id.clone(),
        operation: SyncOperation::Update,
        payload: serde_json::to_string(&update_b).unwrap(),
        schema_version: 1,
        sequence_number: None,
        created_at: format!("{:?}", SystemTime::now()),
    };

    let resp_b = sync_service
        .process_push(
            &conn,
            &ctx_b,
            SyncPushRequest {
                events: vec![event_b],
                device_id: dev_b.id.clone(),
                cursor: None,
                schema_version: Some(1),
            },
        )
        .unwrap();

    // CONFLICT DETECTED!
    assert_eq!(resp_b.conflicts.len(), 1, "Conflict must be detected on stale concurrent update");
    let cfl = &resp_b.conflicts[0];
    assert_eq!(cfl.entity_type, "CUSTOMER");
    assert_eq!(cfl.entity_id, "cust_shared_99");
    assert_eq!(cfl.resolution_status, ConflictResolutionStatus::Unresolved);

    // Verify conflict is recorded in sync_conflicts table
    let conflict_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sync_conflicts WHERE entity_id = 'cust_shared_99' AND resolution_status = 'UNRESOLVED'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(conflict_count, 1);

    // Verify NO silent overwrite happened on cloud_customers: Alice's update remains!
    let cloud_name: String = conn
        .query_row(
            "SELECT name FROM cloud_customers WHERE id = 'cust_shared_99'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(cloud_name, "Alice from Device A", "Cloud data must not be silently overwritten");
}

#[test]
fn test_two_device_customer_sync_roundtrip() {
    let (conn, cloud_service, sync_service) = setup_test_db();
    let (acct, biz, user, dev_a, token_a) = seed_test_merchant(&cloud_service, &conn, "round1");
    let (dev_b, token_b) = create_second_device(&cloud_service, &conn, &acct.id, &biz.id, &user.id, "round_b");

    let ctx_a = cloud_service.validate_session(&conn, &token_a).unwrap();
    let ctx_b = cloud_service.validate_session(&conn, &token_b).unwrap();

    // 1. Device A creates customer locally in outbox
    let cust_payload = CustomerSyncPayload {
        id: "cust_dev_a_roundtrip".to_string(),
        name: "Device A Customer".to_string(),
        phone: Some("777-888-9999".to_string()),
        address: Some("456 Broad St".to_string()),
        current_credit_cents: 0,
        is_active: true,
        version: 1,
        created_at: format!("{:?}", SystemTime::now()),
        updated_at: format!("{:?}", SystemTime::now()),
    };

    let push_event = SyncEvent {
        event_id: "evt_dev_a_create".to_string(),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: dev_a.id.clone(),
        origin_device_id: dev_a.id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: cust_payload.id.clone(),
        operation: SyncOperation::Create,
        payload: serde_json::to_string(&cust_payload).unwrap(),
        schema_version: 1,
        sequence_number: None,
        created_at: format!("{:?}", SystemTime::now()),
    };

    // Device A pushes to cloud
    let push_resp = sync_service
        .process_push(
            &conn,
            &ctx_a,
            SyncPushRequest {
                events: vec![push_event],
                device_id: dev_a.id.clone(),
                cursor: None,
                schema_version: Some(1),
            },
        )
        .unwrap();
    assert_eq!(push_resp.accepted_events, vec!["evt_dev_a_create"]);

    // 2. Device B pulls from cloud starting from cursor 0
    let pull_resp = sync_service
        .process_pull(&conn, &ctx_b, 0, Some(50))
        .unwrap();
    assert_eq!(pull_resp.events.len(), 1);
    assert_eq!(pull_resp.events[0].entity_id, "cust_dev_a_roundtrip");

    // 3. Device B materializes pulled events locally
    // Open a second separate in-memory database representing Device B's local storage
    let mut dev_b_conn = Connection::open_in_memory().unwrap();
    dev_b_conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_sync_migrations(&mut dev_b_conn).unwrap();

    let applied_count = sync_service
        .apply_pulled_events_locally(&dev_b_conn, &pull_resp.events, &dev_b.id)
        .unwrap();
    assert_eq!(applied_count, 1);

    // Verify Customer now exists in Device B's local SQLite database!
    let local_name: String = dev_b_conn
        .query_row(
            "SELECT name FROM customers WHERE id = 'cust_dev_a_roundtrip'",
            [],
            |r| r.get(0),
        )
        .expect("Customer must exist on Device B");
    assert_eq!(local_name, "Device A Customer");

    // 4. Verify Device B does NOT duplicate applying if it pulls its own events
    let self_applied = sync_service
        .apply_pulled_events_locally(&dev_b_conn, &pull_resp.events, &dev_a.id)
        .unwrap();
    assert_eq!(self_applied, 0, "Events originating from self are skipped");
}

#[test]
fn test_cloud_api_sync_endpoints_dispatch() {
    let (conn, cloud_service, _) = setup_test_db();
    let (acct, biz, _, dev, token) = seed_test_merchant(&cloud_service, &conn, "api_sync1");

    let cust_payload = CustomerSyncPayload {
        id: "cust_via_api_1".to_string(),
        name: "API Sync Customer".to_string(),
        phone: Some("123-456-7890".to_string()),
        address: None,
        current_credit_cents: 0,
        is_active: true,
        version: 1,
        created_at: format!("{:?}", SystemTime::now()),
        updated_at: format!("{:?}", SystemTime::now()),
    };

    let push_event = SyncEvent {
        event_id: "evt_api_sync_1".to_string(),
        merchant_account_id: acct.id.clone(),
        business_id: biz.id.clone(),
        device_id: dev.id.clone(),
        origin_device_id: dev.id.clone(),
        entity_type: "CUSTOMER".to_string(),
        entity_id: cust_payload.id.clone(),
        operation: SyncOperation::Create,
        payload: serde_json::to_string(&cust_payload).unwrap(),
        schema_version: 1,
        sequence_number: None,
        created_at: format!("{:?}", SystemTime::now()),
    };

    // 1. POST /api/v1/sync/push
    let push_req = CloudApiRequest {
        path: "/api/v1/sync/push".to_string(),
        method: "POST".to_string(),
        token: Some(token.clone()),
        body: Some(serde_json::to_value(&SyncPushRequest {
            events: vec![push_event],
            device_id: dev.id.clone(),
            cursor: None,
            schema_version: Some(1),
        }).unwrap()),
        client_ip: None,
    };
    let push_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &push_req);
    assert_eq!(push_resp.status_code, 200);

    // 2. GET /api/v1/sync/pull?cursor=0
    let pull_req = CloudApiRequest {
        path: "/api/v1/sync/pull?cursor=0".to_string(),
        method: "GET".to_string(),
        token: Some(token.clone()),
        body: None,
        client_ip: None,
    };
    let pull_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &pull_req);
    assert_eq!(pull_resp.status_code, 200);

    // 3. POST /api/v1/sync/ack
    let ack_req = CloudApiRequest {
        path: "/api/v1/sync/ack".to_string(),
        method: "POST".to_string(),
        token: Some(token.clone()),
        body: Some(serde_json::to_value(&SyncAckRequest {
            device_id: dev.id.clone(),
            cursor: 1,
            event_ids: None,
        }).unwrap()),
        client_ip: None,
    };
    let ack_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &ack_req);
    assert_eq!(ack_resp.status_code, 200);

    // 4. GET /api/v1/sync/status
    let status_req = CloudApiRequest {
        path: "/api/v1/sync/status".to_string(),
        method: "GET".to_string(),
        token: Some(token.clone()),
        body: None,
        client_ip: None,
    };
    let status_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &status_req);
    assert_eq!(status_resp.status_code, 200);
}

#[test]
fn test_control_center_read_only_sync_observability() {
    let (conn, cloud_service, sync_service) = setup_test_db();
    let (acct, biz, _, dev, token) = seed_test_merchant(&cloud_service, &conn, "obs1");
    let ctx = cloud_service.validate_session(&conn, &token).unwrap();

    // Push 2 events
    let mut events = Vec::new();
    for i in 1..=2 {
        let cust = CustomerSyncPayload {
            id: format!("cust_obs_{}", i),
            name: format!("Obs Customer {}", i),
            phone: None,
            address: None,
            current_credit_cents: 0,
            is_active: true,
            version: 1,
            created_at: format!("{:?}", SystemTime::now()),
            updated_at: format!("{:?}", SystemTime::now()),
        };
        events.push(SyncEvent {
            event_id: format!("evt_obs_{}", i),
            merchant_account_id: acct.id.clone(),
            business_id: biz.id.clone(),
            device_id: dev.id.clone(),
            origin_device_id: dev.id.clone(),
            entity_type: "CUSTOMER".to_string(),
            entity_id: cust.id.clone(),
            operation: SyncOperation::Create,
            payload: serde_json::to_string(&cust).unwrap(),
            schema_version: 1,
            sequence_number: None,
            created_at: format!("{:?}", SystemTime::now()),
        });
    }

    sync_service
        .process_push(
            &conn,
            &ctx,
            SyncPushRequest {
                events,
                device_id: dev.id.clone(),
                cursor: None,
                schema_version: Some(1),
            },
        )
        .unwrap();

    // Query admin sync observability endpoint: GET /api/v1/admin/merchants/{id}/sync
    // Seed platform admin session token
    let admin_token = "tok_admin_observability_test";
    let token_hash = desktop_lib::cloud::crypto::hash_cloud_token(admin_token);
    let now = format!("{:?}", SystemTime::now());
    let future = format!("{:?}", SystemTime::now() + std::time::Duration::from_secs(3600));

    conn.execute(
        "INSERT INTO platform_admins (id, username, password_hash, full_name, role, status, created_at, updated_at)
         VALUES ('padm_obs', 'superadmin', 'hash', 'Super Admin', 'PLATFORM_ADMIN', 'ACTIVE', ?1, ?1)",
        rusqlite::params![now],
    ).unwrap();

    conn.execute(
        "INSERT INTO platform_admin_sessions (id, admin_id, session_token_hash, role, status, expires_at, created_at, updated_at)
         VALUES ('psess_obs', 'padm_obs', ?1, 'PLATFORM_ADMIN', 'ACTIVE', ?2, ?3, ?3)",
        rusqlite::params![token_hash, future, now],
    ).unwrap();

    let admin_req = CloudApiRequest {
        path: format!("/api/v1/admin/merchants/{}/sync", acct.id),
        method: "GET".to_string(),
        token: Some(admin_token.to_string()),
        body: None,
        client_ip: None,
    };

    let admin_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &admin_req);
    assert_eq!(admin_resp.status_code, 200);

    let data = admin_resp.data.expect("Sync health data");
    assert_eq!(data["merchantAccountId"], acct.id);
    assert_eq!(data["totalEvents"], 2);
    assert_eq!(data["lastCloudSequence"], 2);
    assert_eq!(data["unresolvedConflicts"], 0);
}
