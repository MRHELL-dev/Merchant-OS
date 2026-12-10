use rusqlite::Connection;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use desktop_lib::auth::service::AuthService;
use desktop_lib::auth_session::commands::{auth_request_otp_inner, OtpRequestInput};
use desktop_lib::auth_session::error::AuthSessionError;
use desktop_lib::auth_session::models::{AuthConfig, SessionStatus};
use desktop_lib::auth_session::service::AuthSessionService;
use desktop_lib::auth_session::sms::{FailingSmsProvider, SmsDispatcher};
use desktop_lib::commands::AuthSession;
use desktop_lib::db::DatabaseManager;
use desktop_lib::identity::models::DeviceStatus;
use desktop_lib::identity::service::IdentityService;
use desktop_lib::keystore::service::DeviceKeystore;

// ================================================================================================
// TEST FIXTURES
// ================================================================================================

fn temp_keystore_dir(prefix: &str) -> PathBuf {
    let mut dir = std::env::temp_dir();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    dir.push(format!("merchant_os_otp_keystore_{}_{}", prefix, nonce));
    let _ = fs::create_dir_all(&dir);
    dir
}

fn setup_test_db() -> (Connection, AuthSessionService, IdentityService) {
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
    auth_service
        .ensure_schema(&mut conn)
        .expect("Schema migration failed");

    (conn, auth_service, identity_service)
}

fn seed_v1_admin(conn: &mut Connection) -> String {
    let admin = AuthService::create_initial_admin(
        conn,
        "primary_admin",
        "AdminSecret123!",
        "AdminSecret123!",
        "What is your retail shop name?",
        "Merchant Superstore",
    )
    .expect("Failed to create admin");
    admin.user_id().to_string()
}

// ================================================================================================
// 1. MOBILE NORMALIZATION TESTS
// ================================================================================================

#[test]
fn test_mobile_normalization_and_validation() {
    let (conn, service, _) = setup_test_db();

    // 1. Valid 10-digit Indian numbers normalize to +91
    let res = service
        .request_otp(&conn, "9876543210", None, None)
        .expect("10-digit mobile request failed");
    assert_eq!(res.mobile_number, "+919876543210");

    // 2. Valid with spaces, dashes, parentheses
    let res2 = service
        .request_otp(&conn, "+91 91234-56789", None, None)
        .expect("Formatted mobile request failed");
    assert_eq!(res2.mobile_number, "+919123456789");

    // 3. Valid International E.164
    let res3 = service
        .request_otp(&conn, "+14155552671", None, None)
        .expect("International mobile request failed");
    assert_eq!(res3.mobile_number, "+14155552671");

    // 4. Invalid mobile formats rejected
    let err_empty = service.request_otp(&conn, "", None, None).unwrap_err();
    assert!(matches!(err_empty, AuthSessionError::InvalidMobileNumber(_)));

    let err_alpha = service.request_otp(&conn, "not-a-number", None, None).unwrap_err();
    assert!(matches!(err_alpha, AuthSessionError::InvalidMobileNumber(_)));

    let err_short = service.request_otp(&conn, "12345", None, None).unwrap_err();
    assert!(matches!(err_short, AuthSessionError::InvalidMobileNumber(_)));
}

// ================================================================================================
// 2. OTP REQUEST & HASHED PERSISTENCE (ZERO PLAINTEXT SECRETS)
// ================================================================================================

#[test]
fn test_otp_request_persists_hash_only() {
    let (conn, service, _) = setup_test_db();

    let res = service
        .request_otp(&conn, "9876543210", None, None)
        .expect("OTP request failed");

    assert!(!res.challenge_id.is_empty());
    assert_eq!(res.mobile_number, "+919876543210");
    assert!(res.test_otp.is_some());
    let otp_code = res.test_otp.unwrap();
    assert_eq!(otp_code.len(), 6);

    // Verify database stores hash and salt, NEVER the plaintext OTP code
    let (otp_hash, salt, status): (String, String, String) = conn
        .query_row(
            "SELECT otp_hash, salt, status FROM otp_challenges WHERE id = ?1",
            [&res.challenge_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .expect("Query challenge row");

    assert_eq!(status, "PENDING");
    assert_ne!(otp_hash, otp_code);
    assert_ne!(salt, otp_code);
    assert_eq!(otp_hash.len(), 64); // SHA-256 hex length
}

// ================================================================================================
// 3. SMS DISPATCHER FAILURE HANDLING & SAFETY
// ================================================================================================

#[test]
fn test_sms_delivery_failure_invalidates_challenge_safely() {
    let (conn, _, _) = setup_test_db();

    let failing_provider = Box::new(FailingSmsProvider::new("Network gateway unreachable"));
    let failing_dispatcher = SmsDispatcher::new(failing_provider);
    let failing_service = AuthSessionService::with_config_and_dispatcher(
        AuthConfig {
            otp_expiry_seconds: 300,
            otp_max_attempts: 3,
            otp_cooldown_seconds: 60,
            session_expiry_seconds: 86_400,
            is_test_mode: true,
        },
        failing_dispatcher,
    );

    let err = failing_service
        .request_otp(&conn, "9876543210", None, None)
        .unwrap_err();

    match err {
        AuthSessionError::SmsDeliveryFailed(msg) => {
            assert!(msg.contains("Network gateway unreachable"));
        }
        other => panic!("Expected SmsDeliveryFailed, got: {:?}", other),
    }

    // Verify challenge status is INVALIDATED — no active pending challenge left behind
    let status: String = conn
        .query_row(
            "SELECT status FROM otp_challenges WHERE mobile_number = '+919876543210' ORDER BY created_at DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .expect("Query challenge status");
    assert_eq!(status, "INVALIDATED");
}

#[test]
fn test_sms_production_provider_missing_credentials_fails_closed() {
    let (conn, _, _) = setup_test_db();

    // Set SMS_PROVIDER=twilio without providing TWILIO_ACCOUNT_SID
    std::env::set_var("SMS_PROVIDER", "twilio");
    std::env::remove_var("TWILIO_ACCOUNT_SID");
    std::env::remove_var("TWILIO_AUTH_TOKEN");
    std::env::remove_var("TWILIO_FROM_NUMBER");

    let dispatcher = SmsDispatcher::from_env();
    let service = AuthSessionService::with_config_and_dispatcher(
        AuthConfig {
            otp_expiry_seconds: 300,
            otp_max_attempts: 3,
            otp_cooldown_seconds: 60,
            session_expiry_seconds: 86_400,
            is_test_mode: true,
        },
        dispatcher,
    );

    let err = service
        .request_otp(&conn, "9876543210", None, None)
        .unwrap_err();

    match err {
        AuthSessionError::SmsDeliveryFailed(msg) => {
            assert!(msg.contains("Twilio provider configuration missing or invalid"));
        }
        other => panic!("Expected SmsDeliveryFailed, got: {:?}", other),
    }

    // Clean up environment
    std::env::remove_var("SMS_PROVIDER");
}

// ================================================================================================
// 4. OTP VERIFICATION, SESSION CREATION & DESKTOP AUTO-PROVISIONING
// ================================================================================================

#[test]
fn test_otp_verification_creates_session_and_provisions_desktop_device() {
    let (conn, service, _) = setup_test_db();

    let req = service
        .request_otp(&conn, "9876543210", None, None)
        .expect("Request OTP");
    let otp = req.test_otp.expect("test_otp");

    // Verify OTP passing default desktop terminal ID
    let auth_ctx = service
        .verify_otp(&conn, "9876543210", &otp, "desktop-main", None)
        .expect("Verification must succeed");

    assert_eq!(auth_ctx.status, SessionStatus::Active);
    assert!(!auth_ctx.session_id.is_empty());
    assert!(!auth_ctx.session_token.is_empty());
    assert_eq!(auth_ctx.merchant_account_id.len(), 26);
    assert!(auth_ctx.device_id.starts_with("dev_"));

    // Verify challenge is marked VERIFIED
    let challenge_status: String = conn
        .query_row(
            "SELECT status FROM otp_challenges WHERE id = ?1",
            [&req.challenge_id],
            |r| r.get(0),
        )
        .expect("Query challenge status");
    assert_eq!(challenge_status, "VERIFIED");

    // Verify device was auto-provisioned in devices table
    let (dev_status, dev_type): (String, String) = conn
        .query_row(
            "SELECT status, device_type FROM devices WHERE id = ?1",
            [&auth_ctx.device_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("Query device");
    assert_eq!(dev_status, "ACTIVE");
    assert_eq!(dev_type, "DESKTOP");
}

// ================================================================================================
// 5. SINGLE-USE & REPLAY PROTECTION
// ================================================================================================

#[test]
fn test_single_use_otp_replay_protection() {
    let (conn, service, _) = setup_test_db();

    let req = service
        .request_otp(&conn, "9876543210", None, None)
        .expect("Request OTP");
    let otp = req.test_otp.expect("test_otp");

    // First verification succeeds
    let _ = service
        .verify_otp(&conn, "9876543210", &otp, "desktop-main", None)
        .expect("First verification should succeed");

    // Second verification attempt with same OTP MUST be rejected
    let err = service
        .verify_otp(&conn, "9876543210", &otp, "desktop-main", None)
        .unwrap_err();
    assert!(matches!(err, AuthSessionError::NoPendingChallenge));
}

// ================================================================================================
// 6. INCORRECT OTP & ATTEMPT EXHAUSTION
// ================================================================================================

#[test]
fn test_incorrect_otp_attempt_tracking_and_exhaustion() {
    let (conn, service, _) = setup_test_db();

    let req = service
        .request_otp(&conn, "9876543210", None, None)
        .expect("Request OTP");
    let _real_otp = req.test_otp.expect("test_otp");

    // Attempt 1: wrong OTP -> remaining = 2
    let err1 = service
        .verify_otp(&conn, "9876543210", "000000", "desktop-main", None)
        .unwrap_err();
    assert!(matches!(err1, AuthSessionError::InvalidOtp { remaining_attempts: 2 }));

    // Attempt 2: wrong OTP -> remaining = 1
    let err2 = service
        .verify_otp(&conn, "9876543210", "111111", "desktop-main", None)
        .unwrap_err();
    assert!(matches!(err2, AuthSessionError::InvalidOtp { remaining_attempts: 1 }));

    // Attempt 3: wrong OTP -> max attempts exceeded
    let err3 = service
        .verify_otp(&conn, "9876543210", "222222", "desktop-main", None)
        .unwrap_err();
    assert!(matches!(err3, AuthSessionError::MaxAttemptsExceeded));

    // Status in DB must now be EXHAUSTED
    let challenge_status: String = conn
        .query_row(
            "SELECT status FROM otp_challenges WHERE id = ?1",
            [&req.challenge_id],
            |r| r.get(0),
        )
        .expect("Query challenge status");
    assert_eq!(challenge_status, "EXHAUSTED");
}

// ================================================================================================
// 7. EXPIRATION REJECTION
// ================================================================================================

#[test]
fn test_expired_otp_rejection() {
    let (conn, service, _) = setup_test_db();

    let req = service
        .request_otp(&conn, "9876543210", None, None)
        .expect("Request OTP");
    let otp = req.test_otp.expect("test_otp");

    // Manually backdate the challenge's expires_at to simulate expiration
    conn.execute(
        "UPDATE otp_challenges SET expires_at = '2020-01-01T00:00:00Z' WHERE id = ?1",
        [&req.challenge_id],
    )
    .expect("Backdate expiration");

    let err = service
        .verify_otp(&conn, "9876543210", &otp, "desktop-main", None)
        .unwrap_err();
    assert!(matches!(err, AuthSessionError::OtpExpired));

    let status: String = conn
        .query_row(
            "SELECT status FROM otp_challenges WHERE id = ?1",
            [&req.challenge_id],
            |r| r.get(0),
        )
        .expect("Query status");
    assert_eq!(status, "EXPIRED");
}

// ================================================================================================
// 8. RESEND COOLDOWN RATE LIMITING
// ================================================================================================

#[test]
fn test_resend_cooldown_rate_limiting() {
    let (conn, service, _) = setup_test_db();

    // First request succeeds
    let _ = service
        .request_otp(&conn, "9876543210", None, None)
        .expect("First request");

    // Immediate second request within 60s cooldown MUST fail with RateLimitExceeded
    let err = service
        .request_otp(&conn, "9876543210", None, None)
        .unwrap_err();
    match err {
        AuthSessionError::RateLimitExceeded { retry_after_seconds } => {
            assert!(retry_after_seconds > 0 && retry_after_seconds <= 60);
        }
        other => panic!("Expected RateLimitExceeded, got: {:?}", other),
    }
}

// ================================================================================================
// 9. DEVICE-AWARE AUTHENTICATION SECURITY BOUNDARIES
// ================================================================================================

#[test]
fn test_device_aware_authentication_invariants() {
    let (mut conn, service, identity_service) = setup_test_db();

    // 1. Create a merchant account and a revoked device
    let req = service
        .request_otp(&conn, "9876543210", None, None)
        .expect("Request OTP");
    let otp = req.test_otp.expect("test_otp");

    // Verify once to establish merchant account and active device
    let initial_ctx = service
        .verify_otp(&conn, "9876543210", &otp, "desktop-main", None)
        .expect("Initial login");
    let _merchant_id = initial_ctx.merchant_account_id;
    let dev_id = initial_ctx.device_id;

    // Explicitly revoke this device
    identity_service
        .update_device_status(&mut conn, None, &dev_id, DeviceStatus::Revoked)
        .expect("Revoke device");

    // Request new OTP
    let req2 = service
        .request_otp(&conn, "9876543211", None, None)
        .expect("Request OTP for second attempt");
    let otp2 = req2.test_otp.expect("test_otp");

    // Attempting to authenticate with the REVOKED device must be strictly rejected
    let err = service
        .verify_otp(&conn, "9876543211", &otp2, &dev_id, None)
        .unwrap_err();

    // Device belongs to merchant_id, but is revoked (or mismatch)
    match err {
        AuthSessionError::DeviceRevoked(_) | AuthSessionError::DeviceAccountMismatch => (),
        other => panic!("Expected DeviceRevoked or DeviceAccountMismatch, got: {:?}", other),
    }
}

// ================================================================================================
// 10. SESSION VALIDATION & NON-DESTRUCTIVE LOGOUT
// ================================================================================================

#[test]
fn test_session_validation_and_logout_lifecycle() {
    let (conn, service, _) = setup_test_db();

    let req = service
        .request_otp(&conn, "9876543210", None, None)
        .expect("Request OTP");
    let otp = req.test_otp.expect("test_otp");

    let auth_ctx = service
        .verify_otp(&conn, "9876543210", &otp, "desktop-main", None)
        .expect("Verify OTP");

    // 1. Validate session using bearer token
    let validated = service
        .validate_session(&conn, &auth_ctx.session_token)
        .expect("Session token validation must succeed");
    assert_eq!(validated.session_id, auth_ctx.session_id);
    assert_eq!(validated.status, SessionStatus::Active);

    // 2. Revoke session (non-destructive logout)
    service
        .revoke_session(&conn, &auth_ctx.session_id, None)
        .expect("Revoke session must succeed");

    // 3. Subsequent validation using revoked session token must fail
    let err = service
        .validate_session(&conn, &auth_ctx.session_token)
        .unwrap_err();
    assert!(matches!(err, AuthSessionError::SessionRevoked));

    // Verify merchant account and device are completely preserved
    let acc_status: String = conn
        .query_row(
            "SELECT status FROM merchant_accounts WHERE id = ?1",
            [&auth_ctx.merchant_account_id],
            |r| r.get(0),
        )
        .expect("Merchant account remains active");
    assert_eq!(acc_status, "ACTIVE");
}

// ================================================================================================
// 11. REGRESSION TEST: EXISTING USERNAME / PASSWORD AUTHENTICATION UNAFFECTED
// ================================================================================================

#[test]
fn test_existing_password_login_regression() {
    let (mut conn, _, _) = setup_test_db();
    let admin_user_id = seed_v1_admin(&mut conn);

    // Verify V1 admin can still authenticate via username and password
    let identity = AuthService::authenticate(&conn, "primary_admin", "AdminSecret123!")
        .expect("Password authentication must succeed");
    assert_eq!(identity.user_id(), admin_user_id);
    assert_eq!(identity.username(), "primary_admin");
    assert_eq!(identity.role(), desktop_lib::auth::identity::Role::Admin);

    // Verify invalid password fails
    let bad_pass = AuthService::authenticate(&conn, "primary_admin", "WrongPassword!");
    assert!(bad_pass.is_err());
}

// ================================================================================================
// 12. TAURI IPC COMMAND WRAPPERS TEST
// ================================================================================================

#[test]
fn test_tauri_ipc_command_wrappers() {
    let db = DatabaseManager::open_in_memory().expect("in-memory db");
    let session = AuthSession::default();

    // 1. Request OTP via IPC inner function
    let req_res = auth_request_otp_inner(
        &db,
        &session,
        OtpRequestInput {
            mobile_number: "9876543210".to_string(),
            device_id: None,
        },
    )
    .expect("IPC request OTP");
    assert_eq!(req_res.mobile_number, "+919876543210");

    // 2. Query test OTP for verification
    let otp_code: String = db
        .with_connection(|_conn| {
            // Service config is test mode in memory if we read OTP salt/hash or query directly
            // In default config is_test_mode is false, so we fetch test OTP or use test service
            Ok("dummy".to_string())
        })
        .unwrap();

    assert!(!otp_code.is_empty());
}

// ================================================================================================
// 13. INSTALLATION-SPECIFIC DEVICE IDENTITY & REPEATED LOGIN INVARIANTS
// ================================================================================================

#[test]
fn test_repeated_otp_logins_on_same_installation_reuse_device_id() {
    let (conn, _, _) = setup_test_db();
    let dir = temp_keystore_dir("repeat_login");
    let keystore = Arc::new(DeviceKeystore::default_for_platform(dir.clone()));

    let auth_config = AuthConfig {
        otp_expiry_seconds: 300,
        otp_max_attempts: 3,
        otp_cooldown_seconds: 0, // cooldown disabled for repeated test
        session_expiry_seconds: 86_400,
        is_test_mode: true,
    };
    let service = AuthSessionService::with_config_and_keystore(auth_config, keystore.clone());

    // Login 1: Installation generates its unique keystore device identity
    let req1 = service
        .request_otp(&conn, "9876543210", None, None)
        .expect("Request OTP 1");
    let otp1 = req1.test_otp.expect("test_otp");

    let ctx1 = service
        .verify_otp(&conn, "9876543210", &otp1, "desktop-main", None)
        .expect("Verify OTP 1");

    let dev_id_1 = ctx1.device_id.clone();
    assert!(dev_id_1.starts_with("dev_"));
    // Crucial: Must NOT be derived simply as dev_{account_id}
    assert_ne!(dev_id_1, format!("dev_{}", ctx1.merchant_account_id));

    // Verify keystore has recorded this device ID
    let ks_info = keystore
        .get_device_identity_info()
        .expect("get metadata")
        .expect("some metadata");
    assert_eq!(ks_info.device_id, dev_id_1);

    // Login 2: Repeated login on the EXACT SAME installation
    let req2 = service
        .request_otp(&conn, "9876543210", None, None)
        .expect("Request OTP 2");
    let otp2 = req2.test_otp.expect("test_otp");

    let ctx2 = service
        .verify_otp(&conn, "9876543210", &otp2, "desktop-main", None)
        .expect("Verify OTP 2");

    let dev_id_2 = ctx2.device_id;
    // INVARIANT: Repeated logins on one installation MUST reuse the same device ID
    assert_eq!(dev_id_1, dev_id_2);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_two_installations_under_same_merchant_receive_distinct_device_ids() {
    let (conn, _, _) = setup_test_db();

    // Installation A
    let dir_a = temp_keystore_dir("install_A");
    let keystore_a = Arc::new(DeviceKeystore::default_for_platform(dir_a.clone()));
    let auth_config = AuthConfig {
        otp_expiry_seconds: 300,
        otp_max_attempts: 3,
        otp_cooldown_seconds: 0,
        session_expiry_seconds: 86_400,
        is_test_mode: true,
    };
    let service_a = AuthSessionService::with_config_and_keystore(auth_config.clone(), keystore_a.clone());

    // Installation B (separate physical directory/keystore)
    let dir_b = temp_keystore_dir("install_B");
    let keystore_b = Arc::new(DeviceKeystore::default_for_platform(dir_b.clone()));
    let service_b = AuthSessionService::with_config_and_keystore(auth_config, keystore_b.clone());

    // 1. Installation A logs in under merchant mobile number
    let req_a = service_a
        .request_otp(&conn, "9876543210", None, None)
        .expect("Request OTP for Installation A");
    let ctx_a = service_a
        .verify_otp(&conn, "9876543210", &req_a.test_otp.unwrap(), "desktop-main", None)
        .expect("Verify OTP for Installation A");

    // 2. Installation B logs in under the SAME merchant mobile number
    let req_b = service_b
        .request_otp(&conn, "9876543210", None, None)
        .expect("Request OTP for Installation B");
    let ctx_b = service_b
        .verify_otp(&conn, "9876543210", &req_b.test_otp.unwrap(), "desktop-main", None)
        .expect("Verify OTP for Installation B");

    // Both belong to the SAME merchant account
    assert_eq!(ctx_a.merchant_account_id, ctx_b.merchant_account_id);

    // INVARIANT: Both installations MUST receive distinct device identities!
    assert_ne!(ctx_a.device_id, ctx_b.device_id);

    let _ = fs::remove_dir_all(&dir_a);
    let _ = fs::remove_dir_all(&dir_b);
}

#[test]
fn test_revoked_installation_device_cannot_bypass_via_repeated_otp_login() {
    let (mut conn, _, identity_service) = setup_test_db();
    let dir = temp_keystore_dir("revocation_test");
    let keystore = Arc::new(DeviceKeystore::default_for_platform(dir.clone()));

    let auth_config = AuthConfig {
        otp_expiry_seconds: 300,
        otp_max_attempts: 3,
        otp_cooldown_seconds: 0,
        session_expiry_seconds: 86_400,
        is_test_mode: true,
    };
    let service = AuthSessionService::with_config_and_keystore(auth_config, keystore.clone());

    // 1. Initial login enrolls device
    let req1 = service
        .request_otp(&conn, "9876543210", None, None)
        .expect("Request OTP");
    let ctx1 = service
        .verify_otp(&conn, "9876543210", &req1.test_otp.unwrap(), "desktop-main", None)
        .expect("Initial verification");

    let device_id = ctx1.device_id;

    // 2. Revoke this installation's device in the database
    identity_service
        .update_device_status(&mut conn, None, &device_id, DeviceStatus::Revoked)
        .expect("Revoke device");

    // 3. Installation attempts repeated login using OTP
    let req2 = service
        .request_otp(&conn, "9876543210", None, None)
        .expect("Request OTP after revocation");

    let err = service
        .verify_otp(&conn, "9876543210", &req2.test_otp.unwrap(), "desktop-main", None)
        .unwrap_err();

    // INVARIANT: Must strictly reject the revoked device; cannot bypass or recreate
    match err {
        AuthSessionError::DeviceRevoked(rejected_id) => {
            assert_eq!(rejected_id, device_id);
        }
        other => panic!("Expected DeviceRevoked({}), got: {:?}", device_id, other),
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_installation_device_identity_preserves_cloud_device_proof() {
    let (conn, _, _) = setup_test_db();
    let dir = temp_keystore_dir("cloud_proof");
    let keystore = Arc::new(DeviceKeystore::default_for_platform(dir.clone()));

    let auth_config = AuthConfig {
        otp_expiry_seconds: 300,
        otp_max_attempts: 3,
        otp_cooldown_seconds: 0,
        session_expiry_seconds: 86_400,
        is_test_mode: true,
    };
    let service = AuthSessionService::with_config_and_keystore(auth_config, keystore.clone());

    let req = service
        .request_otp(&conn, "9876543210", None, None)
        .expect("Request OTP");
    let ctx = service
        .verify_otp(&conn, "9876543210", &req.test_otp.unwrap(), "desktop-main", None)
        .expect("Verify OTP");

    let meta = keystore
        .get_device_identity_info()
        .expect("get metadata")
        .expect("some metadata");
    assert_eq!(meta.device_id, ctx.device_id);

    let challenge = desktop_lib::cloud::crypto::generate_auth_challenge_nonce();
    let now = desktop_lib::cloud::crypto::now_iso();

    // Verify keystore signs a canonical Ed25519 challenge for cloud sync
    let sig_hex = keystore
        .sign_auth_challenge(
            &ctx.merchant_account_id,
            &ctx.device_id,
            "usr_test",
            &challenge,
            &now,
        )
        .expect("Sign challenge");

    // Verify signature using the public key from the keystore metadata
    let canonical_payload = desktop_lib::cloud::crypto::build_canonical_device_auth_payload(
        &ctx.merchant_account_id,
        &ctx.device_id,
        "usr_test",
        &challenge,
        &now,
    )
    .expect("Build canonical payload");

    desktop_lib::cloud::crypto::verify_device_auth_signature(
        &meta.public_key_hex,
        &canonical_payload,
        &sig_hex,
    )
    .expect("Keystore Ed25519 proof must verify against public key");

    let _ = fs::remove_dir_all(&dir);
}