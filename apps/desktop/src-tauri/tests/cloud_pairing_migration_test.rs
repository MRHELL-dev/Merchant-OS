use std::sync::{Arc, Mutex};
use std::thread;
use rusqlite::Connection;

use desktop_lib::cloud::models::*;
use desktop_lib::cloud::repository::CloudRepository;
use desktop_lib::db::migration::{
    apply_migration_if_needed, column_exists, run_control_center_migrations,
    run_sync_migrations, table_exists, BASELINE_TABLES, CLOUD_DEVICE_PAIRING_TABLES, CLOUD_TABLES,
    MIGRATION_SQL_V10, MIGRATION_SQL_V11, MIGRATION_SQL_V12, MIGRATION_VERSION_V10,
    MIGRATION_VERSION_V11, MIGRATION_VERSION_V12,
};

fn setup_fresh_test_db() -> (Connection, CloudRepository) {
    let mut conn = Connection::open_in_memory().expect("Open in-memory SQLite DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_sync_migrations(&mut conn).expect("Run full cloud migrations including V12");
    let repo = CloudRepository::new();
    (conn, repo)
}

fn seed_test_merchant(
    repo: &CloudRepository,
    conn: &Connection,
    prefix: &str,
) -> (CloudMerchantAccount, CloudBusiness, CloudBusinessUser, CloudDevice) {
    let merchant = CloudMerchantAccount {
        id: format!("cma_{}", prefix),
        name: Some(format!("Test Merchant {}", prefix)),
        status: CloudMerchantAccountStatus::Active,
        created_at: "2026-10-12T00:00:00Z".to_string(),
        updated_at: "2026-10-12T00:00:00Z".to_string(),
    };
    repo.create_merchant_account(conn, &merchant).unwrap();

    let business = CloudBusiness {
        id: format!("cbiz_{}", prefix),
        merchant_account_id: merchant.id.clone(),
        name: format!("Business {}", prefix),
        status: CloudBusinessStatus::Active,
        created_at: "2026-10-12T00:00:00Z".to_string(),
        updated_at: "2026-10-12T00:00:00Z".to_string(),
    };
    repo.create_business(conn, &business).unwrap();

    let user = CloudBusinessUser {
        id: format!("cbu_{}", prefix),
        merchant_account_id: merchant.id.clone(),
        business_id: business.id.clone(),
        user_id: format!("usr_{}", prefix),
        role: CloudUserRole::Owner,
        status: CloudBusinessUserStatus::Active,
        created_at: "2026-10-12T00:00:00Z".to_string(),
        updated_at: "2026-10-12T00:00:00Z".to_string(),
        password_hash: None,
        failed_auth_attempts: 0,
        locked_until: None,
    };
    repo.create_business_user(conn, &user).unwrap();

    let device = CloudDevice {
        id: format!("cdev_{}", prefix),
        merchant_account_id: merchant.id.clone(),
        device_type: CloudDeviceType::Desktop,
        device_name: format!("Terminal {}", prefix),
        status: CloudDeviceStatus::Active,
        last_authenticated_at: None,
        last_seen_at: None,
        created_at: "2026-10-12T00:00:00Z".to_string(),
        updated_at: "2026-10-12T00:00:00Z".to_string(),
        public_key: None,
        device_role: None,
    };
    repo.create_device(conn, &device).unwrap();

    (merchant, business, user, device)
}

// ================================================================================================
// 1. MIGRATION & SCHEMA INTEGRITY TESTS
// ================================================================================================

#[test]
fn test_fresh_db_migration_0012_creates_all_tables_and_columns() {
    let (conn, _) = setup_fresh_test_db();

    // Verify baseline cloud tables exist
    for table in CLOUD_TABLES {
        assert!(table_exists(&conn, table).unwrap(), "Table {} must exist", table);
    }

    // Verify new pairing and challenge tables exist
    for table in CLOUD_DEVICE_PAIRING_TABLES {
        assert!(table_exists(&conn, table).unwrap(), "Challenge table {} must exist", table);
    }

    // Verify public_key column on cloud_devices
    assert!(
        column_exists(&conn, "cloud_devices", "public_key").unwrap(),
        "cloud_devices must have public_key column"
    );
}

#[test]
fn test_upgrade_from_0011_preserves_records_with_null_public_key() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    // 1. Apply up through V11 (pre-0012)
    run_control_center_migrations(&mut conn).unwrap();
    apply_migration_if_needed(&mut conn, MIGRATION_VERSION_V10, MIGRATION_SQL_V10).unwrap();
    apply_migration_if_needed(&mut conn, MIGRATION_VERSION_V11, MIGRATION_SQL_V11).unwrap();

    // 2. Insert legacy merchant and device before V12 is applied
    conn.execute(
        "INSERT INTO cloud_merchant_accounts (id, name, status, created_at, updated_at) VALUES ('cma_leg', 'Legacy', 'ACTIVE', '2026-01-01', '2026-01-01')",
        [],
    ).unwrap();
    conn.execute(
        "INSERT INTO cloud_devices (id, merchant_account_id, device_type, device_name, status, created_at, updated_at) VALUES ('cdev_leg', 'cma_leg', 'DESKTOP', 'Old POS', 'ACTIVE', '2026-01-01', '2026-01-01')",
        [],
    ).unwrap();

    // Verify public_key does NOT exist yet
    assert!(!column_exists(&conn, "cloud_devices", "public_key").unwrap());

    // 3. Apply V12 migration
    apply_migration_if_needed(&mut conn, MIGRATION_VERSION_V12, MIGRATION_SQL_V12).unwrap();

    // 4. Verify public_key exists and legacy device has NULL public_key
    assert!(column_exists(&conn, "cloud_devices", "public_key").unwrap());

    let repo = CloudRepository::new();
    let dev = repo.get_device_by_id(&conn, "cdev_leg").unwrap().expect("Device must exist");
    assert_eq!(dev.id, "cdev_leg");
    assert_eq!(dev.device_name, "Old POS");
    assert_eq!(dev.public_key, None, "Legacy device must have None public_key");
}

#[test]
fn test_migration_0012_is_idempotent() {
    let (mut conn, _) = setup_fresh_test_db();
    // Running full migrations second time must succeed without duplicate column error
    let res = run_sync_migrations(&mut conn);
    assert!(res.is_ok(), "Running migrations idempotently must succeed");
}

#[test]
fn test_migration_0012_preserves_local_pos_tables_untouched() {
    // 1. Setup DB_pre migrated through V11
    let mut conn_pre = Connection::open_in_memory().unwrap();
    conn_pre.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_control_center_migrations(&mut conn_pre).unwrap();
    apply_migration_if_needed(&mut conn_pre, MIGRATION_VERSION_V10, MIGRATION_SQL_V10).unwrap();
    apply_migration_if_needed(&mut conn_pre, MIGRATION_VERSION_V11, MIGRATION_SQL_V11).unwrap();

    // 2. Setup DB_post migrated through V12
    let (conn_post, _) = setup_fresh_test_db();

    // 3. Compare PRAGMA table_info across all BASELINE_TABLES
    for &table in BASELINE_TABLES {
        let get_cols = |conn: &Connection| -> Vec<(String, String, i64, Option<String>, i64)> {
            let pragma_sql = format!("PRAGMA table_info(\"{}\")", table.replace('"', "\"\""));
            let mut stmt = conn.prepare(&pragma_sql).unwrap();
            stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(1)?,         // name
                    row.get::<_, String>(2)?,         // type
                    row.get::<_, i64>(3)?,            // notnull
                    row.get::<_, Option<String>>(4)?, // dflt_value
                    row.get::<_, i64>(5)?,            // pk
                ))
            })
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
        };

        let cols_pre = get_cols(&conn_pre);
        let cols_post = get_cols(&conn_post);

        assert_eq!(
            cols_pre, cols_post,
            "Table '{}' schema was altered by migration 0012! Must remain 100% untouched",
            table
        );
    }
}

// ================================================================================================
// 2. CHALLENGE PERSISTENCE & LIFECYCLE TESTS
// ================================================================================================

#[test]
fn test_bootstrap_challenge_crud_and_atomic_consumption() {
    let (conn, repo) = setup_fresh_test_db();
    let (merchant, business, user, _) = seed_test_merchant(&repo, &conn, "boot");

    let challenge = CloudBootstrapChallenge {
        id: "boot_1".to_string(),
        merchant_account_id: merchant.id.clone(),
        business_id: business.id.clone(),
        owner_user_id: user.user_id.clone(),
        token_hash: "hash_boot_abc".to_string(),
        salt: "salt_boot_123".to_string(),
        status: CloudBootstrapChallengeStatus::Pending,
        expires_at: "2099-01-01T00:00:00Z".to_string(),
        consumed_at: None,
        consumed_device_id: None,
        created_at: "2026-10-12T00:00:00Z".to_string(),
        updated_at: "2026-10-12T00:00:00Z".to_string(),
    };

    repo.create_bootstrap_challenge(&conn, &challenge).unwrap();

    // Lookup pending by merchant
    let fetched = repo.get_pending_bootstrap_challenge_by_merchant(&conn, &merchant.id).unwrap().unwrap();
    assert_eq!(fetched.id, "boot_1");
    assert_eq!(fetched.status, CloudBootstrapChallengeStatus::Pending);

    // Atomic consumption
    let consumed = repo.consume_bootstrap_challenge_atomically(&conn, "boot_1", "cdev_claimed", "2026-10-12T10:00:00Z").unwrap();
    assert!(consumed, "First consumption must succeed");

    // Replay consumption must fail
    let replayed = repo.consume_bootstrap_challenge_atomically(&conn, "boot_1", "cdev_claimed_again", "2026-10-12T10:05:00Z").unwrap();
    assert!(!replayed, "Second consumption must be rejected");

    let updated = repo.get_bootstrap_challenge_by_id(&conn, "boot_1").unwrap().unwrap();
    assert_eq!(updated.status, CloudBootstrapChallengeStatus::Consumed);
    assert_eq!(updated.consumed_device_id.as_deref(), Some("cdev_claimed"));
}

#[test]
fn test_pairing_challenge_crud_and_attempt_limits() {
    let (conn, repo) = setup_fresh_test_db();
    let (merchant, _, _, _) = seed_test_merchant(&repo, &conn, "pair");

    let challenge = CloudPairingChallenge {
        id: "pair_1".to_string(),
        merchant_account_id: merchant.id.clone(),
        pairing_pin_hash: "pin_hash_1".to_string(),
        pairing_token_hash: "tok_hash_1".to_string(),
        salt: "salt_pair_1".to_string(),
        target_device_name: "Cashier 2".to_string(),
        target_device_type: CloudDeviceType::Desktop,
        status: CloudPairingChallengeStatus::Pending,
        attempts: 0,
        max_attempts: 5,
        expires_at: "2099-01-01T00:00:00Z".to_string(),
        approved_by_user_id: None,
        approved_at: None,
        consumed_device_id: None,
        consumed_at: None,
        created_at: "2026-10-12T00:00:00Z".to_string(),
        updated_at: "2026-10-12T00:00:00Z".to_string(),
    };

    repo.create_pairing_challenge(&conn, &challenge).unwrap();

    // Increment attempts until lockout
    repo.update_pairing_challenge_attempts(&conn, "pair_1", 3, None, "2026-10-12T01:00:00Z").unwrap();
    let c = repo.get_pairing_challenge_by_id(&conn, "pair_1").unwrap().unwrap();
    assert_eq!(c.attempts, 3);
    assert_eq!(c.status, CloudPairingChallengeStatus::Pending);

    // Lockout at max attempts
    repo.update_pairing_challenge_attempts(&conn, "pair_1", 5, Some(CloudPairingChallengeStatus::Expired), "2026-10-12T01:05:00Z").unwrap();
    let locked = repo.get_pairing_challenge_by_id(&conn, "pair_1").unwrap().unwrap();
    assert_eq!(locked.attempts, 5);
    assert_eq!(locked.status, CloudPairingChallengeStatus::Expired);

    // Consumption of expired challenge must fail
    let consumed = repo.consume_pairing_challenge_atomically(&conn, "pair_1", "cdev_new", "2026-10-12T01:10:00Z").unwrap();
    assert!(!consumed, "Expired challenge cannot be consumed");
}

#[test]
fn test_auth_challenge_persistence_across_reopen() {
    let temp_dir = std::env::temp_dir().join(format!("merchant_test_reopen_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let db_path = temp_dir.join("test_reopen.db");
    std::fs::create_dir_all(&temp_dir).unwrap();

    let repo = CloudRepository::new();
    let merchant_id = "cma_reopen";
    let device_id = "cdev_reopen";
    let chal_str = "chal_persisted_nonce_999";

    // 1. Open connection, migrate, and insert auth challenge
    {
        let mut conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        run_sync_migrations(&mut conn).unwrap();

        let (merchant, _, _, device) = seed_test_merchant(&repo, &conn, "reopen");
        assert_eq!(merchant.id, merchant_id);
        assert_eq!(device.id, device_id);

        let chal = CloudAuthChallenge {
            id: "ach_1".to_string(),
            challenge: chal_str.to_string(),
            merchant_account_id: merchant_id.to_string(),
            device_id: device_id.to_string(),
            user_id: "usr_reopen".to_string(),
            status: CloudAuthChallengeStatus::Pending,
            expires_at: "2099-01-01T00:00:00Z".to_string(),
            consumed_at: None,
            created_at: "2026-10-12T00:00:00Z".to_string(),
        };
        repo.create_auth_challenge(&conn, &chal).unwrap();
    } // Connection explicitly dropped here (simulating server restart)

    // 2. Reopen connection, verify challenge persisted
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();

        let fetched = repo.get_auth_challenge(&conn, chal_str).unwrap().expect("Challenge must survive reopen");
        assert_eq!(fetched.status, CloudAuthChallengeStatus::Pending);

        // Consume challenge
        let consumed = repo.consume_auth_challenge_atomically(&conn, chal_str, merchant_id, device_id, "2026-10-12T02:00:00Z").unwrap();
        assert!(consumed, "First consumption after restart must succeed");
    } // Connection dropped again

    // 3. Reopen again, verify replay is rejected
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();

        let fetched = repo.get_auth_challenge(&conn, chal_str).unwrap().unwrap();
        assert_eq!(fetched.status, CloudAuthChallengeStatus::Consumed);

        let replayed = repo.consume_auth_challenge_atomically(&conn, chal_str, merchant_id, device_id, "2026-10-12T02:05:00Z").unwrap();
        assert!(!replayed, "Replayed challenge must be rejected across restarts");
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_concurrent_auth_challenge_consumption_race() {
    let (conn, repo) = setup_fresh_test_db();
    let (merchant, _, _, device) = seed_test_merchant(&repo, &conn, "race");
    let chal_str = "chal_race_nonce_123";

    let chal = CloudAuthChallenge {
        id: "ach_race".to_string(),
        challenge: chal_str.to_string(),
        merchant_account_id: merchant.id.clone(),
        device_id: device.id.clone(),
        user_id: "usr_race".to_string(),
        status: CloudAuthChallengeStatus::Pending,
        expires_at: "2099-01-01T00:00:00Z".to_string(),
        consumed_at: None,
        created_at: "2026-10-12T00:00:00Z".to_string(),
    };
    repo.create_auth_challenge(&conn, &chal).unwrap();

    let shared_conn = Arc::new(Mutex::new(conn));
    let shared_repo = Arc::new(repo);
    let mut handles = Vec::new();

    // Spawn 10 concurrent threads racing to consume the same single-use challenge
    for _ in 0..10 {
        let conn_clone = Arc::clone(&shared_conn);
        let repo_clone = Arc::clone(&shared_repo);
        let mid = merchant.id.clone();
        let did = device.id.clone();
        let chal_val = chal_str.to_string();

        handles.push(thread::spawn(move || {
            let conn = conn_clone.lock().unwrap();
            repo_clone.consume_auth_challenge_atomically(&conn, &chal_val, &mid, &did, "2026-10-12T03:00:00Z")
        }));
    }

    let mut successes = 0;
    for handle in handles {
        let res = handle.join().unwrap().unwrap();
        if res {
            successes += 1;
        }
    }

    assert_eq!(successes, 1, "Exactly one thread must succeed in consuming the challenge");
}

// ================================================================================================
// 3. TRANSACTIONAL DEVICE REVOCATION TESTS
// ================================================================================================

#[test]
fn test_revoke_device_transactional_coordination() {
    let (mut conn, repo) = setup_fresh_test_db();
    let (merchant, business, user, device) = seed_test_merchant(&repo, &conn, "rev_coord");

    // Insert active session for device
    let session = CloudSession {
        id: "csess_active".to_string(),
        session_token_hash: "hash_sess_active".to_string(),
        merchant_account_id: merchant.id.clone(),
        business_id: business.id.clone(),
        business_user_id: user.id.clone(),
        device_id: device.id.clone(),
        role: CloudUserRole::Owner,
        status: CloudSessionStatus::Active,
        expires_at: "2099-01-01T00:00:00Z".to_string(),
        revoked_at: None,
        created_at: "2026-10-12T00:00:00Z".to_string(),
        updated_at: "2026-10-12T00:00:00Z".to_string(),
    };
    repo.create_session(&conn, &session).unwrap();

    // Insert pending challenge for device
    let chal = CloudAuthChallenge {
        id: "ach_for_rev".to_string(),
        challenge: "chal_rev_test".to_string(),
        merchant_account_id: merchant.id.clone(),
        device_id: device.id.clone(),
        user_id: user.user_id.clone(),
        status: CloudAuthChallengeStatus::Pending,
        expires_at: "2099-01-01T00:00:00Z".to_string(),
        consumed_at: None,
        created_at: "2026-10-12T00:00:00Z".to_string(),
    };
    repo.create_auth_challenge(&conn, &chal).unwrap();

    // Revoke device transactionally
    repo.revoke_device_transactional(
        &mut conn,
        &merchant.id,
        &device.id,
        &user.user_id,
        Some("Device decommissioned"),
        "2026-10-12T04:00:00Z",
    ).unwrap();

    // Assert device is REVOKED
    let updated_dev = repo.get_device_by_id(&conn, &device.id).unwrap().unwrap();
    assert_eq!(updated_dev.status, CloudDeviceStatus::Revoked);

    // Assert session is REVOKED
    let updated_sess = repo.get_session_by_token_hash(&conn, "hash_sess_active").unwrap().unwrap();
    assert_eq!(updated_sess.status, CloudSessionStatus::Revoked);

    // Assert pending challenge is EXPIRED
    let updated_chal = repo.get_auth_challenge(&conn, "chal_rev_test").unwrap().unwrap();
    assert_eq!(updated_chal.status, CloudAuthChallengeStatus::Expired);

    // Assert audit log was recorded
    let logs = repo.get_audit_logs_by_merchant(&conn, &merchant.id, 10).unwrap();
    let rev_log = logs.iter().find(|l| l.action == "DEVICE_REVOKED").expect("Audit log must exist");
    assert_eq!(rev_log.device_id.as_deref(), Some(device.id.as_str()));
    assert_eq!(rev_log.actor_user_id.as_deref(), Some(user.user_id.as_str()));
}

#[test]
fn test_revoke_device_transactional_rollback_on_failure() {
    let (mut conn, repo) = setup_fresh_test_db();
    let (merchant, business, user, device) = seed_test_merchant(&repo, &conn, "rev_fail");

    let session = CloudSession {
        id: "csess_intact".to_string(),
        session_token_hash: "hash_sess_intact".to_string(),
        merchant_account_id: merchant.id.clone(),
        business_id: business.id.clone(),
        business_user_id: user.id.clone(),
        device_id: device.id.clone(),
        role: CloudUserRole::Owner,
        status: CloudSessionStatus::Active,
        expires_at: "2099-01-01T00:00:00Z".to_string(),
        revoked_at: None,
        created_at: "2026-10-12T00:00:00Z".to_string(),
        updated_at: "2026-10-12T00:00:00Z".to_string(),
    };
    repo.create_session(&conn, &session).unwrap();

    // Attempt revocation with wrong merchant ID (isolation breach attempt)
    let res = repo.revoke_device_transactional(
        &mut conn,
        "cma_wrong_merchant",
        &device.id,
        &user.user_id,
        Some("Should fail"),
        "2026-10-12T05:00:00Z",
    );
    assert!(res.is_err(), "Revocation with wrong merchant must error");

    // Assert device remains ACTIVE
    let intact_dev = repo.get_device_by_id(&conn, &device.id).unwrap().unwrap();
    assert_eq!(intact_dev.status, CloudDeviceStatus::Active);

    // Assert session remains ACTIVE
    let intact_sess = repo.get_session_by_token_hash(&conn, "hash_sess_intact").unwrap().unwrap();
    assert_eq!(intact_sess.status, CloudSessionStatus::Active);
}
