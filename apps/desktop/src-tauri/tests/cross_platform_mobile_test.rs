use rusqlite::Connection;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use desktop_lib::auth::service::AuthService;
use desktop_lib::auth_session::models::AuthConfig;
use desktop_lib::auth_session::service::AuthSessionService;
use desktop_lib::db::DatabaseManager;
use desktop_lib::device_auth::models::DeviceEntitlementState;
use desktop_lib::device_auth::service::DeviceAuthService;
use desktop_lib::identity::models::{BusinessUserRole, DeviceType};
use desktop_lib::identity::service::IdentityService;
use desktop_lib::keystore::error::KeystoreError;
use desktop_lib::keystore::provider::FileProtectedProvider;
use desktop_lib::keystore::service::DeviceKeystore;
use desktop_lib::subscription::service::SubscriptionService;

fn temp_android_sandbox(prefix: &str) -> PathBuf {
    let mut dir = std::env::temp_dir();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    dir.push(format!("merchant_os_android_sim_{}_{}", prefix, nonce));
    let _ = fs::create_dir_all(&dir);
    dir
}

fn test_auth_service() -> AuthSessionService {
    AuthSessionService::with_config(AuthConfig {
        otp_expiry_seconds: 300,
        otp_max_attempts: 3,
        otp_cooldown_seconds: 0,
        session_expiry_seconds: 86_400,
        is_test_mode: true,
    })
}

// ================================================================================================
// 1. INDEPENDENT LOCAL SQLITE DATABASE ON SIMULATED MOBILE PATH
// ================================================================================================

#[test]
fn test_01_mobile_independent_sqlite_database_lifecycle() {
    let sandbox = temp_android_sandbox("sqlite_db");
    let mobile_db_path = sandbox.join("merchant_os.db");

    // Initialize the database on simulated mobile internal storage
    let db_manager = DatabaseManager::open(&mobile_db_path).expect("Open mobile SQLite database");

    // Verify all migrations applied cleanly and tables exist
    db_manager
        .with_connection(|conn| {
            desktop_lib::db::migration::run_sync_migrations(conn).unwrap();
            let tables = [
                "users",
                "products",
                "sales",
                "purchases",
                "inventory",
                "customer_orders",
                "notifications",
                "merchant_accounts",
                "devices",
                "device_access_entitlements",
                "auth_sessions",
                "sync_outbox",
                "sync_local_cursors",
                "system_metadata",
            ];
            for tbl in tables {
                let exists: bool = conn
                    .query_row(
                        "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = ?1",
                        [tbl],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert!(exists, "Table '{}' must exist on mobile SQLite database", tbl);
            }
            Ok(())
        })
        .unwrap();

    let _ = fs::remove_dir_all(&sandbox);
}

// ================================================================================================
// 2. ANDROID FILE-PROTECTED KEYSTORE & CRYPTOGRAPHIC LIFECYCLE
// ================================================================================================

#[test]
fn test_02_android_file_protected_keystore_and_ed25519_lifecycle() {
    let sandbox = temp_android_sandbox("keystore");
    let keystore_dir = sandbox.join("keystore");
    let file_provider = Arc::new(FileProtectedProvider::new(keystore_dir.clone()));
    let keystore = DeviceKeystore::new(keystore_dir.clone(), file_provider);

    assert_eq!(
        keystore.provider_name(),
        "File-Protected Secure Storage (POSIX 0600 / Checksummed)"
    );
    assert!(!keystore.has_enrolled_identity());

    // Enroll an Android smartphone terminal
    let meta = keystore
        .generate_and_enroll_device("dev_android_phone_001", "cma_merchant_mobile_01")
        .expect("Enroll Android device identity");

    assert_eq!(meta.device_id, "dev_android_phone_001");
    assert_eq!(meta.public_key_hex.len(), 64);
    assert!(keystore.has_enrolled_identity());

    // Sign a mobile business payload with the device key
    use ed25519_dalek::{Signer, Verifier};
    let signing_key = keystore.load_signing_key().expect("Load signing key");
    let payload = b"MerchantOS::Transaction::SaleReceipt::tx_mobile_999";
    let sig = signing_key.sign(payload);

    let is_valid = signing_key.verifying_key().verify(payload, &sig).is_ok();
    assert!(is_valid, "Mobile signature must verify with device public key");

    // Tamper detection: mutating credential file directly must fail closed
    let cred_file = keystore_dir.join("device_signing_key.sec");
    let mut bytes = fs::read(&cred_file).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 0xAA;
    fs::write(&cred_file, &bytes).unwrap();

    let tampered_res = keystore.load_signing_key();
    assert!(tampered_res.is_err(), "Tampered mobile keystore must fail closed");
    match tampered_res.unwrap_err() {
        KeystoreError::CorruptedCredential(msg) => {
            assert!(msg.contains("checksum mismatch"));
        }
        other => panic!("Expected CorruptedCredential, got {:?}", other),
    }

    let _ = fs::remove_dir_all(&sandbox);
}

// ================================================================================================
// 3. MULTI-DEVICE ACCOUNT & PLATFORM-AWARE DEVICE REGISTRATION
// ================================================================================================

#[test]
fn test_03_multi_device_account_and_platform_aware_device_registration() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    let identity = IdentityService::new();
    let auth = test_auth_service();
    let device_auth = DeviceAuthService::new();

    device_auth.ensure_schema(&mut conn).unwrap();

    // 1. Create Merchant Account
    let acct = identity
        .create_merchant_account(&conn, None, "+919811122233", None)
        .unwrap();
    let _biz = identity
        .create_business(
            &conn,
            None,
            &acct.id,
            "Metro Supermarket",
            "+919811122233",
            "Shop 12",
            None,
        )
        .unwrap();

    // 2. Register Windows Desktop Counter
    let dev_desktop = identity
        .register_device(&conn, None, &acct.id, DeviceType::Desktop, "Billing Counter PC", None)
        .unwrap();
    assert_eq!(dev_desktop.device_type, DeviceType::Desktop);

    // 3. Register Android Smartphone (Floor Manager)
    let dev_mobile = identity
        .register_device(&conn, None, &acct.id, DeviceType::Mobile, "Manager Galaxy S24", None)
        .unwrap();
    assert_eq!(dev_mobile.device_type, DeviceType::Mobile);

    // 4. Register Android Tablet (Inventory Scanner)
    let dev_tablet = identity
        .register_device(&conn, None, &acct.id, DeviceType::Tablet, "Warehouse Tab A9", None)
        .unwrap();
    assert_eq!(dev_tablet.device_type, DeviceType::Tablet);

    // Verify all 3 devices belong to the same merchant account with distinct device IDs
    assert_ne!(dev_desktop.id, dev_mobile.id);
    assert_ne!(dev_mobile.id, dev_tablet.id);

    let all_devices = identity.list_devices_for_account(&conn, &acct.id).unwrap();
    assert_eq!(all_devices.len(), 3);
    assert_eq!(all_devices[0].device_type, DeviceType::Desktop);
    assert_eq!(all_devices[1].device_type, DeviceType::Mobile);
    assert_eq!(all_devices[2].device_type, DeviceType::Tablet);
}

// ================================================================================================
// 4. OFFLINE-FIRST MOBILE RETAIL CONTINUITY UNDER CLOCK DRIFT (TASK 5A INTEGRATION)
// ================================================================================================

#[test]
fn test_04_offline_mobile_retail_continuity_under_clock_drift() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    let sub_service = SubscriptionService::new();
    sub_service.ensure_schema(&mut conn).unwrap();

    let identity = IdentityService::new();
    identity.ensure_schema(&mut conn).unwrap();

    let acct = identity
        .create_merchant_account(&conn, None, "+919988776655", None)
        .unwrap();

    // Create an active subscription expiring in 365 days
    sub_service
        .activate_subscription(&mut conn, &acct.id, "PRO", Some(365), None)
        .unwrap();

    // Advance high-water mark via license_max_observed_timestamp (simulating clock rolled back by 10 days)
    let future_watermark = desktop_lib::auth_session::models::timestamp_plus_seconds(86400 * 10);
    conn.execute(
        "INSERT INTO system_metadata (key, value, updated_at) VALUES ('license_max_observed_timestamp', ?1, ?1)
         ON CONFLICT(key) DO UPDATE SET value = ?1",
        [&future_watermark],
    ).unwrap();

    // Access evaluation under clock drift
    let eval_res = sub_service
        .can_access_merchant_os(&conn, &acct.id, None)
        .expect("Access evaluation");

    // Under Task 5A security refinement: essential retail operations are ALLOWED with a clock warning!
    assert!(eval_res.allowed, "Essential mobile POS must remain allowed under clock drift");
    assert!(eval_res.clock_warning.is_some(), "Clock warning must be populated");

    // Verify operations tiering
    let (pos_allowed, _) = sub_service.is_operation_allowed(&eval_res, "POS");
    assert!(pos_allowed, "POS checkout must be allowed");

    let (inv_allowed, _) = sub_service.is_operation_allowed(&eval_res, "INVENTORY");
    assert!(inv_allowed, "Inventory lookup must be allowed");

    let (cloud_allowed, cloud_msg) = sub_service.is_operation_allowed(&eval_res, "CLOUD_SYNC");
    assert!(!cloud_allowed, "Cloud sync must be suspended during clock drift");
    assert!(cloud_msg.unwrap().contains("RESTRICTED_OPERATION_DURING_CLOCK_ROLLBACK"));
}

// ================================================================================================
// 5. MOBILE OFFLINE TRANSACTIONS & SYNC OUTBOX SEQUENCING
// ================================================================================================

#[test]
fn test_05_mobile_offline_transactions_and_sync_outbox_sequencing() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    desktop_lib::db::migration::run_sync_migrations(&mut conn).unwrap();

    let identity = IdentityService::new();
    identity.ensure_schema(&mut conn).unwrap();

    let acct = identity
        .create_merchant_account(&conn, None, "+919800011122", None)
        .unwrap();
    let dev = identity
        .register_device(&conn, None, &acct.id, DeviceType::Mobile, "Cashier Android Phone", None)
        .unwrap();

    // Store sync context in system_metadata
    conn.execute(
        "INSERT INTO system_metadata (key, value, updated_at) VALUES ('merchant_account_id', ?1, '2026-11-03T00:00:00Z')",
        [&acct.id],
    ).unwrap();
    conn.execute(
        "INSERT INTO system_metadata (key, value, updated_at) VALUES ('device_id', ?1, '2026-11-03T00:00:00Z')",
        [&dev.id],
    ).unwrap();

    // Insert 2 offline customer records into the local mobile database
    conn.execute(
        "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
         VALUES ('cust_mob_1', 'Ramesh Kumar', '+919123456789', 'Regular customer', 0, 1, '2026-11-03T10:00:00Z', '2026-11-03T10:00:00Z')",
        [],
    ).unwrap();
    desktop_lib::sync::outbox::OutboxRepository::record_customer_mutation(
        &conn,
        "cust_mob_1",
        desktop_lib::sync::models::SyncOperation::Create,
    ).unwrap();

    conn.execute(
        "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
         VALUES ('cust_mob_2', 'Sita Devi', '+919123456790', 'Wholesale buyer', 0, 1, '2026-11-03T10:05:00Z', '2026-11-03T10:05:00Z')",
        [],
    ).unwrap();
    desktop_lib::sync::outbox::OutboxRepository::record_customer_mutation(
        &conn,
        "cust_mob_2",
        desktop_lib::sync::models::SyncOperation::Create,
    ).unwrap();

    // Verify outbox contains the queued offline events
    let outbox_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sync_outbox WHERE entity_type = 'CUSTOMER' AND status = 'PENDING'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(outbox_count, 2, "Mobile outbox must contain 2 pending sync events");

    // Verify events are bound to the mobile device and merchant account
    let device_in_outbox: String = conn
        .query_row(
            "SELECT device_id FROM sync_outbox WHERE entity_id = 'cust_mob_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(device_in_outbox, dev.id, "Outbox event must record the mobile device ID");
}

// ================================================================================================
// 6. MOBILE DEVICE REPLACEMENT PRESERVES HISTORICAL DATA
// ================================================================================================

#[test]
fn test_06_mobile_device_replacement_workflow() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    let identity = IdentityService::new();
    let auth = test_auth_service();
    let device_auth = DeviceAuthService::new();

    device_auth.ensure_schema(&mut conn).unwrap();

    // Seed admin environment
    let acct = identity
        .create_merchant_account(&conn, None, "+919876500000", None)
        .unwrap();
    let biz = identity
        .create_business(&conn, None, &acct.id, "Mobile Kirana", "+919876500000", "St. 1", None)
        .unwrap();

    let admin_user = AuthService::create_initial_admin(
        &mut conn,
        "mob_owner",
        "OwnerSecret123!",
        "OwnerSecret123!",
        "Question?",
        "Answer",
    )
    .unwrap();

    let _bu = identity
        .assign_business_user(
            &conn,
            None,
            &biz.id,
            admin_user.user_id(),
            BusinessUserRole::Owner,
        )
        .unwrap();

    let old_mobile = identity
        .register_device(&conn, None, &acct.id, DeviceType::Mobile, "Old Damaged Phone", None)
        .unwrap();

    // Grant entitlement and create session via OTP verification
    let ent_id = desktop_lib::device_auth::models::generate_entitlement_id();
    let now = desktop_lib::device_auth::models::now_timestamp();
    let ent = desktop_lib::device_auth::models::DeviceAccessEntitlement {
        id: ent_id,
        merchant_account_id: acct.id.clone(),
        device_id: old_mobile.id.clone(),
        state: desktop_lib::device_auth::models::DeviceEntitlementState::Active,
        source: desktop_lib::device_auth::models::DeviceEntitlementSource::DeviceAuthorization,
        issued_at: now.clone(),
        expires_at: None,
        revoked_at: None,
        created_at: now.clone(),
        updated_at: now,
    };
    let dev_auth_repo = desktop_lib::device_auth::repository::DeviceAuthRepository::new();
    dev_auth_repo.create_entitlement(&conn, &ent).unwrap();

    let req = auth
        .request_otp(&conn, "+919876500000", None, Some(&old_mobile.id))
        .unwrap();
    let otp = req.test_otp.unwrap();
    let auth_ctx = auth
        .verify_otp(&conn, "+919876500000", &otp, &old_mobile.id, Some(admin_user.user_id()))
        .unwrap();

    // Simulate owner replacing damaged phone with a new Android Tablet
    let (new_device, new_ent) = device_auth
        .replace_device(
            &conn,
            &auth_ctx.session_token,
            &old_mobile.id,
            "New Counter Android Tablet",
            DeviceType::Tablet,
            None,
        )
        .expect("Owner authorized replacement");

    assert_eq!(new_device.device_type, DeviceType::Tablet);
    assert_eq!(new_device.device_name, "New Counter Android Tablet");
    assert_eq!(new_ent.state, DeviceEntitlementState::Active);

    // Old phone must be revoked
    let check_old = device_auth.check_device_entitlement(&conn, &acct.id, &old_mobile.id);
    assert!(check_old.is_err(), "Old device must be revoked");

    // New tablet must be active
    let check_new = device_auth.check_device_entitlement(&conn, &acct.id, &new_device.id).unwrap();
    assert_eq!(check_new.state, DeviceEntitlementState::Active);
}