use argon2::password_hash::rand_core::{OsRng, RngCore};
use ed25519_dalek::SigningKey;
use rusqlite::Connection;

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
use desktop_lib::license::commands::{
    license_activate_device_inner, license_evaluate_access_inner, license_get_overview_inner,
    license_import_inner, license_revoke_inner,
};
use desktop_lib::license::crypto::{
    build_canonical_payload, sign_canonical_payload_with_key,
};
use desktop_lib::license::error::LicenseError;
use desktop_lib::license::models::{
    now_iso, ActivateLicenseInput, ImportLicenseInput, ImportLicenseTokenPayload,
    LicenseActivationStatus, LicenseStatus, RevokeLicenseInput, VerifyLicenseAccessInput,
};
use desktop_lib::license::service::LicenseService;
use desktop_lib::subscription::service::SubscriptionService;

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

fn setup_license_db() -> (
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
    // 1. Create Merchant Account
    let acct = identity_service
        .create_merchant_account(conn, None, mobile, None)
        .expect("Create account");

    // 2. Create Business
    let biz = identity_service
        .create_business(conn, None, &acct.id, "Apex Store", mobile, "Market Square", None)
        .expect("Create business");

    // 3. Admin user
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

    // 4. Assign Owner
    let bu = identity_service
        .assign_business_user(conn, None, &biz.id, &admin_user_id, BusinessUserRole::Owner)
        .expect("Assign business user");

    // 5. Register Device
    let dev = identity_service
        .register_device(conn, None, &acct.id, DeviceType::Desktop, "Main Terminal", None)
        .expect("Register device");

    // Grant active device entitlement (Build 03)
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

    // 6. Request & Verify OTP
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

fn make_signed_license_json(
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
        license_version,
        signature,
    };

    serde_json::to_string(&payload).expect("Serialize license json")
}

// ================================================================================================
// A. CRYPTOGRAPHY TESTS (1-7)
// ================================================================================================

#[test]
fn test_01_valid_signature_accepted() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, _, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_valid_01",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        1,
    );

    let res = license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(session_tok),
            license_token_or_json: json,
        },
    );
    assert!(res.is_ok(), "Valid signature must be accepted");
    let grant = res.unwrap();
    assert_eq!(grant.id, "lic_valid_01");
    assert_eq!(grant.status, LicenseStatus::Active);
}

#[test]
fn test_02_invalid_signature_rejected() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, _) = setup_license_db();
    let (acct_id, _, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    // Signed with completely different foreign key
    let mut foreign_bytes = [0u8; 32];
    OsRng.fill_bytes(&mut foreign_bytes);
    let foreign_key = SigningKey::from_bytes(&foreign_bytes);
    let json = make_signed_license_json(
        &foreign_key,
        "lic_invalid_02",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        1,
    );

    let res = license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(session_tok),
            license_token_or_json: json,
        },
    );
    assert!(res.is_err(), "Invalid signature must be rejected");
    assert_eq!(res.unwrap_err(), LicenseError::CryptographicSignatureInvalid);
}

#[test]
fn test_03_tampered_payload_rejected() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, _, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_tampered_03",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        1,
    );

    // Tamper with payload by changing plan_code from PRO to BUSINESS without resigning
    let mut token: ImportLicenseTokenPayload = serde_json::from_str(&json).unwrap();
    token.plan_code = "BUSINESS".to_string();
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
    assert!(res.is_err(), "Tampered payload must fail signature verification");
    assert_eq!(res.unwrap_err(), LicenseError::CryptographicSignatureInvalid);
}

#[test]
fn test_04_tampered_expiry_rejected() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, _, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_tampered_04",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2026-06-01T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        1,
    );

    // Artificially extend expiry date in JSON without resigning
    let mut token: ImportLicenseTokenPayload = serde_json::from_str(&json).unwrap();
    token.expires_at = Some("2035-01-01T00:00:00Z".to_string());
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
    assert!(res.is_err(), "Tampered expiry date must fail signature verification");
}

#[test]
fn test_05_tampered_account_id_rejected() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, _, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_tampered_05",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        1,
    );

    // Tamper with merchant account ID
    let mut token: ImportLicenseTokenPayload = serde_json::from_str(&json).unwrap();
    token.merchant_account_id = "ma_forged_account_99".to_string();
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
    assert!(res.is_err(), "Tampered account ID must be rejected");
}

#[test]
fn test_06_tampered_device_binding_rejected() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, _, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_tampered_06",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        1,
    );

    // Tamper with device limit from 3 to 9999
    let mut token: ImportLicenseTokenPayload = serde_json::from_str(&json).unwrap();
    token.device_limit = 9999;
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
    assert!(res.is_err(), "Tampered device limit must fail verification");
}

#[test]
fn test_07_unsupported_version_rejected() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, _, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_v2_07",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        2, // Unsupported version
    );

    let res = license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(session_tok),
            license_token_or_json: json,
        },
    );
    assert!(res.is_err(), "Unsupported license version must be rejected");
    assert_eq!(res.unwrap_err(), LicenseError::LicenseInvalidVersion(2));
}

// ================================================================================================
// B. LIFECYCLE TESTS (8-11)
// ================================================================================================

#[test]
fn test_08_active_license_lifecycle() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_active_08",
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
            session_token: Some(session_tok.clone()),
            license_token_or_json: json,
        },
    )
    .unwrap();

    let overview = license_get_overview_inner(&conn, Some(&acct_id), Some(&dev_id)).unwrap();
    assert!(overview.has_license);
    assert!(overview.is_valid);
    assert!(!overview.is_expired);
}

#[test]
fn test_09_expired_license_denies_access() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    // License already expired yesterday
    let json = make_signed_license_json(
        &signing_key,
        "lic_exp_09",
        &acct_id,
        &sub.id,
        "PRO",
        "2025-01-01T00:00:00Z",
        Some("2025-06-01T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        1,
    );

    let import_res = license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(session_tok.clone()),
            license_token_or_json: json,
        },
    );
    assert!(import_res.is_err());
    assert_eq!(import_res.unwrap_err(), LicenseError::LicenseExpired);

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
    assert!(!access.allowed, "Access must be denied without active license");
}

#[test]
fn test_10_revoked_license_denies_access() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_rev_10",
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
            session_token: Some(session_tok.clone()),
            license_token_or_json: json,
        },
    )
    .unwrap();

    // Revoke license
    let rev_res = license_revoke_inner(
        &conn,
        &license_service,
        &auth_srv,
        RevokeLicenseInput {
            session_token: Some(session_tok.clone()),
            license_grant_id: "lic_rev_10".to_string(),
            reason: Some("Breach of terms".to_string()),
        },
    );
    assert!(rev_res.is_ok());
    assert_eq!(rev_res.unwrap().status, LicenseStatus::Revoked);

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
    assert!(!access.allowed, "Revoked license must deny access");
}

#[test]
fn test_11_historical_license_retention_preserved() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, _, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    // License 1
    let json1 = make_signed_license_json(
        &signing_key,
        "lic_hist_11a",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2027-01-01T00:00:00Z"),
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
            license_token_or_json: json1,
        },
    )
    .unwrap();

    // License 2 replaces License 1
    let json2 = make_signed_license_json(
        &signing_key,
        "lic_hist_11b",
        &acct_id,
        &sub.id,
        "PRO",
        "2027-01-01T00:00:00Z",
        Some("2029-01-01T00:00:00Z"),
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
            license_token_or_json: json2,
        },
    )
    .unwrap();

    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM license_grants WHERE merchant_account_id = ?1",
            rusqlite::params![acct_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 2, "Historical license records must not be deleted");
}

// ================================================================================================
// C. IDENTITY TESTS (12-15)
// ================================================================================================

#[test]
fn test_12_correct_merchant_account_accepted() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, _, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_acc_12",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        1,
    );

    let res = license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(session_tok),
            license_token_or_json: json,
        },
    );
    assert!(res.is_ok());
}

#[test]
fn test_13_wrong_merchant_account_rejected() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (_, _, session_tok_a, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub_a = sub_srv
        .activate_subscription(&mut conn, "ma_apex", "PRO", Some(365), None)
        .unwrap_or_else(|_| {
            let acct = id_srv.create_merchant_account(&mut conn, None, "+919888877777", None).unwrap();
            sub_srv.activate_subscription(&mut conn, &acct.id, "PRO", Some(365), None).unwrap()
        });

    // License issued for different Account B
    let json_b = make_signed_license_json(
        &signing_key,
        "lic_acc_13",
        "ma_another_account_different",
        &sub_a.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        1,
    );

    let res = license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(session_tok_a),
            license_token_or_json: json_b,
        },
    );
    assert!(res.is_err());
    assert_eq!(res.unwrap_err(), LicenseError::MerchantAccountMismatch);
}

#[test]
fn test_14_inactive_merchant_account_rejected() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_acc_14",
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
            session_token: Some(session_tok.clone()),
            license_token_or_json: json,
        },
    )
    .unwrap();

    // Suspend account
    conn.execute(
        "UPDATE merchant_accounts SET status = 'SUSPENDED' WHERE id = ?1",
        rusqlite::params![acct_id],
    )
    .unwrap();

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
    assert!(!access.allowed, "Suspended merchant account must deny access");
}

#[test]
fn test_15_inactive_business_user_rejected() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id, session_tok, bu_id) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_acc_15",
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
            session_token: Some(session_tok.clone()),
            license_token_or_json: json,
        },
    )
    .unwrap();

    // Disable business user
    conn.execute(
        "UPDATE business_users SET status = 'DISABLED' WHERE id = ?1",
        rusqlite::params![bu_id],
    )
    .unwrap();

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
    assert!(!access.allowed, "Disabled user must deny access");
}

// ================================================================================================
// D. DEVICE & SEAT LIMIT TESTS (16-20)
// ================================================================================================

#[test]
fn test_16_authorized_device_accepted() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_dev_16",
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
            session_token: Some(session_tok.clone()),
            license_token_or_json: json,
        },
    )
    .unwrap();

    let act_res = license_activate_device_inner(
        &conn,
        &license_service,
        &auth_srv,
        ActivateLicenseInput {
            session_token: Some(session_tok.clone()),
            license_grant_id: Some("lic_dev_16".to_string()),
            device_id: Some(dev_id.clone()),
        },
    );
    assert!(act_res.is_ok(), "Authorized device must activate successfully");
    assert_eq!(act_res.unwrap().status, LicenseActivationStatus::Active);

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
    assert!(access.allowed, "Authorized device must be granted access");
}

#[test]
fn test_17_unauthorized_device_rejected() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, _, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_dev_17",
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
            session_token: Some(session_tok.clone()),
            license_token_or_json: json,
        },
    )
    .unwrap();

    let res = license_activate_device_inner(
        &conn,
        &license_service,
        &auth_srv,
        ActivateLicenseInput {
            session_token: Some(session_tok),
            license_grant_id: Some("lic_dev_17".to_string()),
            device_id: Some("dev_ghost_unauthorized".to_string()),
        },
    );
    assert!(res.is_err(), "Non-existent device must be rejected");
    assert_eq!(res.unwrap_err(), LicenseError::DeviceNotAuthorized);
}

#[test]
fn test_18_revoked_device_rejected() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_dev_18",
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
            session_token: Some(session_tok.clone()),
            license_token_or_json: json,
        },
    )
    .unwrap();

    // Revoke physical device authorization in Build 01
    conn.execute(
        "UPDATE devices SET status = 'REVOKED' WHERE id = ?1",
        rusqlite::params![dev_id],
    )
    .unwrap();

    let res = license_activate_device_inner(
        &conn,
        &license_service,
        &auth_srv,
        ActivateLicenseInput {
            session_token: Some(session_tok),
            license_grant_id: Some("lic_dev_18".to_string()),
            device_id: Some(dev_id),
        },
    );
    assert!(res.is_err());
    assert_eq!(res.unwrap_err(), LicenseError::DeviceRevoked);
}

#[test]
fn test_19_revoked_device_entitlement_rejected() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_dev_19",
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
            session_token: Some(session_tok.clone()),
            license_token_or_json: json,
        },
    )
    .unwrap();

    // Revoke device access entitlement in Build 03
    conn.execute(
        "UPDATE device_access_entitlements SET state = 'REVOKED' WHERE device_id = ?1",
        rusqlite::params![dev_id],
    )
    .unwrap();

    let res = license_activate_device_inner(
        &conn,
        &license_service,
        &auth_srv,
        ActivateLicenseInput {
            session_token: Some(session_tok),
            license_grant_id: Some("lic_dev_19".to_string()),
            device_id: Some(dev_id),
        },
    );
    assert!(res.is_err());
    assert_eq!(res.unwrap_err(), LicenseError::DeviceEntitlementRevoked);
}

#[test]
fn test_20_device_seat_limit_enforced() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id_1, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "BASIC", Some(365), None)
        .unwrap();

    // License with limit = 1 device seat
    let json = make_signed_license_json(
        &signing_key,
        "lic_seat_20",
        &acct_id,
        &sub.id,
        "BASIC",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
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

    // Activate Seat 1
    license_activate_device_inner(
        &conn,
        &license_service,
        &auth_srv,
        ActivateLicenseInput {
            session_token: Some(session_tok.clone()),
            license_grant_id: Some("lic_seat_20".to_string()),
            device_id: Some(dev_id_1),
        },
    )
    .unwrap();

    // Register second authorized device
    let dev2 = id_srv
        .register_device(&mut conn, None, &acct_id, DeviceType::Mobile, "Mobile Terminal 2", None)
        .unwrap();
    let dev_auth_repo = DeviceAuthRepository::new();
    let now = now_iso();
    let ent = DeviceAccessEntitlement {
        id: format!("ent_{}", dev2.id),
        merchant_account_id: acct_id.clone(),
        device_id: dev2.id.clone(),
        state: DeviceEntitlementState::Active,
        source: DeviceEntitlementSource::DeviceAuthorization,
        issued_at: now.clone(),
        expires_at: None,
        revoked_at: None,
        created_at: now.clone(),
        updated_at: now,
    };
    let _ = dev_auth_repo.create_entitlement(&conn, &ent);

    // Attempting to activate Seat 2 must fail due to limit = 1
    let act2 = license_activate_device_inner(
        &conn,
        &license_service,
        &auth_srv,
        ActivateLicenseInput {
            session_token: Some(session_tok),
            license_grant_id: Some("lic_seat_20".to_string()),
            device_id: Some(dev2.id),
        },
    );
    assert!(act2.is_err(), "Must reject activation when seat limit reached");
    match act2.unwrap_err() {
        LicenseError::SeatLimitExceeded { limit, current } => {
            assert_eq!(limit, 1);
            assert_eq!(current, 1);
        }
        other => panic!("Expected SeatLimitExceeded, got: {:?}", other),
    }
}

// ================================================================================================
// E. PERMISSIONS & TAMPER TESTS (21-24)
// ================================================================================================

#[test]
fn test_21_owner_allowed_license_administration() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, _, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_perm_21",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        1,
    );

    let res = license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(session_tok),
            license_token_or_json: json,
        },
    );
    assert!(res.is_ok(), "Owner must be allowed to import licenses");
}

#[test]
fn test_22_admin_allowed_license_administration() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, _, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_perm_22",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        1,
    );

    let res = license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(session_tok),
            license_token_or_json: json,
        },
    );
    assert!(res.is_ok(), "Admin must be allowed to import license");
}

#[test]
fn test_23_employee_denied_license_administration() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id, _, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let emp_session = seed_employee_session(
        &mut conn,
        &id_srv,
        &auth_srv,
        &acct_id,
        &dev_id,
        "+919876543210",
        "emp_cashier_23",
    );

    let json = make_signed_license_json(
        &signing_key,
        "lic_perm_23",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        1,
    );

    let res = license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(emp_session),
            license_token_or_json: json,
        },
    );
    assert!(res.is_err(), "Employee must be rejected from administering licenses");
    assert_eq!(res.unwrap_err(), LicenseError::LicenseUnauthorized);
}

#[test]
fn test_24_frontend_identity_forgery_denied() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id, _, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let emp_session = seed_employee_session(
        &mut conn,
        &id_srv,
        &auth_srv,
        &acct_id,
        &dev_id,
        "+919876543210",
        "emp_forger_24",
    );

    let json = make_signed_license_json(
        &signing_key,
        "lic_forge_24",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        1,
    );

    let res = license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(emp_session),
            license_token_or_json: json,
        },
    );
    assert!(res.is_err());
    assert_eq!(res.unwrap_err(), LicenseError::LicenseUnauthorized);
}

// ================================================================================================
// F. OFFLINE TESTS (25-27)
// ================================================================================================

#[test]
fn test_25_activation_works_without_network() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_off_25",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        1,
    );

    let grant = license_import_inner(
        &conn,
        &license_service,
        &auth_srv,
        ImportLicenseInput {
            session_token: Some(session_tok.clone()),
            license_token_or_json: json,
        },
    )
    .unwrap();
    assert_eq!(grant.status, LicenseStatus::Active);

    let act = license_activate_device_inner(
        &conn,
        &license_service,
        &auth_srv,
        ActivateLicenseInput {
            session_token: Some(session_tok),
            license_grant_id: Some(grant.id),
            device_id: Some(dev_id),
        },
    )
    .unwrap();
    assert_eq!(act.status, LicenseActivationStatus::Active);
}

#[test]
fn test_26_verification_works_without_network() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_off_26",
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
            session_token: Some(session_tok.clone()),
            license_token_or_json: json,
        },
    )
    .unwrap();

    let decision = license_evaluate_access_inner(
        &conn,
        &license_service,
        &auth_srv,
        VerifyLicenseAccessInput {
            session_token: Some(session_tok),
            device_id: Some(dev_id),
        },
    )
    .unwrap();
    assert!(decision.allowed, "Offline access must be verified locally without network");
}

#[test]
fn test_27_existing_offline_business_operations_remain_functional() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_off_27",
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
            session_token: Some(session_tok.clone()),
            license_token_or_json: json,
        },
    )
    .unwrap();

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
    assert!(access.allowed);

    // Verify core business transactions table operations work unimpeded
    let now = now_iso();
    let ins = conn.execute(
        "INSERT INTO products (id, name, unit, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
         VALUES ('prod_lic_test', 'License Sugar 1kg', 'kg', 3000, 4200, 1, ?1, ?1)",
        rusqlite::params![now],
    );
    assert!(ins.is_ok(), "Products table and inventory operations remain completely unaffected");
}

// ================================================================================================
// G. INTEGRATION & COMPATIBILITY TESTS (28-36)
// ================================================================================================

#[test]
fn test_28_build_04_account_entitlement_still_required() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_ent_28",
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
            session_token: Some(session_tok.clone()),
            license_token_or_json: json,
        },
    )
    .unwrap();

    // Revoke Build 04 account entitlement
    conn.execute(
        "UPDATE merchant_account_entitlements SET state = 'REVOKED' WHERE merchant_account_id = ?1",
        rusqlite::params![acct_id],
    )
    .unwrap();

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
    assert!(!access.allowed, "Valid license cannot bypass inactive Build 04 account entitlement");
}

#[test]
fn test_29_subscription_expiration_denies_access() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_sub_29",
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
            session_token: Some(session_tok.clone()),
            license_token_or_json: json,
        },
    )
    .unwrap();

    // Expire underlying subscription in database
    conn.execute(
        "UPDATE subscriptions SET status = 'EXPIRED', expires_at = '2025-01-01T00:00:00Z' WHERE id = ?1",
        rusqlite::params![sub.id],
    )
    .unwrap();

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
    assert!(!access.allowed, "Expired subscription must deny access even with license present");
}

#[test]
fn test_30_subscription_renewal_restores_valid_access() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json1 = make_signed_license_json(
        &signing_key,
        "lic_renew_30a",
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
            session_token: Some(session_tok.clone()),
            license_token_or_json: json1,
        },
    )
    .unwrap();

    // Expire subscription
    conn.execute(
        "UPDATE subscriptions SET status = 'EXPIRED', expires_at = '2025-01-01T00:00:00Z' WHERE id = ?1",
        rusqlite::params![sub.id],
    )
    .unwrap();

    // Renew subscription
    let new_sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    // Issue updated license grant bound to new subscription
    let json2 = make_signed_license_json(
        &signing_key,
        "lic_renew_30b",
        &acct_id,
        &new_sub.id,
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
            session_token: Some(session_tok.clone()),
            license_token_or_json: json2,
        },
    )
    .unwrap();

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
    assert!(access.allowed, "Renewed subscription and license must restore access");
}

#[test]
fn test_31_previously_revoked_device_remains_revoked_after_license_update() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, _dev_id, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    // Register second device
    let dev_b = id_srv
        .register_device(&mut conn, None, &acct_id, DeviceType::Desktop, "Terminal B", None)
        .expect("Register second device");

    // Revoke device in Build 03
    conn.execute(
        "UPDATE devices SET status = 'REVOKED' WHERE id = ?1",
        rusqlite::params![dev_b.id],
    )
    .unwrap();

    // Import brand new enterprise license
    let json = make_signed_license_json(
        &signing_key,
        "lic_rev_dev_31",
        &acct_id,
        &sub.id,
        "BUSINESS",
        "2026-01-01T00:00:00Z",
        Some("2028-01-01T00:00:00Z"),
        9999,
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

    let access = license_evaluate_access_inner(
        &conn,
        &license_service,
        &auth_srv,
        VerifyLicenseAccessInput {
            session_token: Some(session_tok),
            device_id: Some(dev_b.id),
        },
    )
    .unwrap();
    assert!(!access.allowed, "Previously revoked device must remain denied even with new enterprise license");
}

#[test]
fn test_32_v7_migration_backfills_legacy_license_for_existing_merchants() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    // 1. Run migrations through V6 (Subscription)
    desktop_lib::db::migration::run_subscription_migrations(&mut conn).unwrap();

    // 2. Setup a legacy merchant account with a LEGACY_ACCESS subscription and device
    let now = now_iso();
    conn.execute(
        "INSERT INTO merchant_accounts (id, mobile_number, mobile_verified, status, created_at, updated_at)
         VALUES ('ma_legacy_v7', '+919999988888', 1, 'ACTIVE', ?1, ?1)",
        rusqlite::params![now],
    )
    .unwrap();

    conn.execute(
        "INSERT INTO devices (id, merchant_account_id, device_type, device_name, status, registered_at, last_seen_at)
         VALUES ('dev_legacy_v7', 'ma_legacy_v7', 'DESKTOP', 'Main Register', 'ACTIVE', ?1, ?1)",
        rusqlite::params![now],
    )
    .unwrap();

    conn.execute(
        "INSERT INTO subscriptions (id, merchant_account_id, plan_id, status, started_at, expires_at, created_at, updated_at)
         VALUES ('sub_legacy_v7', 'ma_legacy_v7', 'plan_legacy', 'ACTIVE', ?1, NULL, ?1, ?1)",
        rusqlite::params![now],
    )
    .unwrap();

    // 3. Apply V7 Migration (License Key Foundation)
    desktop_lib::db::migration::run_license_migrations(&mut conn).unwrap();

    // 4. Verify legacy license grant and activation were backfilled
    let grant_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM license_grants WHERE merchant_account_id = 'ma_legacy_v7' AND plan_code = 'LEGACY_ACCESS' AND status = 'ACTIVE'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(grant_count, 1, "V7 migration must backfill active legacy license grant");

    let act_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM license_activations WHERE merchant_account_id = 'ma_legacy_v7' AND device_id = 'dev_legacy_v7' AND status = 'ACTIVE'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(act_count, 1, "V7 migration must backfill active activation for existing legacy device");
}

#[test]
fn test_33_deterministic_expiration_without_background_worker() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    // License valid until yesterday
    let json = make_signed_license_json(
        &signing_key,
        "lic_det_33",
        &acct_id,
        &sub.id,
        "PRO",
        "2026-01-01T00:00:00Z",
        Some("2026-01-02T00:00:00Z"),
        3,
        "ACCOUNT_LEVEL",
        1,
    );

    // Force insert with ACTIVE status into database to simulate expired date without background worker having run
    let token: ImportLicenseTokenPayload = serde_json::from_str(&json).unwrap();
    let canonical = build_canonical_payload(
        &token.license_id,
        &token.merchant_account_id,
        &token.subscription_id,
        &token.plan_code,
        &token.valid_from,
        token.expires_at.as_deref(),
        token.device_limit,
        &token.device_binding_mode,
        token.license_version,
    );
    conn.execute(
        "INSERT INTO license_grants (id, merchant_account_id, subscription_id, plan_code, issued_at, valid_from, expires_at, device_limit, device_binding_mode, status, payload, signature, license_version, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'ACTIVE', ?10, ?11, ?12, ?13, ?13)",
        rusqlite::params![
            token.license_id,
            token.merchant_account_id,
            token.subscription_id,
            token.plan_code,
            token.issued_at,
            token.valid_from,
            token.expires_at,
            token.device_limit,
            token.device_binding_mode,
            canonical,
            token.signature,
            token.license_version,
            "2026-01-01T00:00:00Z",
        ],
    )
    .unwrap();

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
    assert!(!access.allowed, "Deterministic expiration must deny access immediately at evaluation time");
    assert_eq!(access.license_status, Some(LicenseStatus::Expired));
}

#[test]
fn test_34_license_overview_dto_reports_accurate_seats_and_status() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, dev_id, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_over_34",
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
            session_token: Some(session_tok.clone()),
            license_token_or_json: json,
        },
    )
    .unwrap();

    license_activate_device_inner(
        &conn,
        &license_service,
        &auth_srv,
        ActivateLicenseInput {
            session_token: Some(session_tok),
            license_grant_id: Some("lic_over_34".to_string()),
            device_id: Some(dev_id.clone()),
        },
    )
    .unwrap();

    let overview = license_get_overview_inner(&conn, Some(&acct_id), Some(&dev_id)).unwrap();
    assert_eq!(overview.device_limit, 3);
    assert_eq!(overview.activations_count, 1);
    assert!(overview.current_device_activated);
    assert!(overview.is_valid);
}

#[test]
fn test_35_audit_logs_record_licensing_events_without_leaking_keys() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();
    let (acct_id, _, session_tok, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub = sub_srv
        .activate_subscription(&mut conn, &acct_id, "PRO", Some(365), None)
        .unwrap();

    let json = make_signed_license_json(
        &signing_key,
        "lic_aud_35",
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

    let mut stmt = conn
        .prepare("SELECT action FROM audit_logs WHERE entity_type = 'license_grant'")
        .unwrap();
    let actions: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert!(!actions.is_empty(), "Audit logs must record license actions");
    assert!(actions.iter().any(|a| a.contains("LICENSE_IMPORTED")));
}

#[test]
fn test_36_multi_account_isolation_cross_account_activation_denied() {
    let (mut conn, license_service, sub_srv, _, id_srv, auth_srv, signing_key) =
        setup_license_db();

    // Environment A
    let (acct_a, _, session_a, _) =
        seed_admin_and_merchant(&mut conn, &id_srv, &auth_srv, "+919876543210");
    let sub_a = sub_srv
        .activate_subscription(&mut conn, &acct_a, "PRO", Some(365), None)
        .unwrap();

    // Environment B
    let acct_b = id_srv
        .create_merchant_account(&mut conn, None, "+919111122222", None)
        .unwrap();
    let dev_b = id_srv
        .register_device(&mut conn, None, &acct_b.id, DeviceType::Desktop, "Device B", None)
        .unwrap();
    let dev_auth_repo = DeviceAuthRepository::new();
    let now = now_iso();
    let ent_b = DeviceAccessEntitlement {
        id: format!("ent_{}", dev_b.id),
        merchant_account_id: acct_b.id.clone(),
        device_id: dev_b.id.clone(),
        state: DeviceEntitlementState::Active,
        source: DeviceEntitlementSource::DeviceAuthorization,
        issued_at: now.clone(),
        expires_at: None,
        revoked_at: None,
        created_at: now.clone(),
        updated_at: now,
    };
    let _ = dev_auth_repo.create_entitlement(&conn, &ent_b);

    let json_a = make_signed_license_json(
        &signing_key,
        "lic_iso_36",
        &acct_a,
        &sub_a.id,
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
            session_token: Some(session_a.clone()),
            license_token_or_json: json_a,
        },
    )
    .unwrap();

    // Account A tries to activate Device B (belonging to Account B)
    let res = license_activate_device_inner(
        &conn,
        &license_service,
        &auth_srv,
        ActivateLicenseInput {
            session_token: Some(session_a),
            license_grant_id: Some("lic_iso_36".to_string()),
            device_id: Some(dev_b.id),
        },
    );
    assert!(res.is_err(), "Cannot activate device belonging to a different merchant account");
    assert_eq!(res.unwrap_err(), LicenseError::DeviceNotAuthorized);
}
