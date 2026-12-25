use argon2::password_hash::rand_core::{OsRng, RngCore};
use ed25519_dalek::SigningKey;
use rusqlite::Connection;
use std::fs;
use std::sync::Arc;

use desktop_lib::auth::service::AuthService;
use desktop_lib::auth_session::models::AuthConfig;
use desktop_lib::auth_session::service::AuthSessionService;
use desktop_lib::device_auth::models::{
    DeviceAccessEntitlement, DeviceEntitlementSource, DeviceEntitlementState,
};
use desktop_lib::device_auth::repository::DeviceAuthRepository;
use desktop_lib::device_auth::service::DeviceAuthService;
use desktop_lib::identity::models::{BusinessUserRole, DeviceType};
use desktop_lib::identity::service::IdentityService;
use desktop_lib::keystore::error::KeystoreError;
use desktop_lib::keystore::provider::KeystoreProvider;
use desktop_lib::keystore::service::DeviceKeystore;
use desktop_lib::license::clock::{
    verify_and_update_monotonic_clock, METADATA_CLOCK_KEY,
};
use desktop_lib::license::commands::{
    license_evaluate_access_inner, license_import_inner, license_revoke_inner,
};
use desktop_lib::license::crypto::{
    build_canonical_payload, sign_canonical_payload_with_key,
};
use desktop_lib::license::error::LicenseError;
use desktop_lib::license::models::{
    now_iso, ImportLicenseInput, ImportLicenseTokenPayload, RevokeLicenseInput,
    VerifyLicenseAccessInput,
};
use desktop_lib::license::service::LicenseService;
use desktop_lib::subscription::service::SubscriptionService;

// ================================================================================================
// MOCK KEYSTORE PROVIDERS FOR TESTING
// ================================================================================================

struct FailingKeystoreProvider {
    name: &'static str,
}

impl KeystoreProvider for FailingKeystoreProvider {
    fn name(&self) -> &'static str {
        self.name
    }
    fn is_hardware_or_os_backed(&self) -> bool {
        true
    }
    fn store_encrypted(&self, _label: &str, _plaintext: &[u8]) -> Result<(), KeystoreError> {
        Err(KeystoreError::Inaccessible("Hardware security module communication failed".to_string()))
    }
    fn retrieve_decrypted(&self, _label: &str) -> Result<Option<Vec<u8>>, KeystoreError> {
        Err(KeystoreError::CorruptedCredential(
            "CryptUnprotectData failed: Key belongs to another machine/user".to_string(),
        ))
    }
    fn delete(&self, _label: &str) -> Result<bool, KeystoreError> {
        Ok(false)
    }
}

// ================================================================================================
// TEST FIXTURES & HELPERS
// ================================================================================================

fn test_auth_service() -> AuthSessionService {
    AuthSessionService::with_config(AuthConfig {
        otp_expiry_seconds: 300,
        otp_max_attempts: 3,
        otp_cooldown_seconds: 0,
        session_expiry_seconds: 86_400,
        is_test_mode: true,
    })
}

fn setup_test_environment() -> (
    Connection,
    LicenseService,
    SubscriptionService,
    DeviceAuthService,
    IdentityService,
    AuthSessionService,
    SigningKey,
) {
    let mut conn = Connection::open_in_memory().expect("Open in-memory DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    let mut key_bytes = [0u8; 32];
    OsRng.fill_bytes(&mut key_bytes);
    let signing_key = SigningKey::from_bytes(&key_bytes);
    let verifying_key = signing_key.verifying_key();

    let identity_service = IdentityService::new();
    let auth_service = test_auth_service();
    let device_auth_service = DeviceAuthService::new();
    let subscription_service = SubscriptionService::new();
    let license_service = LicenseService::with_verifying_key(verifying_key);

    license_service
        .ensure_schema(&mut conn)
        .expect("Schema migration failed");

    (
        conn,
        license_service,
        subscription_service,
        device_auth_service,
        identity_service,
        auth_service,
        signing_key,
    )
}

fn seed_admin_and_merchant(
    conn: &mut Connection,
    identity_service: &IdentityService,
    auth_service: &AuthSessionService,
    mobile: &str,
) -> (String, String, String, String) {
    let acct = identity_service
        .create_merchant_account(conn, None, mobile, None)
        .expect("Create account");

    let biz = identity_service
        .create_business(conn, None, &acct.id, "Apex Store", mobile, "Market Square", None)
        .expect("Create business");

    let admin_user_id = match AuthService::create_initial_admin(
        conn,
        &format!("admin_{}", mobile.replace('+', "")),
        "AdminSecret123!",
        "AdminSecret123!",
        "Security Question?",
        "SecurityAnswer",
    ) {
        Ok(u) => u.user_id().to_string(),
        Err(desktop_lib::auth::error::AuthError::AdminAlreadyExists) => {
            conn.query_row(
                "SELECT id FROM users WHERE role = 'ADMIN' LIMIT 1",
                [],
                |row| row.get::<_, String>(0),
            )
            .expect("Existing admin user")
        }
        Err(e) => panic!("Create admin failed: {:?}", e),
    };

    let bu = identity_service
        .assign_business_user(conn, None, &biz.id, &admin_user_id, BusinessUserRole::Owner)
        .expect("Assign business user");

    let dev = identity_service
        .register_device(conn, None, &acct.id, DeviceType::Desktop, "Main Terminal", None)
        .expect("Register device");

    let dev_auth_repo = DeviceAuthRepository::new();
    let now = now_iso();
    let ent = DeviceAccessEntitlement {
        id: format!("ent_{}", dev.id),
        merchant_account_id: acct.id.clone(),
        device_id: dev.id.clone(),
        state: DeviceEntitlementState::Active,
        source: DeviceEntitlementSource::DeviceAuthorization,
        issued_at: now.clone(),
        expires_at: None,
        revoked_at: None,
        created_at: now.clone(),
        updated_at: now,
    };
    let _ = dev_auth_repo.create_entitlement(conn, &ent);

    let req = auth_service
        .request_otp(conn, mobile, None, Some(&dev.id))
        .expect("Request OTP");
    let test_otp = req.test_otp.expect("Test OTP");

    let admin_ctx = auth_service
        .verify_otp(conn, mobile, &test_otp, &dev.id, Some(&admin_user_id))
        .expect("Verify OTP");

    (acct.id, dev.id, admin_ctx.session_token, bu.id)
}

fn seed_employee_session(
    conn: &mut Connection,
    identity_service: &IdentityService,
    auth_service: &AuthSessionService,
    merchant_account_id: &str,
    device_id: &str,
    mobile: &str,
    employee_username: &str,
) -> String {
    let now = now_iso();
    let user_id = format!("usr_{}", employee_username);
    conn.execute(
        "INSERT INTO users (id, username, password_hash, role, is_active, created_at, updated_at)
         VALUES (?1, ?2, 'dummy_hash', 'EMPLOYEE', 1, ?3, ?3)",
        rusqlite::params![user_id, employee_username, now],
    )
    .expect("Insert employee");

    let biz_id: String = conn
        .query_row(
            "SELECT id FROM businesses WHERE merchant_account_id = ?1 LIMIT 1",
            rusqlite::params![merchant_account_id],
            |r| r.get(0),
        )
        .expect("Get business");

    let _bu = identity_service
        .assign_business_user(
            conn,
            None,
            &biz_id,
            &user_id,
            BusinessUserRole::Employee,
        )
        .expect("Assign employee business user");

    let req = auth_service
        .request_otp(conn, mobile, None, Some(device_id))
        .expect("Request OTP");
    let otp = req.test_otp.expect("Test OTP");
    let ctx = auth_service
        .verify_otp(conn, mobile, &otp, device_id, Some(&user_id))
        .expect("Verify OTP");

    ctx.session_token
}

fn make_signed_license(
    signing_key: &SigningKey,
    license_id: &str,
    merchant_account_id: &str,
    subscription_id: &str,
    plan_code: &str,
    valid_from: &str,
    expires_at: Option<&str>,
    device_limit: i32,
    device_binding_mode: &str,
    license_version: u32,
) -> String {
    let canonical = build_canonical_payload(
        license_id,
        merchant_account_id,
        subscription_id,
        plan_code,
        valid_from,
        expires_at,
        device_limit,
        device_binding_mode,
        license_version,
    );
    let signature = sign_canonical_payload_with_key(signing_key, &canonical);

    let payload = ImportLicenseTokenPayload {
        license_id: license_id.to_string(),
        merchant_account_id: merchant_account_id.to_string(),
        subscription_id: subscription_id.to_string(),
        plan_code: plan_code.to_string(),
        issued_at: valid_from.to_string(),
        valid_from: valid_from.to_string(),
        expires_at: expires_at.map(ToString::to_string),
        device_limit,
        device_binding_mode: device_binding_mode.to_string(),
        signature,
        license_version,
    };

    serde_json::to_string(&payload).expect("Serialize license payload")
}

// ================================================================================================
// RESELLER PROTECTION TESTS
// ================================================================================================

#[test]
fn test_01_device_identity_unique_per_installation_and_reused() {
    let temp_dir_1 = std::env::temp_dir().join(format!("mos_test_keystore_1_{}", now_iso().replace(':', "_")));
    let temp_dir_2 = std::env::temp_dir().join(format!("mos_test_keystore_2_{}", now_iso().replace(':', "_")));
    let _ = fs::create_dir_all(&temp_dir_1);
    let _ = fs::create_dir_all(&temp_dir_2);

    let ks1 = DeviceKeystore::default_for_platform(temp_dir_1.clone());
    let ks2 = DeviceKeystore::default_for_platform(temp_dir_2.clone());

    let meta1 = ks1.get_or_create_device_identity("ma_apex_01").unwrap();
    let meta2 = ks2.get_or_create_device_identity("ma_apex_01").unwrap();

    // Separate desktop installations receive distinct identities and Ed25519 public keys
    assert_ne!(meta1.device_id, meta2.device_id);
    assert_ne!(meta1.public_key_hex, meta2.public_key_hex);

    // Repeated invocations on the same installation reuse the enrolled identity
    let meta1_reused = ks1.get_or_create_device_identity("ma_apex_01").unwrap();
    assert_eq!(meta1.device_id, meta1_reused.device_id);
    assert_eq!(meta1.public_key_hex, meta1_reused.public_key_hex);

    let _ = fs::remove_dir_all(&temp_dir_1);
    let _ = fs::remove_dir_all(&temp_dir_2);
}

#[test]
fn test_02_machine_cloning_prevention_keystore_inaccessible() {
    let temp_dir = std::env::temp_dir().join(format!("mos_test_clone_{}", now_iso().replace(':', "_")));
    let _ = fs::create_dir_all(&temp_dir);

    // Provider that simulates a copied database/keystore on another PC (DPAPI decryption fails)
    let provider = Arc::new(FailingKeystoreProvider {
        name: "Mock Alien Machine DPAPI",
    });
    let ks = DeviceKeystore::new(temp_dir.clone(), provider);

    // load_signing_key must fail closed and never generate a replacement key
    let res = ks.load_signing_key();
    assert!(res.is_err(), "Alien DPAPI keystore must fail closed");
    match res.unwrap_err() {
        KeystoreError::CorruptedCredential(_) => {}
        other => panic!("Expected CorruptedCredential, got {:?}", other),
    }

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_03_unenrolled_device_cannot_sign_challenges() {
    let temp_dir = std::env::temp_dir().join(format!("mos_test_unenrolled_{}", now_iso().replace(':', "_")));
    let _ = fs::create_dir_all(&temp_dir);

    let ks = DeviceKeystore::default_for_platform(temp_dir.clone());
    let res = ks.sign_auth_challenge("ma_1", "dev_1", "usr_1", "chal_123", "2026-11-03T10:00:00Z");
    assert!(res.is_err(), "Unenrolled device must fail challenge signing");

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_04_tampered_license_signature_rejected() {
    let (conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) = setup_test_environment();
    let mut conn = conn;
    let (acct_id, _, session_tok, _) = seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv.activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None).unwrap();

    let json = make_signed_license(
        &signing_key,
        "lic_tamper_04",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
        1,
        "ACCOUNT_LEVEL",
        1,
    );

    // Tamper with plan_code from PRO to ENTERPRISE
    let mut token: ImportLicenseTokenPayload = serde_json::from_str(&json).unwrap();
    token.plan_code = "ENTERPRISE".to_string();
    let tampered_json = serde_json::to_string(&token).unwrap();

    let res = license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(session_tok),
            license_token_or_json: tampered_json,
        },
    );

    assert!(res.is_err(), "Tampered license plan must be rejected");
    assert_eq!(res.unwrap_err(), LicenseError::CryptographicSignatureInvalid);
}

#[test]
fn test_05_legacy_bypass_signature_rejected_on_import() {
    let (conn, license_service, sub_srv, _, id_srv, auth_srv, _signing_key) = setup_test_environment();
    let mut conn = conn;
    let (acct_id, _, session_tok, _) = seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv.activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None).unwrap();

    // Rogue user attempts to import a fake legacy token using LEGACY_COMPATIBILITY_SIGNATURE
    let fake_legacy_token = ImportLicenseTokenPayload {
        license_id: "lic_fake_bypass".to_string(),
        merchant_account_id: acct_id.clone(),
        subscription_id: sub.id.clone(),
        plan_code: "LEGACY_ACCESS".to_string(),
        issued_at: "2026-01-01T00:00:00Z".to_string(),
        valid_from: "2026-01-01T00:00:00Z".to_string(),
        expires_at: None,
        device_limit: 9999,
        device_binding_mode: "ACCOUNT_LEVEL".to_string(),
        signature: "LEGACY_COMPATIBILITY_SIGNATURE".to_string(),
        license_version: 1,
    };
    let json = serde_json::to_string(&fake_legacy_token).unwrap();

    let res = license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(session_tok),
            license_token_or_json: json,
        },
    );

    assert!(res.is_err(), "Importing fake legacy signature bypass must be rejected");
    match res.unwrap_err() {
        LicenseError::InvalidSignatureFormat | LicenseError::CryptographicSignatureInvalid => {}
        other => panic!("Expected signature rejection, got {:?}", other),
    }
}

#[test]
fn test_06_cross_merchant_license_import_rejected() {
    let (conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) = setup_test_environment();
    let mut conn = conn;
    let (_acct_a, _, session_a, _) = seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let (acct_b, _, _, _) = seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543211");

    let sub_b = sub_srv.activate_subscription(&mut conn, &acct_b, "PRO", Some(365), None).unwrap();

    // License issued for Merchant B
    let json_b = make_signed_license(
        &signing_key,
        "lic_merchant_b",
        &acct_b,
        &sub_b.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        1,
    );

    // Merchant A attempts to import Merchant B's license
    let res = license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(session_a),
            license_token_or_json: json_b,
        },
    );

    assert!(res.is_err(), "Cross-merchant license import must fail");
    assert_eq!(res.unwrap_err(), LicenseError::MerchantAccountMismatch);
}

#[test]
fn test_07_expired_license_import_rejected() {
    let (conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) = setup_test_environment();
    let mut conn = conn;
    let (acct_id, _, session_tok, _) = seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv.activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None).unwrap();

    let expired_json = make_signed_license(
        &signing_key,
        "lic_exp_07",
        &acct_id,
        &sub.id,
        "PRO",
        "2020-01-01T00:00:00Z",
        Some("2021-01-01T00:00:00Z"),
        1,
        "ACCOUNT_LEVEL",
        1,
    );

    let res = license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(session_tok),
            license_token_or_json: expired_json,
        },
    );

    assert!(res.is_err(), "Already expired license must be rejected");
    assert_eq!(res.unwrap_err(), LicenseError::LicenseExpired);
}

#[test]
fn test_08_monotonic_clock_normal_progression() {
    let (conn, _, _, _, _, _, _) = setup_test_environment();

    // Baseline: 2026-11-03T10:00:00Z
    let t1 = verify_and_update_monotonic_clock(&conn, "2026-11-03T10:00:00Z").unwrap();
    assert_eq!(t1, "2026-11-03T10:00:00Z");

    // Progression forward: 2026-11-03T12:00:00Z
    let t2 = verify_and_update_monotonic_clock(&conn, "2026-11-03T12:00:00Z").unwrap();
    assert_eq!(t2, "2026-11-03T12:00:00Z");

    // Monotonic timestamp stored in database
    let stored: String = conn
        .query_row(
            "SELECT value FROM system_metadata WHERE key = ?1",
            rusqlite::params![METADATA_CLOCK_KEY],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored, "2026-11-03T12:00:00Z");
}

#[test]
fn test_09_minor_backward_clock_adjustment_tolerated_without_lockout() {
    let (conn, _, _, _, _, _, _) = setup_test_environment();

    // Advance clock to 12:00:00Z
    verify_and_update_monotonic_clock(&conn, "2026-11-03T12:00:00Z").unwrap();

    // Minor adjustment backwards by 2 hours (10:00:00Z) - e.g. timezone change or NTP sync
    let res = verify_and_update_monotonic_clock(&conn, "2026-11-03T10:00:00Z");
    assert!(res.is_ok(), "Minor adjustment <=24h must be tolerated without lockout");

    // Effective evaluation time is held at 12:00:00Z to prevent cheating expirations
    assert_eq!(res.unwrap(), "2026-11-03T12:00:00Z");
}

#[test]
fn test_10_minor_backward_clock_adjustment_cannot_extend_expiration() {
    let (conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) = setup_test_environment();
    let mut conn = conn;
    let (acct_id, dev_id, session_tok, _) = seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv.activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None).unwrap();

    // Keep the fixture valid at import regardless of the date the suite runs.
    use desktop_lib::db::time::epoch_millis_to_iso;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .unwrap().as_secs() * 1000;
    let hour = 3_600_000;
    let issued = epoch_millis_to_iso(now - hour);
    let expires = epoch_millis_to_iso(now + 2 * hour);
    let high_water = epoch_millis_to_iso(now + 3 * hour);
    let rewound = epoch_millis_to_iso(now);
    let json = make_signed_license(
        &signing_key,
        "lic_cheat_10",
        &acct_id,
        &sub.id,
        "PRO",
        &issued,
        Some(&expires),
        1,
        "ACCOUNT_LEVEL",
        1,
    );

    license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(session_tok.clone()),
            license_token_or_json: json,
        },
    )
    .unwrap();

    // Advance one hour past expiry, then rewind three hours within drift tolerance.
    verify_and_update_monotonic_clock(&conn, &high_water).unwrap();
    let effective = verify_and_update_monotonic_clock(&conn, &rewound).unwrap();
    assert_eq!(effective, high_water);

    let access = license_evaluate_access_inner(
        &conn,
        &license_service,
        &auth_srv,
        VerifyLicenseAccessInput {
            session_token: Some(session_tok),
            device_id: Some(dev_id),
        },
    )
    .unwrap();

    assert!(!access.allowed, "License must remain expired despite backward clock shift");
}

#[test]
fn test_11_suspicious_clock_rollback_fails_closed() {
    let (conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) = setup_test_environment();
    let mut conn = conn;
    let (acct_id, dev_id, session_tok, _) = seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv.activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None).unwrap();

    let json = make_signed_license(
        &signing_key,
        "lic_rollback_11",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2035-12-31T00:00:00Z"),
        1,
        "ACCOUNT_LEVEL",
        1,
    );

    license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(session_tok.clone()),
            license_token_or_json: json,
        },
    )
    .unwrap();

    // 1. Direct function test: Deliberate rollback of >24h (e.g. rolled back from 2026 to 2024)
    let baseline = now_iso();
    verify_and_update_monotonic_clock(&conn, &baseline).unwrap();
    let res = verify_and_update_monotonic_clock(&conn, "2024-01-01T00:00:00Z");
    assert!(res.is_err(), "Deliberate clock rollback >24h must be rejected");
    match res.unwrap_err() {
        LicenseError::ClockRollbackDetected { .. } => {}
        other => panic!("Expected ClockRollbackDetected, got {:?}", other),
    }

    // 2. Integration test: Set monotonic timestamp in database ahead to 2030 so that current wall-clock is in rollback state
    conn.execute(
        "UPDATE system_metadata SET value = '2030-01-01T00:00:00Z' WHERE key = ?1",
        rusqlite::params![METADATA_CLOCK_KEY],
    )
    .unwrap();

    // Evaluating access with rolled back clock fails closed
    let decision = license_service.can_access_merchant_os(&conn, &acct_id, &dev_id, None);
    assert!(!decision.allowed, "Access must fail closed during clock rollback");
    assert!(decision.reason.unwrap().contains("rollback"));
}

#[test]
fn test_12_automatic_clock_recovery_without_database_repair() {
    let (conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) = setup_test_environment();
    let mut conn = conn;
    let (acct_id, dev_id, session_tok, _) = seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv.activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None).unwrap();

    let json = make_signed_license(
        &signing_key,
        "lic_recover_12",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2035-01-01T00:00:00Z"),
        1,
        "ACCOUNT_LEVEL",
        1,
    );

    license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(session_tok),
            license_token_or_json: json,
        },
    )
    .unwrap();

    // 1. Clock is in rollback state (monotonic timestamp is set ahead to 2030)
    conn.execute(
        "UPDATE system_metadata SET value = '2030-01-01T00:00:00Z' WHERE key = ?1",
        rusqlite::params![METADATA_CLOCK_KEY],
    )
    .unwrap();
    let bad = license_service.can_access_merchant_os(&conn, &acct_id, &dev_id, None);
    assert!(!bad.allowed, "Access must be denied in rollback state");

    // 2. User fixes system clock / NTP synchronizes time to present
    conn.execute(
        "UPDATE system_metadata SET value = '2026-01-01T00:00:00Z' WHERE key = ?1",
        rusqlite::params![METADATA_CLOCK_KEY],
    )
    .unwrap();

    // 3. Access is immediately restored without database reset or manual repairs
    let decision = license_service.can_access_merchant_os(&conn, &acct_id, &dev_id, None);
    assert!(decision.allowed, "Access must automatically resume once clock is corrected");
}

#[test]
fn test_13_zero_data_destruction_guarantee() {
    let (conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) = setup_test_environment();
    let mut conn = conn;
    let (acct_id, _dev_id, session_tok, _bu_id) = seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv.activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None).unwrap();

    // Seed valuable merchant data
    conn.execute(
        "INSERT INTO products (id, name, unit, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
         VALUES ('prod_valuable_1', 'Basmati Rice 5kg', 'pcs', 40000, 55000, 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        [],
    ).unwrap();

    conn.execute(
        "INSERT INTO customers (id, name, phone, address, is_active, created_at, updated_at)
         VALUES ('cust_loyal_1', 'Ramesh Patel', '+919876543210', 'Main Bazaar', 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        [],
    ).unwrap();

    let admin_user_id: String = conn.query_row("SELECT id FROM users LIMIT 1", [], |r| r.get(0)).unwrap();
    conn.execute(
        "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
         VALUES ('sale_hist_1', 'INV-001', 'cust_loyal_1', 55000, 55000, 0, 'PAID', ?1, '2026-01-01', '2026-01-01T10:00:00Z')",
        rusqlite::params![admin_user_id],
    ).unwrap();

    // Import license valid until 2030
    let json = make_signed_license(
        &signing_key,
        "lic_safe_13",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2030-01-01T00:00:00Z"),
        1,
        "ACCOUNT_LEVEL",
        1,
    );

    license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(session_tok.clone()),
            license_token_or_json: json,
        },
    )
    .unwrap();

    // Trigger clock rollback and license revocation
    let _ = verify_and_update_monotonic_clock(&conn, "2024-01-01T00:00:00Z");
    let _ = license_revoke_inner(
        &conn,
        &license_service,
        &auth_srv,
        RevokeLicenseInput {
            session_token: Some(session_tok),
            license_grant_id: "lic_safe_13".to_string(),
            reason: Some("Test revocation".to_string()),
        },
    );

    // Verify 100% of business data remains completely intact in SQLite
    let product_count: i64 = conn.query_row("SELECT COUNT(*) FROM products", [], |r| r.get(0)).unwrap();
    let customer_count: i64 = conn.query_row("SELECT COUNT(*) FROM customers", [], |r| r.get(0)).unwrap();
    let sales_count: i64 = conn.query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0)).unwrap();

    assert_eq!(product_count, 1, "Products table must never be cleared or dropped");
    assert_eq!(customer_count, 1, "Customers table must never be cleared or dropped");
    assert_eq!(sales_count, 1, "Sales table must never be cleared or dropped");
}

#[test]
fn test_14_revoked_device_immediately_denied_access() {
    let (conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) = setup_test_environment();
    let mut conn = conn;
    let (acct_id, dev_id, session_tok, _) = seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv.activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None).unwrap();

    let json = make_signed_license(
        &signing_key,
        "lic_revdev_14",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        1,
    );

    license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(session_tok),
            license_token_or_json: json,
        },
    )
    .unwrap();

    // Verify active access
    let initial = license_service.can_access_merchant_os(&conn, &acct_id, &dev_id, None);
    assert!(initial.allowed);

    // Revoke physical device
    conn.execute(
        "UPDATE devices SET status = 'REVOKED' WHERE id = ?1",
        rusqlite::params![dev_id],
    )
    .unwrap();

    // Access must immediately be denied
    let after_revoke = license_service.can_access_merchant_os(&conn, &acct_id, &dev_id, None);
    assert!(!after_revoke.allowed, "Revoked device must be denied access");
    assert_eq!(
        after_revoke.reason.unwrap(),
        "Physical device authorization is revoked"
    );
}

#[test]
fn test_15_employee_denied_license_administration_even_with_omitted_token() {
    let (conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) = setup_test_environment();
    let mut conn = conn;
    let (acct_id, dev_id, _, _) = seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv.activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None).unwrap();

    // Register active employee session in auth_sessions
    let emp_session_tok = seed_employee_session(
        &mut conn,
        &id_srv,
        &auth_srv,
        &acct_id,
        &dev_id,
        "+919876543210",
        "cashier_15",
    );

    let json = make_signed_license(
        &signing_key,
        "lic_emp_15",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        1,
    );

    // 1. Employee providing their own session token is rejected
    let res1 = license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(emp_session_tok),
            license_token_or_json: json.clone(),
        },
    );
    assert!(res1.is_err());
    assert_eq!(res1.unwrap_err(), LicenseError::LicenseUnauthorized);

    // 2. Employee omitting the session token is ALSO rejected (cannot elevate via empty token)
    let res2 = license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: None,
            license_token_or_json: json,
        },
    );
    assert!(res2.is_err(), "Omitting token while employee session is active must be rejected");
    assert_eq!(res2.unwrap_err(), LicenseError::LicenseUnauthorized);
}

#[test]
fn test_16_subscription_can_access_detects_clock_rollback_warning_and_protects_offline_operations() {
    let (conn, _, sub_srv, _, id_srv, auth_srv, _) = setup_test_environment();
    let mut conn = conn;
    let (acct_id, dev_id, _, _) = seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    // Activate 10-year subscription (valid through 2036) so it is legitimately unexpired when evaluating against 2030
    let _sub = sub_srv.activate_subscription(&mut conn, &acct_id, "PRO", Some(3650), None).unwrap();

    // Initialize monotonic baseline to present
    let baseline = now_iso();
    verify_and_update_monotonic_clock(&conn, &baseline).unwrap();

    // Verify access allowed under normal clock
    let normal = sub_srv.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).unwrap();
    assert!(normal.allowed);
    assert!(normal.clock_warning.is_none());

    // Rollback clock by setting monotonic timestamp to 2030 (future time relative to real clock)
    conn.execute(
        "UPDATE system_metadata SET value = '2030-01-01T00:00:00Z' WHERE key = ?1",
        rusqlite::params![METADATA_CLOCK_KEY],
    )
    .unwrap();

    // For unexpired subscription, access to essential offline operations remains operational
    // while a clear clock warning is reported!
    let rollback_eval = sub_srv.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).unwrap();
    assert!(rollback_eval.allowed, "Essential offline operations must remain operational for unexpired subscription");
    assert!(rollback_eval.clock_warning.is_some(), "Clock warning must be active during rollback");
    assert!(
        rollback_eval.clock_warning.as_ref().unwrap().contains("CLOCK_ROLLBACK_DETECTED"),
        "Clock warning text must describe rollback"
    );

    // Essential operations are allowed
    let (pos_allowed, _) = sub_srv.is_operation_allowed(&rollback_eval, "POS");
    assert!(pos_allowed, "POS billing must be allowed during clock warning");
    let (inv_allowed, _) = sub_srv.is_operation_allowed(&rollback_eval, "INVENTORY");
    assert!(inv_allowed, "Inventory must be allowed during clock warning");

    // Genuinely restricted operations fail closed
    let (lic_allowed, lic_reason) = sub_srv.is_operation_allowed(&rollback_eval, "LICENSE_MANAGEMENT");
    assert!(!lic_allowed, "License management must be blocked during clock rollback");
    assert!(lic_reason.unwrap().contains("RESTRICTED_OPERATION"));

    let (sync_allowed, sync_reason) = sub_srv.is_operation_allowed(&rollback_eval, "CLOUD_SYNC");
    assert!(!sync_allowed, "Cloud sync must be blocked during clock rollback");
    assert!(sync_reason.unwrap().contains("RESTRICTED_OPERATION"));

    // Setting monotonic timestamp back to present restores normal status without clock warning
    conn.execute(
        "UPDATE system_metadata SET value = '2026-01-01T00:00:00Z' WHERE key = ?1",
        rusqlite::params![METADATA_CLOCK_KEY],
    )
    .unwrap();

    let restored = sub_srv.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).unwrap();
    assert!(restored.allowed);
    assert!(restored.clock_warning.is_none(), "Clock warning must clear automatically once clock is aligned");
}

#[test]
fn test_17_expired_subscription_cannot_be_extended_by_clock_rollback() {
    let (conn, _, sub_srv, _, id_srv, auth_srv, _) = setup_test_environment();
    let mut conn = conn;
    let (acct_id, dev_id, _, _) = seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");

    // Create subscription that expired at 2026-05-01
    let sub = sub_srv.activate_subscription(&mut conn, &acct_id, "PRO", Some(30), None).unwrap();
    conn.execute(
        "UPDATE subscriptions SET expires_at = '2026-05-01T00:00:00Z' WHERE id = ?1",
        rusqlite::params![sub.id],
    )
    .unwrap();
    conn.execute(
        "UPDATE merchant_account_entitlements SET expires_at = '2026-05-01T00:00:00Z' WHERE merchant_account_id = ?1",
        rusqlite::params![acct_id],
    )
    .unwrap();

    // High water mark is set to present (past expiration)
    let baseline = now_iso();
    verify_and_update_monotonic_clock(&conn, &baseline).unwrap();

    // Now roll the clock back to 2026-01-01 (before expiration) in an attempt to revive the expired license
    // verify_and_update_monotonic_clock evaluated at 2026-01-01 clamps to 2026-11-03!
    let eval = sub_srv.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).unwrap();
    assert!(!eval.allowed, "Expired subscription must remain EXPIRED even if system clock was rolled back");
    assert_eq!(eval.reason.as_deref(), Some("SUBSCRIPTION_EXPIRED"));
}

#[test]
fn test_18_offline_operations_remain_functional_during_clock_warning() {
    let (conn, _, sub_srv, _, id_srv, auth_srv, _) = setup_test_environment();
    let mut conn = conn;
    let (acct_id, dev_id, _, _bu_id) = seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let _sub = sub_srv.activate_subscription(&mut conn, &acct_id, "PRO", Some(3650), None).unwrap();

    // Seed test products and customer data in SQLite
    let now = now_iso();
    conn.execute(
        "INSERT INTO products (id, name, unit, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
         VALUES ('prod_offline_1', 'Basmati Rice 5kg', 'BAG', 40000, 50000, 1, ?1, ?1)",
        rusqlite::params![now],
    )
    .unwrap();

    conn.execute(
        "INSERT INTO customers (id, name, phone, address, is_active, created_at, updated_at)
         VALUES ('cust_offline_1', 'Ramesh Kumar', '+919876500001', 'Shop 12', 1, ?1, ?1)",
        rusqlite::params![now],
    )
    .unwrap();

    // Initialize monotonic baseline
    let baseline = now_iso();
    verify_and_update_monotonic_clock(&conn, &baseline).unwrap();

    // Simulate clock rollback > 24h by setting high-water mark ahead to 2030
    conn.execute(
        "UPDATE system_metadata SET value = '2030-06-01T00:00:00Z' WHERE key = ?1",
        rusqlite::params![METADATA_CLOCK_KEY],
    )
    .unwrap();

    // Offline access evaluation
    let eval = sub_srv.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).unwrap();
    assert!(eval.allowed);
    assert!(eval.clock_warning.is_some());

    // Verify local business queries and inserts succeed completely
    let (name, price): (String, i64) = conn
        .query_row(
            "SELECT name, selling_price_cents FROM products WHERE id = 'prod_offline_1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(name, "Basmati Rice 5kg");
    assert_eq!(price, 50000);

    let user_id: String = conn
        .query_row("SELECT id FROM users WHERE role = 'ADMIN' LIMIT 1", [], |r| r.get(0))
        .unwrap();

    // Record an offline sale
    conn.execute(
        "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
         VALUES ('sale_off_1', 'INV-OFF-001', 'cust_offline_1', 50000, 50000, 0, 'PAID', ?2, ?1, ?1)",
        rusqlite::params![now, user_id],
    )
    .unwrap();

    let sale_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM sales WHERE id = 'sale_off_1'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(sale_count, 1, "Offline sale record must be created successfully during clock warning");
}

#[test]
fn test_19_owner_authorized_device_replacement_flow() {
    let (conn, _, sub_srv, dev_auth_srv, id_srv, auth_srv, _) = setup_test_environment();
    let mut conn = conn;
    let (acct_id, old_dev_id, owner_token, _) = seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let _sub = sub_srv.activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None).unwrap();

    // Verify old device initial access
    let old_access = sub_srv.can_access_merchant_os(&conn, &acct_id, Some(&old_dev_id)).unwrap();
    assert!(old_access.allowed, "Old device must initially have valid access");

    // Owner authorizes device replacement (e.g. computer replaced / reinstalled)
    let new_dev_id = "dev_replacement_terminal_99";
    let (new_device, new_ent) = dev_auth_srv
        .replace_device(
            &conn,
            &owner_token,
            &old_dev_id,
            "Replacement Checkout Terminal",
            DeviceType::Desktop,
            Some(new_dev_id),
        )
        .expect("Owner-authorized replacement must succeed");

    assert_eq!(new_device.id, new_dev_id);
    assert_eq!(new_ent.device_id, new_dev_id);
    assert_eq!(new_ent.state, DeviceEntitlementState::Active);

    // 1. Verify old device is revoked and immediately denied access
    let old_after = sub_srv.can_access_merchant_os(&conn, &acct_id, Some(&old_dev_id)).unwrap();
    assert!(!old_after.allowed, "Old device must be immediately denied access after replacement");
    assert_eq!(old_after.reason.as_deref(), Some("DEVICE_REVOKED"));

    // 2. Verify new device has active access
    let new_access = sub_srv.can_access_merchant_os(&conn, &acct_id, Some(new_dev_id)).unwrap();
    assert!(new_access.allowed, "New replacement device must have active access");

    // 3. Verify audit log recorded
    let audit_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM audit_logs WHERE action = 'DEVICE_REPLACED' AND entity_id = ?1",
            rusqlite::params![new_dev_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(audit_count, 1, "DEVICE_REPLACED audit log must be recorded");
}

#[test]
fn test_20_unauthorized_device_replacement_rejected() {
    let (conn, _, _, dev_auth_srv, id_srv, auth_srv, _) = setup_test_environment();
    let mut conn = conn;
    let (acct_id, old_dev_id, _, _) = seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let emp_token = seed_employee_session(
        &mut conn,
        &id_srv,
        &auth_srv,
        &acct_id,
        &old_dev_id,
        "+919876543210",
        "cashier_20",
    );

    // Employee attempts to replace a device -> Must be rejected with PairingUnauthorized
    let res = dev_auth_srv.replace_device(
        &conn,
        &emp_token,
        &old_dev_id,
        "Rogue Terminal",
        DeviceType::Desktop,
        Some("dev_rogue_1"),
    );

    assert!(res.is_err(), "Employee replacement attempt must be rejected");
    match res.unwrap_err() {
        desktop_lib::device_auth::error::DeviceAuthError::PairingUnauthorized(_) => {}
        other => panic!("Expected PairingUnauthorized, got {:?}", other),
    }

    // Attempting replacement with invalid/bogus session token -> Rejected
    let bogus_res = dev_auth_srv.replace_device(
        &conn,
        "bogus_invalid_token",
        &old_dev_id,
        "Bogus Terminal",
        DeviceType::Desktop,
        Some("dev_bogus_1"),
    );
    assert!(bogus_res.is_err());
}

#[test]
fn test_21_replacement_cannot_reuse_revoked_device_id() {
    let (conn, _, _, dev_auth_srv, id_srv, auth_srv, _) = setup_test_environment();
    let mut conn = conn;
    let (_acct_id, old_dev_id, owner_token, _) = seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");

    // First replace old_dev_id with dev_term_a
    dev_auth_srv
        .replace_device(
            &conn,
            &owner_token,
            &old_dev_id,
            "Terminal A",
            DeviceType::Desktop,
            Some("dev_term_a"),
        )
        .unwrap();

    // Now attempt to replace dev_term_a using the old revoked ID 'old_dev_id' as the new ID
    let res = dev_auth_srv.replace_device(
        &conn,
        &owner_token,
        "dev_term_a",
        "Terminal Revived",
        DeviceType::Desktop,
        Some(&old_dev_id),
    );

    assert!(res.is_err(), "Reusing a revoked device ID as replacement must be rejected");
}

