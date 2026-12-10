use rusqlite::Connection;

use desktop_lib::auth::authorization::AuthorizationService;
use desktop_lib::auth::identity::Role;
use desktop_lib::auth::service::AuthService;
use desktop_lib::auth_session::commands::{
    auth_get_session_context_inner, auth_request_otp_inner, auth_revoke_session_inner,
    auth_validate_session_inner, auth_verify_otp_inner, OtpRequestInput, RevokeSessionInput,
    ValidateSessionInput, VerifyOtpInput,
};
use desktop_lib::auth_session::error::AuthSessionError;
use desktop_lib::auth_session::models::{
    generate_otp_code, hash_otp, verify_otp_hash, AuthConfig, SessionStatus,
};
use desktop_lib::auth_session::service::AuthSessionService;
use desktop_lib::commands::AuthSession;
use desktop_lib::db::migration::{run_auth_session_migrations, run_identity_migrations, run_migrations};
use desktop_lib::db::DatabaseManager;
use desktop_lib::identity::models::{
    AccountStatus, BusinessUserRole, BusinessUserStatus, DeviceStatus, DeviceType,
};
use desktop_lib::identity::service::IdentityService;

// ================================================================================================
// TEST FIXTURES & HELPERS
// ================================================================================================

fn setup_auth_db() -> (Connection, AuthSessionService, IdentityService) {
    let mut conn = Connection::open_in_memory().expect("Open in-memory DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    let identity_service = IdentityService::new();
    let auth_config = AuthConfig {
        otp_expiry_seconds: 300,
        otp_max_attempts: 3,
        otp_cooldown_seconds: 60,
        session_expiry_seconds: 86_400,
        is_test_mode: true,
    };
    let auth_service = AuthSessionService::with_config(auth_config);
    auth_service.ensure_schema(&mut conn).expect("Schema migration failed");

    (conn, auth_service, identity_service)
}

fn seed_v1_users(conn: &mut Connection) -> (String, String) {
    let admin = AuthService::create_initial_admin(
        conn,
        "v1_admin",
        "AdminSecret123!",
        "AdminSecret123!",
        "Security Question?",
        "SecretAnswer",
    )
    .expect("Failed to create admin");

    let emp = AuthService::create_employee(conn, &admin, "v1_cashier", "CashierPass123!")
        .expect("Failed to create cashier employee");

    (admin.user_id().to_string(), emp)
}

// ================================================================================================
// 1. OTP GENERATION & CRYPTOGRAPHIC UNPREDICTABILITY TESTS
// ================================================================================================

#[test]
fn test_01_otp_generation_and_request_flow() {
    let (conn, auth_service, _id_service) = setup_auth_db();

    let req = auth_service
        .request_otp(&conn, "+91 98765 43210", None, None)
        .expect("OTP request should succeed");

    assert!(!req.challenge_id.is_empty(), "Challenge ID must not be empty");
    assert!(req.challenge_id.starts_with("otp_"), "Challenge ID must start with 'otp_'");
    assert_eq!(req.mobile_number, "+919876543210", "Mobile number must be normalized E.164");
    assert_eq!(req.cooldown_seconds, 60);
    assert!(req.test_otp.is_some(), "test_otp must be populated in test mode");

    let code = req.test_otp.unwrap();
    assert_eq!(code.len(), 6, "OTP code must be 6 digits");
    let val: u32 = code.parse().expect("OTP must be numeric");
    assert!((100_000..=999_999).contains(&val), "OTP must be between 100000 and 999999");
}

#[test]
fn test_02_otp_cryptographic_unpredictability_and_hashing() {
    // Generate 50 OTP codes and ensure randomness and uniform range
    let mut codes = std::collections::HashSet::new();
    for _ in 0..50 {
        let code = generate_otp_code();
        assert_eq!(code.len(), 6);
        let val: u32 = code.parse().unwrap();
        assert!((100_000..=999_999).contains(&val));
        codes.insert(code);
    }
    assert!(codes.len() > 40, "Cryptographic OTP codes must be unpredictable and diverse");

    // Test hash verification
    let salt = "random_salt_123";
    let challenge_id = "otp_challenge_abc";
    let otp = "123456";
    let hash = hash_otp(salt, challenge_id, otp);

    assert!(verify_otp_hash(salt, challenge_id, "123456", &hash), "Valid OTP must verify against hash");
    assert!(!verify_otp_hash(salt, challenge_id, "123457", &hash), "Invalid OTP must fail verification");
    assert!(!verify_otp_hash("wrong_salt", challenge_id, "123456", &hash), "Mismatched salt must fail verification");
}

#[test]
fn test_03_otp_normalization_and_invalid_mobile_rejection() {
    let (conn, auth_service, _id_service) = setup_auth_db();

    // Valid formats normalize to E.164
    let valid_inputs = vec![
        ("+91 98765-43210", "+919876543210"),
        ("9876543210", "+919876543210"),
        ("09876543210", "+919876543210"),
        ("+1 (555) 123-4567", "+15551234567"),
    ];

    for (input, expected) in valid_inputs {
        let config = AuthConfig {
            otp_cooldown_seconds: 0, // Disable cooldown for loop testing
            is_test_mode: true,
            ..Default::default()
        };
        let custom_service = AuthSessionService::with_config(config);
        let res = custom_service.request_otp(&conn, input, None, None).expect("Should succeed");
        assert_eq!(res.mobile_number, expected);
    }

    // Invalid formats rejected
    let invalid_inputs = vec!["", "12345", "abcdef", "+0000", "+9198765"];
    for invalid in invalid_inputs {
        let err = auth_service.request_otp(&conn, invalid, None, None);
        assert!(matches!(err, Err(AuthSessionError::InvalidMobileNumber(_))));
    }
}

// ================================================================================================
// 2. OTP LIFECYCLE & SECURITY CONSTRAINTS TESTS
// ================================================================================================

#[test]
fn test_04_otp_expiration_behavior() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    let config = AuthConfig {
        otp_expiry_seconds: -1, // Expired immediately
        otp_cooldown_seconds: 0,
        is_test_mode: true,
        ..Default::default()
    };
    let auth_service = AuthSessionService::with_config(config);
    auth_service.ensure_schema(&mut conn).unwrap();

    let id_service = IdentityService::new();
    let acct = id_service.create_merchant_account(&conn, None, "+919876500001", None).unwrap();
    let dev = id_service.register_device(&conn, None, &acct.id, DeviceType::Desktop, "Desk 1", None).unwrap();

    let req = auth_service.request_otp(&conn, "+919876500001", None, None).unwrap();
    let otp = req.test_otp.unwrap();

    let verify_res = auth_service.verify_otp(&conn, "+919876500001", &otp, &dev.id, None);
    assert_eq!(verify_res.unwrap_err(), AuthSessionError::OtpExpired);
}

#[test]
fn test_05_otp_invalidation_when_new_otp_requested() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    let config = AuthConfig {
        otp_expiry_seconds: 300,
        otp_cooldown_seconds: 0, // No cooldown to test consecutive requests
        is_test_mode: true,
        ..Default::default()
    };
    let auth_service = AuthSessionService::with_config(config);
    auth_service.ensure_schema(&mut conn).unwrap();

    let id_service = IdentityService::new();
    let acct = id_service.create_merchant_account(&conn, None, "+919876500002", None).unwrap();
    let dev = id_service.register_device(&conn, None, &acct.id, DeviceType::Desktop, "Desk 1", None).unwrap();

    // 1. First OTP requested
    let req1 = auth_service.request_otp(&conn, "+919876500002", None, None).unwrap();
    let otp1 = req1.test_otp.unwrap();

    // 2. Second OTP requested (invalidates first)
    let req2 = auth_service.request_otp(&conn, "+919876500002", None, None).unwrap();
    let otp2 = req2.test_otp.unwrap();

    // 3. First OTP must fail because challenge was marked INVALIDATED
    let res1 = auth_service.verify_otp(&conn, "+919876500002", &otp1, &dev.id, None);
    assert_eq!(res1.unwrap_err(), AuthSessionError::InvalidOtp { remaining_attempts: 2 });

    // 4. Second OTP succeeds
    let res2 = auth_service.verify_otp(&conn, "+919876500002", &otp2, &dev.id, None);
    assert!(res2.is_ok(), "Second OTP must verify successfully");
}

#[test]
fn test_06_otp_attempt_limits_and_exhaustion() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    let config = AuthConfig {
        otp_expiry_seconds: 300,
        otp_max_attempts: 3,
        otp_cooldown_seconds: 0,
        is_test_mode: true,
        ..Default::default()
    };
    let auth_service = AuthSessionService::with_config(config);
    auth_service.ensure_schema(&mut conn).unwrap();

    let id_service = IdentityService::new();
    let acct = id_service.create_merchant_account(&conn, None, "+919876500003", None).unwrap();
    let dev = id_service.register_device(&conn, None, &acct.id, DeviceType::Desktop, "Desk 1", None).unwrap();

    let _req = auth_service.request_otp(&conn, "+919876500003", None, None).unwrap();

    // Attempt 1: wrong OTP
    let res1 = auth_service.verify_otp(&conn, "+919876500003", "000000", &dev.id, None);
    assert_eq!(res1.unwrap_err(), AuthSessionError::InvalidOtp { remaining_attempts: 2 });

    // Attempt 2: wrong OTP
    let res2 = auth_service.verify_otp(&conn, "+919876500003", "000001", &dev.id, None);
    assert_eq!(res2.unwrap_err(), AuthSessionError::InvalidOtp { remaining_attempts: 1 });

    // Attempt 3: wrong OTP -> max attempts exceeded
    let res3 = auth_service.verify_otp(&conn, "+919876500003", "000002", &dev.id, None);
    assert_eq!(res3.unwrap_err(), AuthSessionError::MaxAttemptsExceeded);

    // Subsequent attempt: challenge is exhausted
    let res4 = auth_service.verify_otp(&conn, "+919876500003", "000003", &dev.id, None);
    assert_eq!(res4.unwrap_err(), AuthSessionError::NoPendingChallenge);
}

#[test]
fn test_07_otp_single_use_enforcement() {
    let (conn, auth_service, id_service) = setup_auth_db();

    let acct = id_service.create_merchant_account(&conn, None, "+919876500004", None).unwrap();
    let dev = id_service.register_device(&conn, None, &acct.id, DeviceType::Desktop, "Desk 1", None).unwrap();

    let req = auth_service.request_otp(&conn, "+919876500004", None, None).unwrap();
    let otp = req.test_otp.unwrap();

    // 1. First verification succeeds
    let res1 = auth_service.verify_otp(&conn, "+919876500004", &otp, &dev.id, None);
    assert!(res1.is_ok(), "First verification must succeed");

    // 2. Replay of same OTP must fail
    let res2 = auth_service.verify_otp(&conn, "+919876500004", &otp, &dev.id, None);
    assert_eq!(res2.unwrap_err(), AuthSessionError::NoPendingChallenge, "Verified OTP cannot be reused");
}

#[test]
fn test_08_otp_rate_limiting() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    let config = AuthConfig {
        otp_expiry_seconds: 300,
        otp_max_attempts: 3,
        otp_cooldown_seconds: 60,
        is_test_mode: true,
        ..Default::default()
    };
    let auth_service = AuthSessionService::with_config(config);
    auth_service.ensure_schema(&mut conn).unwrap();

    // First request succeeds
    let res1 = auth_service.request_otp(&conn, "+919876500005", None, None);
    assert!(res1.is_ok());

    // Immediate second request within 60s cooldown fails
    let res2 = auth_service.request_otp(&conn, "+919876500005", None, None);
    assert!(
        matches!(res2, Err(AuthSessionError::RateLimitExceeded { retry_after_seconds }) if retry_after_seconds <= 60),
        "Repeated request within cooldown must return RateLimitExceeded"
    );
}

// ================================================================================================
// 3. DEVICE-AWARE AUTHENTICATION & SESSION ESTABLISHMENT
// ================================================================================================

#[test]
fn test_09_device_aware_authentication_and_revoked_device_rejection() {
    let (conn, auth_service, id_service) = setup_auth_db();

    let acct = id_service.create_merchant_account(&conn, None, "+919876500006", None).unwrap();
    let active_dev = id_service.register_device(&conn, None, &acct.id, DeviceType::Desktop, "Counter PC", None).unwrap();
    let revoked_dev = id_service.register_device(&conn, None, &acct.id, DeviceType::Mobile, "Old Phone", None).unwrap();

    // Revoke second device
    id_service.update_device_status(&conn, None, &revoked_dev.id, DeviceStatus::Revoked).unwrap();

    // 1. Attempting verification with revoked device is strictly rejected
    let req1 = auth_service.request_otp(&conn, "+919876500006", None, None).unwrap();
    let otp1 = req1.test_otp.unwrap();

    let err = auth_service.verify_otp(&conn, "+919876500006", &otp1, &revoked_dev.id, None);
    assert_eq!(err.unwrap_err(), AuthSessionError::DeviceRevoked(revoked_dev.id));

    // 2. Request another OTP (since previous verified challenge was consumed) and verify with active device
    let config = AuthConfig { otp_cooldown_seconds: 0, is_test_mode: true, ..Default::default() };
    let no_cooldown_service = AuthSessionService::with_config(config);
    let req2 = no_cooldown_service.request_otp(&conn, "+919876500006", None, None).unwrap();
    let otp2 = req2.test_otp.unwrap();

    let session_ctx = no_cooldown_service.verify_otp(&conn, "+919876500006", &otp2, &active_dev.id, None).unwrap();
    assert_eq!(session_ctx.device_id, active_dev.id);
    assert_eq!(session_ctx.status, SessionStatus::Active);
}

#[test]
fn test_10_device_account_mismatch_rejection() {
    let (conn, auth_service, id_service) = setup_auth_db();

    let _acct1 = id_service.create_merchant_account(&conn, None, "+919876500007", None).unwrap();
    let acct2 = id_service.create_merchant_account(&conn, None, "+919876500008", None).unwrap();

    let dev_acct2 = id_service.register_device(&conn, None, &acct2.id, DeviceType::Desktop, "PC 2", None).unwrap();

    let req = auth_service.request_otp(&conn, "+919876500007", None, None).unwrap();
    let otp = req.test_otp.unwrap();

    // Using acct2's device for acct1's verification must be rejected
    let err = auth_service.verify_otp(&conn, "+919876500007", &otp, &dev_acct2.id, None);
    assert_eq!(err.unwrap_err(), AuthSessionError::DeviceAccountMismatch);
}

#[test]
fn test_11_merchant_account_resolution_and_auto_creation() {
    let (conn, auth_service, id_service) = setup_auth_db();

    // Pre-create dummy account to register a device
    let pre_acct = id_service.create_merchant_account(&conn, None, "+919876500009", None).unwrap();
    let dev = id_service.register_device(&conn, None, &pre_acct.id, DeviceType::Desktop, "PC Main", None).unwrap();

    // Verify existing account marks mobile_verified = true
    let req = auth_service.request_otp(&conn, "+919876500009", None, None).unwrap();
    let otp = req.test_otp.unwrap();
    let ctx = auth_service.verify_otp(&conn, "+919876500009", &otp, &dev.id, None).unwrap();

    assert_eq!(ctx.merchant_account_id, pre_acct.id);
    let updated_acct = id_service.get_merchant_account(&conn, &pre_acct.id).unwrap();
    assert_eq!(updated_acct.mobile_verified, true, "Verified account must have mobile_verified = true");
}

// ================================================================================================
// 4. EXISTING V1 USER BRIDGE & PERMISSION INTEGRATION TESTS
// ================================================================================================

#[test]
fn test_12_bridge_merchant_account_to_business_owner_and_admin_permissions() {
    let (mut conn, auth_service, id_service) = setup_auth_db();
    let (admin_id, _emp_id) = seed_v1_users(&mut conn);

    // 1. Create merchant account
    let acct = id_service.create_merchant_account(&conn, None, "+919876500010", None).unwrap();
    let dev = id_service.register_device(&conn, None, &acct.id, DeviceType::Desktop, "Admin PC", None).unwrap();

    // 2. Create business and assign V1 admin as OWNER
    let biz = id_service.create_business(&conn, None, &acct.id, "Owner Kirana", "+919876500010", "Delhi", None).unwrap();
    let _bu = id_service.assign_business_user(&conn, None, &biz.id, &admin_id, BusinessUserRole::Owner).unwrap();

    // 3. OTP verification establishes session with bridged owner
    let req = auth_service.request_otp(&conn, "+919876500010", None, None).unwrap();
    let otp = req.test_otp.unwrap();
    let ctx = auth_service.verify_otp(&conn, "+919876500010", &otp, &dev.id, None).unwrap();

    assert_eq!(ctx.business_id, Some(biz.id));
    assert_eq!(ctx.user_id, Some(admin_id.clone()));
    assert_eq!(ctx.role, Some("OWNER".to_string()));
    assert!(ctx.v1_identity.is_some(), "V1 identity must be bridged");

    let v1_id = ctx.v1_identity.unwrap();
    assert_eq!(v1_id.user_id(), admin_id);
    assert_eq!(v1_id.role(), Role::Admin);

    // 4. Verify existing V1 AuthorizationService recognizes owner as admin (unrestricted)
    assert!(AuthorizationService::authorize(&conn, &v1_id, "SALES").is_ok());
    assert!(AuthorizationService::authorize(&conn, &v1_id, "PURCHASES").is_ok());
    assert!(AuthorizationService::authorize(&conn, &v1_id, "BACKUP_RESTORE").is_ok());
    assert!(AuthorizationService::require_admin(&v1_id, "SYSTEM_CONFIG").is_ok());
}

#[test]
fn test_13_bridge_merchant_account_to_employee_and_permission_enforcement() {
    let (mut conn, auth_service, id_service) = setup_auth_db();
    let (_admin_id, emp_id) = seed_v1_users(&mut conn);

    // Grant SALES permission to employee in existing V1 permissions table
    conn.execute(
        "INSERT INTO permissions (id, user_id, feature_key, is_enabled, updated_at)
         VALUES ('perm_emp_sales', ?1, 'SALES', 1, '2026-10-07T00:00:00Z')",
        rusqlite::params![emp_id],
    )
    .unwrap();

    let acct = id_service.create_merchant_account(&conn, None, "+919876500011", None).unwrap();
    let dev = id_service.register_device(&conn, None, &acct.id, DeviceType::Mobile, "POS Tablet", None).unwrap();

    let biz = id_service.create_business(&conn, None, &acct.id, "Emp Kirana", "+919876500011", "Mumbai", None).unwrap();
    let _bu = id_service.assign_business_user(&conn, None, &biz.id, &emp_id, BusinessUserRole::Employee).unwrap();

    let req = auth_service.request_otp(&conn, "+919876500011", None, None).unwrap();
    let otp = req.test_otp.unwrap();
    let ctx = auth_service.verify_otp(&conn, "+919876500011", &otp, &dev.id, None).unwrap();

    assert_eq!(ctx.user_id, Some(emp_id.clone()));
    assert_eq!(ctx.role, Some("EMPLOYEE".to_string()));
    assert!(ctx.permissions.contains(&"SALES".to_string()));

    let v1_id = ctx.v1_identity.unwrap();
    assert_eq!(v1_id.role(), Role::Employee);

    // Authorized feature: SALES
    assert!(AuthorizationService::authorize(&conn, &v1_id, "SALES").is_ok());

    // Denied feature: PURCHASES (not granted)
    let purchase_auth = AuthorizationService::authorize(&conn, &v1_id, "PURCHASES");
    assert!(purchase_auth.is_err(), "Employee without PURCHASES permission must be denied");

    // Denied admin operation
    let admin_auth = AuthorizationService::require_admin(&v1_id, "BACKUP_RESTORE");
    assert!(admin_auth.is_err(), "Employee must be rejected from admin operations");
}

// ================================================================================================
// 5. SESSION VALIDATION & REVOCATION (LOGOUT) TESTS
// ================================================================================================

#[test]
fn test_14_session_validation_success_and_activity_timestamp() {
    let (conn, auth_service, id_service) = setup_auth_db();

    let acct = id_service.create_merchant_account(&conn, None, "+919876500012", None).unwrap();
    let dev = id_service.register_device(&conn, None, &acct.id, DeviceType::Desktop, "Counter", None).unwrap();

    let req = auth_service.request_otp(&conn, "+919876500012", None, None).unwrap();
    let otp = req.test_otp.unwrap();
    let session_ctx = auth_service.verify_otp(&conn, "+919876500012", &otp, &dev.id, None).unwrap();

    // Validate using bearer token
    let val_ctx = auth_service.validate_session(&conn, &session_ctx.session_token).unwrap();
    assert_eq!(val_ctx.session_id, session_ctx.session_id);
    assert_eq!(val_ctx.status, SessionStatus::Active);

    // Validate using session ID
    let val_by_id = auth_service.validate_session(&conn, &session_ctx.session_id).unwrap();
    assert_eq!(val_by_id.session_id, session_ctx.session_id);
}

#[test]
fn test_15_logout_session_revocation_non_destructive() {
    let (conn, auth_service, id_service) = setup_auth_db();

    let acct = id_service.create_merchant_account(&conn, None, "+919876500013", None).unwrap();
    let dev = id_service.register_device(&conn, None, &acct.id, DeviceType::Desktop, "Counter", None).unwrap();

    let req = auth_service.request_otp(&conn, "+919876500013", None, None).unwrap();
    let otp = req.test_otp.unwrap();
    let session_ctx = auth_service.verify_otp(&conn, "+919876500013", &otp, &dev.id, None).unwrap();

    // Revoke session (logout)
    auth_service.revoke_session(&conn, &session_ctx.session_id, None).expect("Logout must succeed");

    // Validating revoked session must fail
    let err = auth_service.validate_session(&conn, &session_ctx.session_token);
    assert_eq!(err.unwrap_err(), AuthSessionError::SessionRevoked);

    // Verify non-destructive: Account and Device still exist in database
    let acct_check = id_service.get_merchant_account(&conn, &acct.id).unwrap();
    assert_eq!(acct_check.id, acct.id);
    let dev_check = id_service.get_device(&conn, &dev.id).unwrap();
    assert_eq!(dev_check.id, dev.id);
}

#[test]
fn test_16_suspended_account_invalidates_session() {
    let (conn, auth_service, id_service) = setup_auth_db();

    let acct = id_service.create_merchant_account(&conn, None, "+919876500014", None).unwrap();
    let dev = id_service.register_device(&conn, None, &acct.id, DeviceType::Desktop, "Counter", None).unwrap();

    let req = auth_service.request_otp(&conn, "+919876500014", None, None).unwrap();
    let otp = req.test_otp.unwrap();
    let session_ctx = auth_service.verify_otp(&conn, "+919876500014", &otp, &dev.id, None).unwrap();

    // Suspend merchant account
    id_service.update_account_status(&conn, None, &acct.id, AccountStatus::Suspended).unwrap();

    // Session validation must reject
    let err = auth_service.validate_session(&conn, &session_ctx.session_token);
    assert_eq!(err.unwrap_err(), AuthSessionError::AccountSuspended(acct.id));
}

#[test]
fn test_17_disabled_business_user_invalidates_session() {
    let (mut conn, auth_service, id_service) = setup_auth_db();
    let (_admin_id, emp_id) = seed_v1_users(&mut conn);

    let acct = id_service.create_merchant_account(&conn, None, "+919876500015", None).unwrap();
    let dev = id_service.register_device(&conn, None, &acct.id, DeviceType::Desktop, "Counter", None).unwrap();
    let biz = id_service.create_business(&conn, None, &acct.id, "Biz", "+919876500015", "Delhi", None).unwrap();
    let _bu = id_service.assign_business_user(&conn, None, &biz.id, &emp_id, BusinessUserRole::Employee).unwrap();

    let req = auth_service.request_otp(&conn, "+919876500015", None, None).unwrap();
    let otp = req.test_otp.unwrap();
    let session_ctx = auth_service.verify_otp(&conn, "+919876500015", &otp, &dev.id, None).unwrap();

    // Disable business user
    id_service.update_business_user_status(&conn, None, &biz.id, &emp_id, BusinessUserStatus::Disabled).unwrap();

    // Session validation must reject
    let err = auth_service.validate_session(&conn, &session_ctx.session_token);
    assert!(matches!(err, Err(AuthSessionError::BusinessUserDisabled(_))));
}

// ================================================================================================
// 6. AUDIT ARCHITECTURE & SECURITY BOUNDARY TESTS
// ================================================================================================

#[test]
fn test_18_audit_logs_record_auth_events_without_leaking_secrets() {
    let (mut conn, auth_service, id_service) = setup_auth_db();
    let (admin_id, _emp_id) = seed_v1_users(&mut conn);

    let acct = id_service.create_merchant_account(&conn, Some(&admin_id), "+919876500016", None).unwrap();
    let dev = id_service.register_device(&conn, Some(&admin_id), &acct.id, DeviceType::Desktop, "Counter", None).unwrap();

    // 1. Request OTP with actor
    let req = auth_service.request_otp(&conn, "+919876500016", Some(&admin_id), None).unwrap();
    let otp = req.test_otp.unwrap();

    // 2. Verify OTP with actor
    let session_ctx = auth_service.verify_otp(&conn, "+919876500016", &otp, &dev.id, Some(&admin_id)).unwrap();

    // 3. Revoke session with actor
    auth_service.revoke_session(&conn, &session_ctx.session_id, Some(&admin_id)).unwrap();

    // Query audit_logs
    let mut stmt = conn
        .prepare("SELECT user_id, action, entity_type, entity_id, details, created_at FROM audit_logs ORDER BY created_at ASC")
        .unwrap();

    let logs: Vec<(String, String, String, String, String, String)> = stmt
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })
        .unwrap()
        .map(|r| r.unwrap())
        .collect();

    let actions: Vec<String> = logs.iter().map(|l| l.1.clone()).collect();
    assert!(actions.contains(&"OTP_REQUESTED".to_string()), "Must record OTP_REQUESTED");
    assert!(actions.contains(&"OTP_VERIFIED".to_string()), "Must record OTP_VERIFIED");
    assert!(actions.contains(&"SESSION_CREATED".to_string()), "Must record SESSION_CREATED");
    assert!(actions.contains(&"SESSION_REVOKED".to_string()), "Must record SESSION_REVOKED");

    // Critical Security Check: Ensure NO audit record logs plaintext OTP or session token
    for (_, _, _, _, details, _) in &logs {
        assert!(!details.contains(&otp), "CRITICAL: Plaintext OTP must NEVER appear in audit logs");
        assert!(!details.contains(&session_ctx.session_token), "CRITICAL: Plaintext session token must NEVER appear in audit logs");
    }
}

#[test]
fn test_19_security_boundary_auth_cannot_execute_business_transactions() {
    let (mut conn, auth_service, id_service) = setup_auth_db();
    let (admin_id, _emp_id) = seed_v1_users(&mut conn);

    let acct = id_service.create_merchant_account(&conn, None, "+919876500017", None).unwrap();
    let dev = id_service.register_device(&conn, None, &acct.id, DeviceType::Desktop, "Counter", None).unwrap();
    let biz = id_service.create_business(&conn, None, &acct.id, "Kirana", "+919876500017", "Delhi", None).unwrap();
    let _bu = id_service.assign_business_user(&conn, None, &biz.id, &admin_id, BusinessUserRole::Owner).unwrap();

    // Get table row counts prior to auth flow
    let sales_count_before: i64 = conn.query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0)).unwrap();
    let purchases_count_before: i64 = conn.query_row("SELECT COUNT(*) FROM purchases", [], |r| r.get(0)).unwrap();
    let inventory_count_before: i64 = conn.query_row("SELECT COUNT(*) FROM inventory", [], |r| r.get(0)).unwrap();
    let customer_ledger_before: i64 = conn.query_row("SELECT COUNT(*) FROM customer_ledger", [], |r| r.get(0)).unwrap();
    let supplier_ledger_before: i64 = conn.query_row("SELECT COUNT(*) FROM supplier_ledger", [], |r| r.get(0)).unwrap();

    // Execute complete OTP request and session establishment
    let req = auth_service.request_otp(&conn, "+919876500017", None, None).unwrap();
    let otp = req.test_otp.unwrap();
    let _ctx = auth_service.verify_otp(&conn, "+919876500017", &otp, &dev.id, None).unwrap();

    // Verify row counts AFTER auth flow: exactly zero modifications to any business transaction table
    let sales_count_after: i64 = conn.query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0)).unwrap();
    let purchases_count_after: i64 = conn.query_row("SELECT COUNT(*) FROM purchases", [], |r| r.get(0)).unwrap();
    let inventory_count_after: i64 = conn.query_row("SELECT COUNT(*) FROM inventory", [], |r| r.get(0)).unwrap();
    let customer_ledger_after: i64 = conn.query_row("SELECT COUNT(*) FROM customer_ledger", [], |r| r.get(0)).unwrap();
    let supplier_ledger_after: i64 = conn.query_row("SELECT COUNT(*) FROM supplier_ledger", [], |r| r.get(0)).unwrap();

    assert_eq!(sales_count_before, sales_count_after, "Auth flow must NOT create or alter sales");
    assert_eq!(purchases_count_before, purchases_count_after, "Auth flow must NOT create or alter purchases");
    assert_eq!(inventory_count_before, inventory_count_after, "Auth flow must NOT mutate inventory");
    assert_eq!(customer_ledger_before, customer_ledger_after, "Auth flow must NOT alter customer credit");
    assert_eq!(supplier_ledger_before, supplier_ledger_after, "Auth flow must NOT alter supplier balances");
}

// ================================================================================================
// 7. MIGRATION COMPATIBILITY & IPC COMMANDS TESTS
// ================================================================================================

#[test]
fn test_20_migration_compatibility_with_v1_and_v2_and_v3() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    // 1. Run baseline migrations
    run_migrations(&mut conn).expect("Baseline migrations must succeed");

    // 2. Insert existing V1 data
    conn.execute(
        "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
         VALUES ('biz_v1', 'V1 Kirana', '+919876543210', 'Old Delhi', '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z')",
        [],
    )
    .unwrap();

    // 3. Run V3 Identity migration
    run_identity_migrations(&mut conn).expect("V3 migration must succeed");

    // 4. Run V4 Auth Session migration
    run_auth_session_migrations(&mut conn).expect("V4 migration must succeed");

    // 5. Verify existing business data preserved
    let name: String = conn.query_row("SELECT name FROM businesses WHERE id = 'biz_v1'", [], |r| r.get(0)).unwrap();
    assert_eq!(name, "V1 Kirana");

    // 6. Verify BUILD 02 tables exist
    let otp_exists: i64 = conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='otp_challenges'", [], |r| r.get(0)).unwrap();
    let session_exists: i64 = conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='auth_sessions'", [], |r| r.get(0)).unwrap();
    assert_eq!(otp_exists, 1);
    assert_eq!(session_exists, 1);
}

#[test]
fn test_21_auth_session_ipc_commands_end_to_end() {
    let db = DatabaseManager::open_in_memory().expect("In-memory db manager");
    let session = AuthSession::default();

    // Pre-create account and device via identity service
    let id_service = IdentityService::new();
    let (acct_id, dev_id) = db.with_connection(|conn| {
        id_service.ensure_schema(conn)?;
        let acct = id_service.create_merchant_account(conn, None, "+919876500018", None)?;
        let dev = id_service.register_device(conn, None, &acct.id, DeviceType::Desktop, "IPC PC", None)?;
        Ok((acct.id, dev.id))
    }).unwrap();

    // Enable test mode config on auth service
    let config = AuthConfig { otp_cooldown_seconds: 0, is_test_mode: true, ..Default::default() };
    let auth_service = AuthSessionService::with_config(config);
    db.with_connection(|conn| {
        auth_service.ensure_schema(conn)?;
        Ok(())
    }).unwrap();

    // 1. IPC Request OTP
    let req_res = auth_request_otp_inner(
        &db,
        &session,
        OtpRequestInput {
            mobile_number: "+919876500018".to_string(),
            device_id: Some(dev_id.clone()),
        },
    )
    .expect("IPC request_otp should succeed");

    assert!(!req_res.challenge_id.is_empty());

    // In IPC with default service config, we can fetch the test challenge from DB or verify
    // Using auth_verify_otp_inner:
    let otp_code = db.with_connection(|conn| {
        let challenge = conn.query_row(
            "SELECT otp_hash, salt FROM otp_challenges WHERE id = ?1",
            rusqlite::params![req_res.challenge_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )?;
        // Find which 6-digit number matches
        for i in 100_000..=999_999 {
            let s = format!("{:06}", i);
            if verify_otp_hash(&challenge.1, &req_res.challenge_id, &s, &challenge.0) {
                return Ok(s);
            }
        }
        Err(desktop_lib::engine::EngineError::DatabaseError("OTP not found in range".to_string()))
    }).unwrap();

    // 2. IPC Verify OTP
    let verify_res = auth_verify_otp_inner(
        &db,
        &session,
        VerifyOtpInput {
            mobile_number: "+919876500018".to_string(),
            otp: otp_code,
            device_id: dev_id.clone(),
        },
    )
    .expect("IPC verify_otp should succeed");

    assert_eq!(verify_res.merchant_account_id, acct_id);
    assert_eq!(verify_res.device_id, dev_id);
    assert_eq!(verify_res.status, SessionStatus::Active);

    // 3. IPC Validate Session
    let val_res = auth_validate_session_inner(
        &db,
        &session,
        ValidateSessionInput {
            session_token: verify_res.session_token.clone(),
        },
    )
    .expect("IPC validate_session should succeed");

    assert_eq!(val_res.session_id, verify_res.session_id);

    // 4. IPC Get Session Context
    let get_res = auth_get_session_context_inner(
        &db,
        &session,
        &verify_res.session_token,
    )
    .expect("IPC get_session_context should succeed");

    assert_eq!(get_res.session_id, verify_res.session_id);

    // 5. IPC Revoke Session
    auth_revoke_session_inner(
        &db,
        &session,
        RevokeSessionInput {
            session_id: verify_res.session_id.clone(),
        },
    )
    .expect("IPC revoke_session should succeed");

    // 6. Post-revocation validation fails
    let post_val = auth_validate_session_inner(
        &db,
        &session,
        ValidateSessionInput {
            session_token: verify_res.session_token,
        },
    );
    assert!(post_val.is_err(), "Session must be rejected after revocation");
}
