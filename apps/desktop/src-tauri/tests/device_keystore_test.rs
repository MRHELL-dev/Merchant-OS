use rusqlite::Connection;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use desktop_lib::cloud::crypto;
use desktop_lib::cloud::models::*;
use desktop_lib::cloud::service::CloudService;
use desktop_lib::db::migration::run_sync_migrations;
use desktop_lib::db::DatabaseManager;
use desktop_lib::keystore::commands::{
    keystore_get_device_public_key_inner, keystore_get_status_inner,
    keystore_has_device_identity_inner,
};
use desktop_lib::keystore::error::KeystoreError;
use desktop_lib::keystore::migration::migrate_from_legacy_system_metadata;
use desktop_lib::keystore::models::MigrationOutcome;
use desktop_lib::keystore::provider::MockKeystoreProvider;
use desktop_lib::keystore::service::DeviceKeystore;
use desktop_lib::run_startup_keystore_migration;

fn temp_keystore_dir(prefix: &str) -> PathBuf {
    let mut dir = std::env::temp_dir();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    dir.push(format!("merchant_os_keystore_test_{}_{}", prefix, nonce));
    let _ = fs::create_dir_all(&dir);
    dir
}

// ================================================================================================
// 1. SECURE KEY GENERATION & METADATA TESTS
// ================================================================================================

#[test]
fn test_secure_key_generation_and_metadata() {
    let dir = temp_keystore_dir("gen_meta");
    let keystore = DeviceKeystore::default_for_platform(dir.clone());

    assert!(!keystore.has_enrolled_identity());

    let meta = keystore
        .generate_and_enroll_device("dev_pos_01", "cma_merchant_01")
        .expect("Generate and enroll device");

    assert_eq!(meta.device_id, "dev_pos_01");
    assert_eq!(meta.merchant_account_id, "cma_merchant_01");
    assert_eq!(meta.public_key_hex.len(), 64);
    assert!(!meta.created_at.is_empty());
    assert!(keystore.has_enrolled_identity());

    let status = keystore.get_status();
    assert!(status.is_enrolled);
    assert_eq!(status.device_id.as_deref(), Some("dev_pos_01"));
    assert_eq!(status.public_key.as_deref(), Some(meta.public_key_hex.as_str()));

    let _ = fs::remove_dir_all(&dir);
}

// ================================================================================================
// 2. SECURE STORAGE & RETRIEVAL (PLATFORM DPAPI / SECURE STORE)
// ================================================================================================

#[test]
fn test_secure_storage_and_retrieval_platform() {
    let dir = temp_keystore_dir("secure_storage");
    let keystore = DeviceKeystore::default_for_platform(dir.clone());

    let meta = keystore
        .generate_and_enroll_device("dev_pos_dpapi", "cma_merchant_dpapi")
        .expect("Enroll device");

    // Load signing key and verify public component
    let signing_key = keystore.load_signing_key().expect("Load signing key");
    let derived_pub = hex::encode(signing_key.verifying_key().as_bytes());
    assert_eq!(derived_pub, meta.public_key_hex);

    #[cfg(target_os = "windows")]
    {
        // On Windows, verify DPAPI ciphertext file exists and is encrypted
        let dpapi_file = dir.join("device_signing_key.dpapi");
        assert!(dpapi_file.exists());
        let ciphertext = fs::read(&dpapi_file).expect("Read DPAPI file");
        // DPAPI ciphertext is significantly larger than raw 32 bytes due to metadata, salt, and HMAC
        assert!(ciphertext.len() > 32);
        // Verify plaintext seed is not plainly readable in the ciphertext
        let seed = signing_key.to_bytes();
        assert!(!ciphertext.windows(32).any(|w| w == seed));
    }

    let _ = fs::remove_dir_all(&dir);
}

// ================================================================================================
// 3. PERSISTENCE ACROSS APPLICATION RESTARTS
// ================================================================================================

#[test]
fn test_persistence_across_application_restarts() {
    let dir = temp_keystore_dir("restart_test");

    let original_pub = {
        // Process 1: Initial startup & enrollment
        let keystore_p1 = DeviceKeystore::default_for_platform(dir.clone());
        let meta = keystore_p1
            .generate_and_enroll_device("dev_terminal_persistent", "cma_persistent_01")
            .expect("First enrollment");
        meta.public_key_hex
    };

    // Simulate process shutdown and reboot (new object instance, same storage directory)
    {
        // Process 2: Restart
        let keystore_p2 = DeviceKeystore::default_for_platform(dir.clone());
        assert!(
            keystore_p2.has_enrolled_identity(),
            "Device identity must survive application restart"
        );

        let signing_key = keystore_p2
            .load_signing_key()
            .expect("Retrieve signing key after restart");

        let loaded_pub = hex::encode(signing_key.verifying_key().as_bytes());
        assert_eq!(loaded_pub, original_pub, "Loaded public key must match original enrolled key");

        let status = keystore_p2.get_status();
        assert_eq!(status.device_id.as_deref(), Some("dev_terminal_persistent"));
        assert_eq!(status.public_key.as_deref(), Some(original_pub.as_str()));
    }

    let _ = fs::remove_dir_all(&dir);
}

// ================================================================================================
// 4. MISSING CREDENTIAL BEHAVIOR (NEVER SILENTLY REGENERATE)
// ================================================================================================

#[test]
fn test_missing_credential_returns_not_found_without_regeneration() {
    let dir = temp_keystore_dir("missing_cred");
    let keystore = DeviceKeystore::default_for_platform(dir.clone());

    let res = keystore.load_signing_key();
    assert!(res.is_err(), "Must fail when no key is enrolled");
    match res.unwrap_err() {
        KeystoreError::KeyNotFound(msg) => {
            assert!(msg.contains("No device signing key is enrolled"));
        }
        other => panic!("Expected KeyNotFound, got: {:?}", other),
    }

    // Must NOT have silently generated a key!
    assert!(!keystore.has_enrolled_identity());
    assert!(!keystore.get_status().is_enrolled);

    let _ = fs::remove_dir_all(&dir);
}

// ================================================================================================
// 5. CORRUPTED CREDENTIAL BEHAVIOR (FAIL CLOSED)
// ================================================================================================

#[test]
fn test_corrupted_credential_fails_closed_without_regeneration() {
    let dir = temp_keystore_dir("corrupted_cred");
    let keystore = DeviceKeystore::default_for_platform(dir.clone());

    keystore
        .generate_and_enroll_device("dev_pos_tamper", "cma_tamper")
        .expect("Enroll device");

    #[cfg(target_os = "windows")]
    let cred_file = dir.join("device_signing_key.dpapi");

    #[cfg(not(target_os = "windows"))]
    let cred_file = dir.join("device_signing_key.sec");

    assert!(cred_file.exists());

    // Corrupt the encrypted credential by overwriting with garbage bytes
    fs::write(&cred_file, b"corrupted_invalid_tampered_ciphertext_garbage_bytes_12345").unwrap();

    let res = keystore.load_signing_key();
    assert!(res.is_err(), "Must fail closed on corrupted credential");
    match res.unwrap_err() {
        KeystoreError::CorruptedCredential(msg) => {
            assert!(msg.contains("corrupted") || msg.contains("failed") || msg.contains("header"));
        }
        other => panic!("Expected CorruptedCredential, got: {:?}", other),
    }

    let _ = fs::remove_dir_all(&dir);
}

// ================================================================================================
// 6. INACCESSIBLE STORAGE BEHAVIOR
// ================================================================================================

#[test]
fn test_inaccessible_storage_provider_fails_closed() {
    let dir = temp_keystore_dir("inaccessible_cred");
    let mock_provider = Arc::new(MockKeystoreProvider::new());
    let keystore = DeviceKeystore::new(dir.clone(), mock_provider.clone());

    keystore
        .generate_and_enroll_device("dev_mock", "cma_mock")
        .expect("Enroll mock");

    // Inject simulated OS access failure
    mock_provider.set_inaccessible(true);

    let res = keystore.load_signing_key();
    assert!(res.is_err(), "Must fail when storage is inaccessible");
    match res.unwrap_err() {
        KeystoreError::Inaccessible(msg) => {
            assert!(msg.contains("access denied"));
        }
        other => panic!("Expected Inaccessible error, got: {:?}", other),
    }

    let _ = fs::remove_dir_all(&dir);
}

// ================================================================================================
// 7. EXISTING IDENTITY PRESERVATION (NO SILENT OVERWRITES)
// ================================================================================================

#[test]
fn test_existing_identity_preservation_rejects_overwrite() {
    let dir = temp_keystore_dir("preserve_identity");
    let keystore = DeviceKeystore::default_for_platform(dir.clone());

    let original_meta = keystore
        .generate_and_enroll_device("dev_original", "cma_orig")
        .expect("Initial enrollment");

    // Attempting to enroll a second time must fail
    let overwrite_res = keystore.generate_and_enroll_device("dev_rogue", "cma_rogue");
    assert!(overwrite_res.is_err(), "Must reject overwrite");
    match overwrite_res.unwrap_err() {
        KeystoreError::KeyAlreadyExists(msg) => {
            assert!(msg.contains("Silent key replacement is prohibited"));
        }
        other => panic!("Expected KeyAlreadyExists, got: {:?}", other),
    }

    // Original key must be untouched
    let signing_key = keystore.load_signing_key().unwrap();
    assert_eq!(
        hex::encode(signing_key.verifying_key().as_bytes()),
        original_meta.public_key_hex
    );

    let _ = fs::remove_dir_all(&dir);
}

// ================================================================================================
// 8. MIGRATION FROM LEGACY STATE (SUCCESS)
// ================================================================================================

#[test]
fn test_migration_from_legacy_system_metadata_success() {
    let dir = temp_keystore_dir("migrate_success");
    let keystore = DeviceKeystore::default_for_platform(dir.clone());

    let mut conn = Connection::open_in_memory().expect("Open in-memory DB");
    conn.execute(
        "CREATE TABLE system_metadata (id INTEGER PRIMARY KEY, key TEXT UNIQUE, value TEXT, updated_at TEXT)",
        [],
    ).unwrap();

    // Create legacy 32-byte seed stored in ordinary plaintext SQLite
    let (legacy_key, legacy_pub) = crypto::generate_ed25519_keypair();
    let legacy_hex = hex::encode(legacy_key.to_bytes());

    conn.execute(
        "INSERT INTO system_metadata (key, value, updated_at) VALUES ('device_signing_key', ?1, '2026-10-31T00:00:00Z')",
        [&legacy_hex],
    ).unwrap();
    conn.execute(
        "INSERT INTO system_metadata (key, value, updated_at) VALUES ('device_id', 'dev_migrated_legacy_01', '2026-10-31T00:00:00Z')",
        [],
    ).unwrap();
    conn.execute(
        "INSERT INTO system_metadata (key, value, updated_at) VALUES ('merchant_account_id', 'cma_migrated_01', '2026-10-31T00:00:00Z')",
        [],
    ).unwrap();

    // Execute safe migration
    let outcome = migrate_from_legacy_system_metadata(&mut conn, &keystore).expect("Migration must succeed");

    match outcome {
        MigrationOutcome::MigratedSuccessfully { device_id, public_key_hex } => {
            assert_eq!(device_id, "dev_migrated_legacy_01");
            assert_eq!(public_key_hex, legacy_pub);
        }
        other => panic!("Expected MigratedSuccessfully, got: {:?}", other),
    }

    // Verify key in secure storage
    assert!(keystore.has_enrolled_identity());
    let migrated_signing_key = keystore.load_signing_key().expect("Load migrated key");
    assert_eq!(migrated_signing_key.to_bytes(), legacy_key.to_bytes());

    // Verify legacy row is retired from SQLite
    let remaining_legacy: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM system_metadata WHERE key = 'device_signing_key'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(remaining_legacy, 0, "Plaintext legacy row must be removed");

    // Verify audit migration marker is recorded
    let migrated_at: String = conn
        .query_row(
            "SELECT value FROM system_metadata WHERE key = 'device_key_migrated_at'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!migrated_at.is_empty());

    let _ = fs::remove_dir_all(&dir);
}

// ================================================================================================
// 9. MIGRATION FAILURE PRESERVES LEGACY STATE WITHOUT CORRUPTION
// ================================================================================================

#[test]
fn test_migration_failure_preserves_legacy_state() {
    let dir = temp_keystore_dir("migrate_fail");
    let keystore = DeviceKeystore::default_for_platform(dir.clone());

    let mut conn = Connection::open_in_memory().expect("Open in-memory DB");
    conn.execute(
        "CREATE TABLE system_metadata (id INTEGER PRIMARY KEY, key TEXT UNIQUE, value TEXT, updated_at TEXT)",
        [],
    ).unwrap();

    // Seed invalid/corrupted key string
    conn.execute(
        "INSERT INTO system_metadata (key, value, updated_at) VALUES ('device_signing_key', 'not_a_valid_hex_or_base64_string', '2026-10-31T00:00:00Z')",
        [],
    ).unwrap();

    let res = migrate_from_legacy_system_metadata(&mut conn, &keystore);
    assert!(res.is_err(), "Migration must fail on invalid legacy key");
    match res.unwrap_err() {
        KeystoreError::MigrationError(msg) => {
            assert!(msg.contains("Failed to parse legacy key"));
        }
        other => panic!("Expected MigrationError, got: {:?}", other),
    }

    // Crucial: The corrupted legacy row must NOT be deleted so an admin can manually inspect/recover
    let preserved_val: String = conn
        .query_row(
            "SELECT value FROM system_metadata WHERE key = 'device_signing_key'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(preserved_val, "not_a_valid_hex_or_base64_string");

    let _ = fs::remove_dir_all(&dir);
}

// ================================================================================================
// 10. CHALLENGE-RESPONSE REGRESSION WITH KEYSTORE
// ================================================================================================

#[test]
fn test_challenge_response_regression_with_keystore() {
    let dir = temp_keystore_dir("chal_regression");
    let keystore = DeviceKeystore::default_for_platform(dir.clone());

    let meta = keystore
        .generate_and_enroll_device("dev_chal_test", "cma_chal_test")
        .expect("Enroll device");

    let challenge = crypto::generate_auth_challenge_nonce();
    let now = crypto::now_iso();

    let sig_hex = keystore
        .sign_auth_challenge(
            "cma_chal_test",
            "dev_chal_test",
            "user_cashier_01",
            &challenge,
            &now,
        )
        .expect("Sign challenge");

    assert_eq!(sig_hex.len(), 128);

    // Verify using canonical crypto verifier
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        "cma_chal_test",
        "dev_chal_test",
        "user_cashier_01",
        &challenge,
        &now,
    )
    .unwrap();

    let verify_res = crypto::verify_device_auth_signature(&meta.public_key_hex, &canonical_payload, &sig_hex);
    assert!(verify_res.is_ok(), "Signature from keystore must verify cleanly");

    let _ = fs::remove_dir_all(&dir);
}

// ================================================================================================
// 11. HYBRID OPERATOR AUTHENTICATION REGRESSION WITH KEYSTORE
// ================================================================================================

#[test]
fn test_hybrid_authentication_regression_with_keystore() {
    let dir = temp_keystore_dir("hybrid_regression");
    let keystore = DeviceKeystore::default_for_platform(dir.clone());

    let meta = keystore
        .generate_and_enroll_device("dev_hybrid_pos", "cma_hybrid_merchant")
        .expect("Enroll device");

    let mut conn = Connection::open_in_memory().expect("Open DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_sync_migrations(&mut conn).expect("Run migrations");

    let cloud_service = CloudService::new();
    let test_password = "OperatorPass123!";

    // Seed merchant, business, owner with password, and device with enrolled public key from keystore
    cloud_service
        .create_merchant_account(&conn, "cma_hybrid_merchant", Some("Hybrid Shop"), CloudMerchantAccountStatus::Active)
        .unwrap();
    cloud_service
        .create_business(&conn, "biz_hybrid", "cma_hybrid_merchant", "Main Outlet", CloudBusinessStatus::Active)
        .unwrap();
    cloud_service
        .create_business_user_with_password(
            &conn,
            "cbu_hybrid_owner",
            "cma_hybrid_merchant",
            "biz_hybrid",
            "user_hybrid_owner",
            CloudUserRole::Owner,
            CloudBusinessUserStatus::Active,
            test_password,
        )
        .unwrap();
    cloud_service
        .create_device_with_key_and_role(
            &conn,
            "dev_hybrid_pos",
            "cma_hybrid_merchant",
            CloudDeviceType::Desktop,
            "Front Register",
            CloudDeviceStatus::Active,
            Some(&meta.public_key_hex),
            Some(CloudUserRole::Owner),
        )
        .unwrap();

    // 1. Request Challenge
    let chal_resp = cloud_service
        .request_auth_challenge(&conn, "cma_hybrid_merchant", "dev_hybrid_pos", "user_hybrid_owner")
        .expect("Request challenge");

    // 2. Sign Challenge with Keystore
    let now = crypto::now_iso();
    let sig_hex = keystore
        .sign_auth_challenge(
            "cma_hybrid_merchant",
            "dev_hybrid_pos",
            "user_hybrid_owner",
            &chal_resp.challenge,
            &now,
        )
        .expect("Sign challenge");

    // 3. Authenticate with Challenge + Password
    let auth_resp = cloud_service
        .authenticate_with_challenge(
            &conn,
            CloudVerifyChallengeInput {
                merchant_account_id: "cma_hybrid_merchant".to_string(),
                device_id: "dev_hybrid_pos".to_string(),
                challenge: chal_resp.challenge,
                timestamp: now,
                signature: sig_hex,
                user_id: "user_hybrid_owner".to_string(),
                password: Some(test_password.to_string()),
            },
            None,
        )
        .expect("Hybrid authentication with keystore must succeed");

    assert!(auth_resp.token.starts_with("tok_cloud_"));
    assert_eq!(auth_resp.session.role, CloudUserRole::Owner);

    let _ = fs::remove_dir_all(&dir);
}

// ================================================================================================
// 12. FRONTEND BOUNDARY VERIFICATION (NEVER EXPOSE PRIVATE KEY)
// ================================================================================================

#[test]
fn test_frontend_boundary_never_exposes_private_key() {
    let dir = temp_keystore_dir("boundary_test");
    let keystore = DeviceKeystore::default_for_platform(dir.clone());

    let meta = keystore
        .generate_and_enroll_device("dev_boundary", "cma_boundary")
        .expect("Enroll device");

    let signing_key = keystore.load_signing_key().unwrap();
    let raw_private_bytes = signing_key.to_bytes();
    let private_hex = hex::encode(raw_private_bytes);

    // Test IPC Command 1: keystore_has_device_identity
    assert!(keystore_has_device_identity_inner(&keystore));

    // Test IPC Command 2: keystore_get_device_public_key
    let pub_key_opt = keystore_get_device_public_key_inner(&keystore);
    assert_eq!(pub_key_opt.as_deref(), Some(meta.public_key_hex.as_str()));

    // Test IPC Command 3: keystore_get_status
    let status_dto = keystore_get_status_inner(&keystore);
    assert!(status_dto.is_enrolled);
    assert_eq!(status_dto.device_id.as_deref(), Some("dev_boundary"));
    assert_eq!(status_dto.public_key.as_deref(), Some(meta.public_key_hex.as_str()));

    // Serialize DTO to JSON as it would appear to frontend JavaScript
    let json_str = serde_json::to_string(&status_dto).unwrap();

    // Strict boundary assertion: Private key or seed must NEVER appear anywhere in the serialized payload
    assert!(!json_str.contains(&private_hex), "Private key hex must never appear in IPC responses");
    assert!(!json_str.contains("private"), "Private key fields must never exist in DTO");
    assert!(!json_str.contains("signingKey"), "SigningKey must never exist in DTO");

    let _ = fs::remove_dir_all(&dir);
}

// ================================================================================================
// 13. AUTOMATIC STARTUP MIGRATION INVOCATION TESTS
// ================================================================================================

#[test]
fn test_startup_migration_invocation_success() {
    let dir = temp_keystore_dir("startup_migrate_success");
    let keystore = DeviceKeystore::default_for_platform(dir.clone());
    let db = DatabaseManager::open_in_memory().expect("Open in-memory DB");

    // Seed legacy key in system_metadata
    let (legacy_key, legacy_pub) = crypto::generate_ed25519_keypair();
    let legacy_hex = hex::encode(legacy_key.to_bytes());

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO system_metadata (key, value, updated_at) VALUES ('device_signing_key', ?1, '2026-10-31T00:00:00Z')",
            [&legacy_hex],
        ).unwrap();
        conn.execute(
            "INSERT INTO system_metadata (key, value, updated_at) VALUES ('device_id', 'dev_startup_migrated_01', '2026-10-31T00:00:00Z')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO system_metadata (key, value, updated_at) VALUES ('merchant_account_id', 'cma_startup_01', '2026-10-31T00:00:00Z')",
            [],
        ).unwrap();
        Ok(())
    }).unwrap();

    // Invoke the official startup migration helper
    let outcome = run_startup_keystore_migration(&db, &keystore, true)
        .expect("Startup migration must succeed");

    match outcome {
        MigrationOutcome::MigratedSuccessfully { device_id, public_key_hex } => {
            assert_eq!(device_id, "dev_startup_migrated_01");
            assert_eq!(public_key_hex, legacy_pub);
        }
        other => panic!("Expected MigratedSuccessfully, got: {:?}", other),
    }

    // Verify key in secure keystore
    assert!(keystore.has_enrolled_identity());
    let loaded_key = keystore.load_signing_key().expect("Load migrated key");
    assert_eq!(loaded_key.to_bytes(), legacy_key.to_bytes());

    // Verify legacy row deleted from SQLite and migration marker recorded
    db.with_connection(|conn| {
        let remaining: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM system_metadata WHERE key = 'device_signing_key'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(remaining, 0, "Plaintext legacy key must be retired");

        let marker: String = conn
            .query_row(
                "SELECT value FROM system_metadata WHERE key = 'device_key_migrated_at'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!marker.is_empty(), "Migration marker must be recorded");
        Ok(())
    }).unwrap();

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_startup_migration_idempotency_and_preservation() {
    let dir = temp_keystore_dir("startup_migrate_idempotent");
    let keystore = DeviceKeystore::default_for_platform(dir.clone());
    let db = DatabaseManager::open_in_memory().expect("Open in-memory DB");

    // First, enroll an authoritative device identity directly in secure storage
    let original_meta = keystore
        .generate_and_enroll_device("dev_existing_secure", "cma_existing_merchant")
        .expect("Enroll secure identity");

    // Even if SQLite has a stray or conflicting legacy row:
    let (stray_key, _) = crypto::generate_ed25519_keypair();
    let stray_hex = hex::encode(stray_key.to_bytes());
    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO system_metadata (key, value, updated_at) VALUES ('device_signing_key', ?1, '2026-10-31T00:00:00Z')",
            [&stray_hex],
        ).unwrap();
        Ok(())
    }).unwrap();

    // Startup migration must detect existing enrollment and return AlreadyMigrated
    let outcome = run_startup_keystore_migration(&db, &keystore, true)
        .expect("Must return Ok(AlreadyMigrated)");
    assert_eq!(outcome, MigrationOutcome::AlreadyMigrated);

    // Existing key must be completely preserved and NOT overwritten by stray key
    let loaded_key = keystore.load_signing_key().unwrap();
    let loaded_pub = hex::encode(loaded_key.verifying_key().as_bytes());
    assert_eq!(loaded_pub, original_meta.public_key_hex);
    assert_ne!(loaded_key.to_bytes(), stray_key.to_bytes());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_startup_migration_missing_legacy_key_proceeds_safely() {
    let dir = temp_keystore_dir("startup_missing_key");
    let keystore = DeviceKeystore::default_for_platform(dir.clone());
    let db = DatabaseManager::open_in_memory().expect("Open in-memory DB");

    // Clean database with no legacy keys
    let outcome = run_startup_keystore_migration(&db, &keystore, true)
        .expect("Missing key must succeed cleanly");
    assert_eq!(outcome, MigrationOutcome::NoLegacyKeyFound);

    // Must NOT have silently generated a replacement key
    assert!(!keystore.has_enrolled_identity());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_startup_migration_corrupted_key_fails_closed_and_preserves_state() {
    let dir = temp_keystore_dir("startup_corrupted_key");
    let keystore = DeviceKeystore::default_for_platform(dir.clone());
    let db = DatabaseManager::open_in_memory().expect("Open in-memory DB");

    // Seed invalid/corrupted key string
    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO system_metadata (key, value, updated_at) VALUES ('device_signing_key', 'invalid_corrupted_string_!!!', '2026-10-31T00:00:00Z')",
            [],
        ).unwrap();
        Ok(())
    }).unwrap();

    // In release mode, startup migration must return Err to abort startup safely
    let res = run_startup_keystore_migration(&db, &keystore, true);
    assert!(res.is_err(), "Must return Err on corrupted legacy key");
    let err_str = res.unwrap_err();
    assert!(err_str.contains("Startup keystore migration failed"));

    // Crucial: The corrupted legacy row in SQLite must NOT be deleted so an administrator can recover it
    db.with_connection(|conn| {
        let preserved_val: String = conn
            .query_row(
                "SELECT value FROM system_metadata WHERE key = 'device_signing_key'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(preserved_val, "invalid_corrupted_string_!!!");
        Ok(())
    }).unwrap();

    // Must NOT have silently generated a replacement key
    assert!(!keystore.has_enrolled_identity());

    let _ = fs::remove_dir_all(&dir);
}

// ================================================================================================
// 17. CROSS-PLATFORM FILE-PROTECTED PROVIDER (ANDROID / UNIX KEYSTORE)
// ================================================================================================

#[test]
fn test_17_cross_platform_file_protected_provider_integrity_and_signing() {
    let dir = temp_keystore_dir("file_protected_android");
    let file_provider = Arc::new(desktop_lib::keystore::provider::FileProtectedProvider::new(dir.clone()));
    let keystore = DeviceKeystore::new(dir.clone(), file_provider);

    assert_eq!(keystore.provider_name(), "File-Protected Secure Storage (POSIX 0600 / Checksummed)");
    assert!(!keystore.has_enrolled_identity());

    // Enroll an Android mobile terminal
    let meta = keystore
        .generate_and_enroll_device("dev_android_phone_01", "cma_merchant_mobile")
        .expect("Enroll Android device");

    assert_eq!(meta.device_id, "dev_android_phone_01");
    assert_eq!(meta.merchant_account_id, "cma_merchant_mobile");
    assert_eq!(meta.public_key_hex.len(), 64);
    assert!(keystore.has_enrolled_identity());

    // Verify signing and signature verification
    use ed25519_dalek::{Signer, Verifier};
    let signing_key = keystore.load_signing_key().expect("Load signing key");
    let derived_pub = hex::encode(signing_key.verifying_key().as_bytes());
    assert_eq!(derived_pub, meta.public_key_hex);

    let payload = b"MerchantOS::Transaction::Sale::tx_1001";
    let sig = signing_key.sign(payload);
    assert_eq!(sig.to_bytes().len(), 64);

    let is_valid = signing_key.verifying_key().verify(payload, &sig).is_ok();
    assert!(is_valid, "Mobile signature must verify with public key");

    // Verify tamper detection on the protected file
    let cred_file = dir.join("device_signing_key.sec");
    assert!(cred_file.exists(), "Credential file must exist");

    let mut bytes = fs::read(&cred_file).unwrap();
    // Tamper with payload byte
    let last_idx = bytes.len() - 1;
    bytes[last_idx] ^= 0xFF;
    fs::write(&cred_file, &bytes).unwrap();

    // Loading signing key after tampering must fail with CorruptedCredential
    let load_res = keystore.load_signing_key();
    assert!(load_res.is_err(), "Must fail when file is tampered");
    match load_res.unwrap_err() {
        KeystoreError::CorruptedCredential(msg) => {
            assert!(msg.contains("checksum mismatch"));
        }
        other => panic!("Expected CorruptedCredential, got {:?}", other),
    }

    let _ = fs::remove_dir_all(&dir);
}
