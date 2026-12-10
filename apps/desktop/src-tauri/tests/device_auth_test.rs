use rusqlite::Connection;
use std::thread;

use desktop_lib::auth::service::AuthService;
use desktop_lib::auth_session::models::AuthConfig;
use desktop_lib::auth_session::service::AuthSessionService;
use desktop_lib::db::DatabaseManager;
use desktop_lib::device_auth::commands::{
    device_approve_pairing_request_inner, device_consume_pairing_request_inner,
    device_create_pairing_request_inner, device_get_pairing_request_inner,
    device_list_merchant_devices_inner, device_revoke_device_inner,
    ApprovePairingRequestInput, ConsumePairingRequestInput,
    CreatePairingRequestInput, ListMerchantDevicesInput, RevokeDeviceInput,
};
use desktop_lib::device_auth::error::DeviceAuthError;
use desktop_lib::device_auth::models::{
    DeviceEntitlementSource, DeviceEntitlementState, PairingRequestStatus,
};
use desktop_lib::device_auth::service::DeviceAuthService;
use desktop_lib::identity::models::{BusinessUserRole, DeviceStatus, DeviceType};
use desktop_lib::identity::service::IdentityService;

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

fn setup_device_auth_db() -> (Connection, DeviceAuthService, IdentityService, AuthSessionService) {
    let mut conn = Connection::open_in_memory().expect("Open in-memory DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    let identity_service = IdentityService::new();
    let auth_service = test_auth_service();
    let device_auth_service = DeviceAuthService::new();

    device_auth_service
        .ensure_schema(&mut conn)
        .expect("Schema migration failed");

    (conn, device_auth_service, identity_service, auth_service)
}

fn seed_admin_and_merchant_environment(
    conn: &mut Connection,
    identity_service: &IdentityService,
    auth_service: &AuthSessionService,
    mobile: &str,
) -> (String, String, String, String) {
    // 1. Create Merchant Account
    let acct = identity_service
        .create_merchant_account(conn, None, mobile, None)
        .expect("Create account");

    // 2. Create Business under Merchant Account
    let biz = identity_service
        .create_business(conn, None, &acct.id, "Apex Kirana Store", mobile, "Shop 42, Market Road", None)
        .expect("Create business");

    // 3. Create initial V1 Admin User (or find existing)
    let admin_user_id = match AuthService::create_initial_admin(
        conn,
        "apex_admin",
        "AdminSecret123!",
        "AdminSecret123!",
        "Primary Security Question?",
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

    // 4. Assign Admin as Business User (Role: OWNER)
    let bu = identity_service
        .assign_business_user(conn, None, &biz.id, &admin_user_id, BusinessUserRole::Owner)
        .expect("Assign business user");

    // 5. Register Admin Device
    let admin_dev = identity_service
        .register_device(conn, None, &acct.id, DeviceType::Desktop, "Admin Workstation A", None)
        .expect("Register admin device");

    // Backfill/grant active entitlement to the admin device
    let ent_id = desktop_lib::device_auth::models::generate_entitlement_id();
    let now = desktop_lib::device_auth::models::now_timestamp();
    let ent = desktop_lib::device_auth::models::DeviceAccessEntitlement {
        id: ent_id,
        merchant_account_id: acct.id.clone(),
        device_id: admin_dev.id.clone(),
        state: desktop_lib::device_auth::models::DeviceEntitlementState::Active,
        source: desktop_lib::device_auth::models::DeviceEntitlementSource::DeviceAuthorization,
        issued_at: now.clone(),
        expires_at: None,
        revoked_at: None,
        created_at: now.clone(),
        updated_at: now,
    };
    let dev_auth_repo = desktop_lib::device_auth::repository::DeviceAuthRepository::new();
    let _ = dev_auth_repo.create_entitlement(conn, &ent);

    // 6. Establish Authenticated Session for Admin
    let req = auth_service
        .request_otp(conn, mobile, None, Some(&admin_dev.id))
        .expect("Request OTP");
    let test_otp = req.test_otp.expect("Test OTP in test mode");

    let admin_ctx = auth_service
        .verify_otp(conn, mobile, &test_otp, &admin_dev.id, Some(&admin_user_id))
        .expect("Verify OTP");

    (acct.id, admin_dev.id, admin_ctx.session_token, bu.id)
}

fn seed_employee_session(
    conn: &mut Connection,
    identity_service: &IdentityService,
    auth_service: &AuthSessionService,
    merchant_account_id: &str,
    business_id: &str,
    admin_session_token: &str,
    _mobile: &str,
) -> (String, String) {
    let acct = identity_service
        .get_merchant_account(conn, merchant_account_id)
        .expect("Get merchant account");

    // Validate admin session
    let admin_ctx = auth_service
        .validate_session(conn, admin_session_token)
        .expect("Valid admin session");

    // Create employee V1 user
    let emp_user_id = AuthService::create_employee(
        conn,
        admin_ctx.v1_identity.as_ref().unwrap(),
        "cashier_ram",
        "CashierPass123!",
    )
    .expect("Create employee");

    // Assign as Business User (Role: EMPLOYEE)
    let bu = identity_service
        .assign_business_user(conn, None, business_id, &emp_user_id, BusinessUserRole::Employee)
        .expect("Assign employee");

    // Register Employee Device
    let emp_dev = identity_service
        .register_device(conn, None, merchant_account_id, DeviceType::Tablet, "Counter Tablet 1", None)
        .expect("Register emp device");

    // Grant active entitlement to the employee device
    let ent_id = desktop_lib::device_auth::models::generate_entitlement_id();
    let now = desktop_lib::device_auth::models::now_timestamp();
    let ent = desktop_lib::device_auth::models::DeviceAccessEntitlement {
        id: ent_id,
        merchant_account_id: merchant_account_id.to_string(),
        device_id: emp_dev.id.clone(),
        state: desktop_lib::device_auth::models::DeviceEntitlementState::Active,
        source: desktop_lib::device_auth::models::DeviceEntitlementSource::DeviceAuthorization,
        issued_at: now.clone(),
        expires_at: None,
        revoked_at: None,
        created_at: now.clone(),
        updated_at: now,
    };
    let dev_auth_repo = desktop_lib::device_auth::repository::DeviceAuthRepository::new();
    let _ = dev_auth_repo.create_entitlement(conn, &ent);

    // Request & verify OTP for employee using the Merchant Account's mobile number
    let req = auth_service
        .request_otp(conn, &acct.mobile_number, None, Some(&emp_dev.id))
        .expect("Request emp OTP");
    let test_otp = req.test_otp.expect("Test OTP");

    let emp_ctx = auth_service
        .verify_otp(conn, &acct.mobile_number, &test_otp, &emp_dev.id, Some(&emp_user_id))
        .expect("Verify emp OTP");

    (emp_dev.id, emp_ctx.session_token)
}

// ================================================================================================
// PAIRING TESTS (1 to 15)
// ================================================================================================

#[test]
fn test_01_create_pairing_request() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, _session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100001");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Warehouse Scanner A", DeviceType::Mobile, None, None)
        .expect("Create pairing request");

    assert!(!pairing.pairing_request_id.is_empty());
    assert_eq!(pairing.merchant_account_id, acct_id);
    assert_eq!(pairing.target_device_name, "Warehouse Scanner A");
    assert_eq!(pairing.target_device_type, DeviceType::Mobile);
    assert_eq!(pairing.pairing_pin.len(), 6);
    assert!(pairing.pairing_token.starts_with("pair_tok_"));
    assert!(pairing.qr_payload.contains(&pairing.pairing_request_id));
}

#[test]
fn test_02_pairing_request_has_expiration() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, _session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100002");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Shelf Tablet", DeviceType::Tablet, None, None)
        .expect("Create pairing");

    assert!(!pairing.expires_at.is_empty());

    let safe_req = service
        .get_pairing_request(&conn, &pairing.pairing_request_id)
        .expect("Get safe req");

    assert_eq!(safe_req.status, PairingRequestStatus::Pending);
    assert_eq!(safe_req.expires_at, pairing.expires_at);
}

#[test]
fn test_03_pairing_secret_is_securely_generated() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, _session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100003");

    let p1 = service
        .create_pairing_request(&conn, &acct_id, "POS 1", DeviceType::Desktop, None, None)
        .unwrap();
    let p2 = service
        .create_pairing_request(&conn, &acct_id, "POS 2", DeviceType::Desktop, None, None)
        .unwrap();

    // Verify cryptographic unpredictability
    assert_ne!(p1.pairing_pin, p2.pairing_pin);
    assert_ne!(p1.pairing_token, p2.pairing_token);

    // Verify stored representation in SQLite has only hashes and salts (zero plaintext secrets)
    let mut stmt = conn
        .prepare("SELECT pairing_pin_hash, pairing_token_hash, salt FROM pairing_requests WHERE id = ?1")
        .unwrap();
    let (pin_hash, tok_hash, salt): (String, String, String) = stmt
        .query_row(rusqlite::params![p1.pairing_request_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .unwrap();

    assert_ne!(pin_hash, p1.pairing_pin);
    assert_ne!(tok_hash, p1.pairing_token);
    assert_eq!(pin_hash.len(), 64); // SHA-256 hex
    assert_eq!(tok_hash.len(), 64);
    assert_eq!(salt.len(), 32); // 128-bit hex
}

#[test]
fn test_04_invalid_pairing_credential_rejected() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100004");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Billing Counter B", DeviceType::Desktop, None, None)
        .unwrap();

    // Wrong PIN
    let err = service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some("000000"))
        .unwrap_err();

    match err {
        DeviceAuthError::InvalidPairingPin { remaining_attempts } => {
            assert_eq!(remaining_attempts, 4);
        }
        other => panic!("Expected InvalidPairingPin, got {:?}", other),
    }

    // Approve with correct PIN
    let approved = service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap();
    assert_eq!(approved.status, PairingRequestStatus::Approved);

    // Wrong token at consumption
    let consume_err = service
        .consume_pairing_request(&conn, &pairing.pairing_request_id, "pair_tok_invalid_bogus_token", None)
        .unwrap_err();
    assert_eq!(consume_err, DeviceAuthError::InvalidPairingToken);
}

#[test]
fn test_05_expired_pairing_rejected() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100005");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Backroom Laptop", DeviceType::Desktop, None, None)
        .unwrap();

    // Artificially expire the request in the past
    conn.execute(
        "UPDATE pairing_requests SET expires_at = '2020-01-01T00:00:00.000Z' WHERE id = ?1",
        rusqlite::params![pairing.pairing_request_id],
    )
    .unwrap();

    let err = service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap_err();
    assert_eq!(err, DeviceAuthError::PairingRequestExpired);
}

#[test]
fn test_06_revoked_pairing_rejected() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100006");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Tablet X", DeviceType::Tablet, None, None)
        .unwrap();

    // Revoke the pairing request
    service
        .revoke_pairing_request(&conn, &session_token, &pairing.pairing_request_id)
        .expect("Revoke pairing request");

    let err = service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap_err();
    assert_eq!(err, DeviceAuthError::PairingRequestRevoked);
}

#[test]
fn test_07_consumed_pairing_cannot_be_reused() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100007");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Dispatch PC", DeviceType::Desktop, None, None)
        .unwrap();

    service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap();

    // First consumption succeeds
    let (dev, ent) = service
        .consume_pairing_request(&conn, &pairing.pairing_request_id, &pairing.pairing_token, None)
        .unwrap();
    assert_eq!(dev.status, DeviceStatus::Active);
    assert_eq!(ent.state, DeviceEntitlementState::Active);

    // Replay attempt fails immediately
    let replay_err = service
        .consume_pairing_request(&conn, &pairing.pairing_request_id, &pairing.pairing_token, None)
        .unwrap_err();
    assert_eq!(replay_err, DeviceAuthError::PairingRequestAlreadyConsumed);
}

#[test]
fn test_08_failed_attempt_limit_works() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100008");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Mobile Scanner", DeviceType::Mobile, None, None)
        .unwrap();

    // Fail 4 times
    for remaining in (1..=4).rev() {
        let err = service
            .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some("999999"))
            .unwrap_err();
        match err {
            DeviceAuthError::InvalidPairingPin { remaining_attempts } => {
                assert_eq!(remaining_attempts, remaining);
            }
            other => panic!("Unexpected error: {:?}", other),
        }
    }

    // 5th attempt exhausts limits
    let final_err = service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some("999999"))
        .unwrap_err();
    assert_eq!(final_err, DeviceAuthError::PairingAttemptsExceeded);

    // Subsequent correct attempt is rejected because challenge was invalidated
    let subsequent_err = service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap_err();
    assert_eq!(subsequent_err, DeviceAuthError::PairingRequestExpired);
}

#[test]
fn test_09_correct_owner_admin_can_approve() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100009");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Checkout PC 2", DeviceType::Desktop, None, None)
        .unwrap();

    let approved = service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .expect("Admin approval");

    assert_eq!(approved.status, PairingRequestStatus::Approved);
    assert!(approved.approved_by_user_id.is_some());
    assert!(approved.approved_at.is_some());
}

#[test]
fn test_10_unauthorized_employee_cannot_approve() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, admin_session_token, bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100010");

    let bu = id_service
        .get_business(&conn, &id_service.list_businesses_for_account(&conn, &acct_id).unwrap()[0].id)
        .unwrap();

    let (_emp_dev, emp_session_token) = seed_employee_session(
        &mut conn,
        &id_service,
        &auth_service,
        &acct_id,
        &bu.id,
        &admin_session_token,
        "+919811100011",
    );

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "New Register", DeviceType::Desktop, None, None)
        .unwrap();

    // Employee tries to approve
    let err = service
        .approve_pairing_request(&conn, &emp_session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap_err();

    match err {
        DeviceAuthError::PairingUnauthorized(msg) => {
            assert!(msg.contains("Only an account Owner or Administrator can approve"));
        }
        other => panic!("Expected PairingUnauthorized, got {:?}", other),
    }
}

#[test]
fn test_11_merchant_account_mismatch_rejected() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (_acct_1, _dev_1, session_1, _bu_1) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100012");
    let (acct_2, _dev_2, _session_2, _bu_2) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100013");

    // Pairing created under Account 2
    let pairing_2 = service
        .create_pairing_request(&conn, &acct_2, "Account 2 Device", DeviceType::Desktop, None, None)
        .unwrap();

    // Admin from Account 1 tries to approve Account 2's pairing request
    let err = service
        .approve_pairing_request(&conn, &session_1, &pairing_2.pairing_request_id, Some(&pairing_2.pairing_pin))
        .unwrap_err();

    assert_eq!(err, DeviceAuthError::DeviceAccountMismatch);
}

#[test]
fn test_12_device_created_after_successful_pairing() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100014");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Tablet POS Beta", DeviceType::Tablet, None, None)
        .unwrap();

    service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap();

    let (dev, ent) = service
        .consume_pairing_request(&conn, &pairing.pairing_request_id, &pairing.pairing_token, None)
        .unwrap();

    assert_eq!(dev.device_name, "Tablet POS Beta");
    assert_eq!(dev.device_type, DeviceType::Tablet);
    assert_eq!(dev.merchant_account_id, acct_id);
    assert_eq!(ent.device_id, dev.id);
}

#[test]
fn test_13_device_belongs_to_correct_merchant_account() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100015");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Floor Terminal 3", DeviceType::Desktop, None, None)
        .unwrap();

    service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap();

    let (dev, _ent) = service
        .consume_pairing_request(&conn, &pairing.pairing_request_id, &pairing.pairing_token, None)
        .unwrap();

    // Verify database row
    let stored_dev = id_service.get_device(&conn, &dev.id).unwrap();
    assert_eq!(stored_dev.merchant_account_id, acct_id);
}

#[test]
fn test_14_device_starts_active() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100016");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Counter Machine 4", DeviceType::Desktop, None, None)
        .unwrap();

    service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap();

    let (dev, _ent) = service
        .consume_pairing_request(&conn, &pairing.pairing_request_id, &pairing.pairing_token, None)
        .unwrap();

    assert_eq!(dev.status, DeviceStatus::Active);
}

#[test]
fn test_15_pairing_request_becomes_consumed() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100017");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Scanner Handheld", DeviceType::Mobile, None, None)
        .unwrap();

    service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap();

    let (dev, _ent) = service
        .consume_pairing_request(&conn, &pairing.pairing_request_id, &pairing.pairing_token, None)
        .unwrap();

    let req_after = service
        .get_pairing_request(&conn, &pairing.pairing_request_id)
        .unwrap();

    assert_eq!(req_after.status, PairingRequestStatus::Consumed);
    assert_eq!(req_after.consumed_device_id.as_deref(), Some(dev.id.as_str()));
    assert!(req_after.consumed_at.is_some());
}

// ================================================================================================
// DEVICE AUTHORIZATION TESTS (16 to 22)
// ================================================================================================

#[test]
fn test_16_active_device_accepted() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100018");

    // Session validation verifies active device
    let ctx = auth_service.validate_session(&conn, &session_token).unwrap();
    assert_eq!(ctx.device_id, admin_dev);

    // Entitlement check succeeds
    let ent = service.check_device_entitlement(&conn, &acct_id, &admin_dev).unwrap();
    assert_eq!(ent.state, DeviceEntitlementState::Active);
}

#[test]
fn test_17_revoked_device_rejected() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100019");

    // Pair a second device
    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Secondary POS", DeviceType::Desktop, None, None)
        .unwrap();
    service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap();
    let (secondary_dev, _ent) = service
        .consume_pairing_request(&conn, &pairing.pairing_request_id, &pairing.pairing_token, None)
        .unwrap();

    // Admin revokes the secondary device
    service
        .revoke_device(&conn, &session_token, &secondary_dev.id)
        .expect("Revoke secondary device");

    // Entitlement check is strictly rejected
    let ent_err = service
        .check_device_entitlement(&conn, &acct_id, &secondary_dev.id)
        .unwrap_err();
    assert_eq!(ent_err, DeviceAuthError::DeviceRevoked(secondary_dev.id.clone()));
}

#[test]
fn test_18_device_account_mismatch_rejected() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (_acct_1, admin_dev_1, _session_1, _bu_1) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100020");
    let (acct_2, _admin_dev_2, _session_2, _bu_2) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100021");

    // Checking device 1 against account 2 fails
    let err = service
        .check_device_entitlement(&conn, &acct_2, &admin_dev_1)
        .unwrap_err();
    assert_eq!(err, DeviceAuthError::DeviceAccountMismatch);
}

#[test]
fn test_19_unknown_device_rejected() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, _session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100022");

    let err = service
        .check_device_entitlement(&conn, &acct_id, "dev_non_existent_404")
        .unwrap_err();
    assert_eq!(err, DeviceAuthError::DeviceNotFound("dev_non_existent_404".to_string()));
}

#[test]
fn test_20_device_cannot_self_authorize() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, _session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100023");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Rogue Device", DeviceType::Desktop, None, None)
        .unwrap();

    // Trying to consume before admin approval fails
    let err = service
        .consume_pairing_request(&conn, &pairing.pairing_request_id, &pairing.pairing_token, None)
        .unwrap_err();

    match err {
        DeviceAuthError::PairingUnauthorized(msg) => {
            assert!(msg.contains("has not been approved"));
        }
        other => panic!("Expected PairingUnauthorized, got {:?}", other),
    }
}

#[test]
fn test_21_device_revocation_persists() {
    let temp_dir = std::env::temp_dir();
    let db_path = temp_dir.join(format!("merchant_revocation_test_{}.db", desktop_lib::device_auth::models::generate_pairing_pin()));
    let _ = std::fs::remove_file(&db_path);

    let (acct_id, target_dev_id, session_token) = {
        let mut conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        let id_service = IdentityService::new();
        let auth_service = test_auth_service();
        let device_service = DeviceAuthService::new();
        device_service.ensure_schema(&mut conn).unwrap();

        let (acct_id, _admin_dev, session_token, _bu_id) =
            seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100024");

        let pairing = device_service
            .create_pairing_request(&conn, &acct_id, "POS Terminal To Revoke", DeviceType::Desktop, None, None)
            .unwrap();
        device_service
            .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
            .unwrap();
        let (dev, _ent) = device_service
            .consume_pairing_request(&conn, &pairing.pairing_request_id, &pairing.pairing_token, None)
            .unwrap();

        // Revoke device
        device_service.revoke_device(&conn, &session_token, &dev.id).unwrap();

        (acct_id, dev.id, session_token)
    };

    // Reopen database from disk and verify persistence
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        let device_service = DeviceAuthService::new();

        let err = device_service
            .check_device_entitlement(&conn, &acct_id, &target_dev_id)
            .unwrap_err();
        assert_eq!(err, DeviceAuthError::DeviceRevoked(target_dev_id));
    }

    let _ = std::fs::remove_file(&db_path);
}

#[test]
fn test_22_revoked_device_sessions_rejected() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, admin_session, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100025");

    // Pair second device
    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Station B", DeviceType::Desktop, None, None)
        .unwrap();
    service
        .approve_pairing_request(&conn, &admin_session, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap();
    let (dev_b, _ent) = service
        .consume_pairing_request(&conn, &pairing.pairing_request_id, &pairing.pairing_token, None)
        .unwrap();

    // Authenticate a session on device B
    let req = auth_service
        .request_otp(&conn, "+919811100025", None, Some(&dev_b.id))
        .unwrap();
    let ctx_b = auth_service
        .verify_otp(&conn, "+919811100025", &req.test_otp.unwrap(), &dev_b.id, None)
        .unwrap();

    // Session is valid before revocation
    assert!(auth_service.validate_session(&conn, &ctx_b.session_token).is_ok());

    // Revoke device B
    service.revoke_device(&conn, &admin_session, &dev_b.id).unwrap();

    // Validating device B's session must now fail
    let val_err = auth_service.validate_session(&conn, &ctx_b.session_token).unwrap_err();
    match val_err {
        desktop_lib::auth_session::error::AuthSessionError::SessionRevoked
        | desktop_lib::auth_session::error::AuthSessionError::DeviceRevoked(_) => {
            // Success: Session immediately invalidated upon device revocation
        }
        other => panic!("Expected SessionRevoked or DeviceRevoked, got {:?}", other),
    }
}

// ================================================================================================
// ENTITLEMENT TESTS (23 to 27)
// ================================================================================================

#[test]
fn test_23_active_device_receives_device_authorization_access() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100026");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Floor Terminal", DeviceType::Desktop, None, None)
        .unwrap();
    service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap();
    let (dev, ent) = service
        .consume_pairing_request(&conn, &pairing.pairing_request_id, &pairing.pairing_token, None)
        .unwrap();

    assert_eq!(ent.source, DeviceEntitlementSource::DeviceAuthorization);
    assert_eq!(ent.state, DeviceEntitlementState::Active);

    let checked = service.check_device_entitlement(&conn, &acct_id, &dev.id).unwrap();
    assert_eq!(checked.source, DeviceEntitlementSource::DeviceAuthorization);
    assert_eq!(checked.state, DeviceEntitlementState::Active);
}

#[test]
fn test_24_revoked_access_rejected() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100027");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Cash Desk 5", DeviceType::Desktop, None, None)
        .unwrap();
    service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap();
    let (dev, _ent) = service
        .consume_pairing_request(&conn, &pairing.pairing_request_id, &pairing.pairing_token, None)
        .unwrap();

    // Revoke access
    service.revoke_device(&conn, &session_token, &dev.id).unwrap();

    let err = service.check_device_entitlement(&conn, &acct_id, &dev.id).unwrap_err();
    assert_eq!(err, DeviceAuthError::DeviceRevoked(dev.id));
}

#[test]
fn test_25_expired_access_rejected() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100028");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Temp Tablet", DeviceType::Tablet, None, None)
        .unwrap();
    service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap();
    let (dev, ent) = service
        .consume_pairing_request(&conn, &pairing.pairing_request_id, &pairing.pairing_token, None)
        .unwrap();

    // Set expiration in past
    conn.execute(
        "UPDATE device_access_entitlements SET expires_at = '2020-01-01T00:00:00.000Z' WHERE id = ?1",
        rusqlite::params![ent.id],
    )
    .unwrap();

    let err = service.check_device_entitlement(&conn, &acct_id, &dev.id).unwrap_err();
    assert_eq!(err, DeviceAuthError::EntitlementExpired(dev.id));
}

#[test]
fn test_26_entitlement_cannot_be_created_for_another_merchant_account() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (_acct_1, admin_dev_1, session_1, _bu_1) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100029");
    let (acct_2, _dev_2, _session_2, _bu_2) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100030");

    // Attempting to pair a device under acct_2 using session from acct_1 is rejected
    let pairing_2 = service
        .create_pairing_request(&conn, &acct_2, "Device Acct 2", DeviceType::Desktop, None, None)
        .unwrap();

    let err = service
        .approve_pairing_request(&conn, &session_1, &pairing_2.pairing_request_id, Some(&pairing_2.pairing_pin))
        .unwrap_err();
    assert_eq!(err, DeviceAuthError::DeviceAccountMismatch);
}

#[test]
fn test_27_entitlement_cannot_bypass_device_authorization() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100031");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Strict Security Test", DeviceType::Desktop, None, None)
        .unwrap();
    service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap();
    let (dev, ent) = service
        .consume_pairing_request(&conn, &pairing.pairing_request_id, &pairing.pairing_token, None)
        .unwrap();

    // Revoke the underlying physical device directly in DB, but leave entitlement ACTIVE
    conn.execute(
        "UPDATE devices SET status = 'REVOKED' WHERE id = ?1",
        rusqlite::params![dev.id],
    )
    .unwrap();

    // Entitlement check MUST still reject access because device status is REVOKED
    let err = service.check_device_entitlement(&conn, &acct_id, &dev.id).unwrap_err();
    assert_eq!(err, DeviceAuthError::DeviceRevoked(dev.id));
}

// ================================================================================================
// AUDIT TESTS (28 to 32)
// ================================================================================================

#[test]
fn test_28_pairing_creation_audited() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, _session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100032");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Audit Test Dev", DeviceType::Desktop, None, None)
        .unwrap();

    let mut stmt = conn
        .prepare("SELECT action, entity_type, entity_id FROM audit_logs WHERE action = 'PAIRING_REQUEST_CREATED'")
        .unwrap();
    let (action, entity_type, entity_id): (String, String, String) = stmt
        .query_row([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap();

    assert_eq!(action, "PAIRING_REQUEST_CREATED");
    assert_eq!(entity_type, "pairing_requests");
    assert_eq!(entity_id, pairing.pairing_request_id);
}

#[test]
fn test_29_pairing_approval_audited() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100033");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Audit Test Dev 2", DeviceType::Desktop, None, None)
        .unwrap();

    service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap();

    let mut stmt = conn
        .prepare("SELECT action, entity_type, entity_id FROM audit_logs WHERE action = 'PAIRING_REQUEST_APPROVED'")
        .unwrap();
    let (action, entity_type, entity_id): (String, String, String) = stmt
        .query_row([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap();

    assert_eq!(action, "PAIRING_REQUEST_APPROVED");
    assert_eq!(entity_type, "pairing_requests");
    assert_eq!(entity_id, pairing.pairing_request_id);
}

#[test]
fn test_30_device_registration_audited() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100034");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Audit Test Dev 3", DeviceType::Desktop, None, None)
        .unwrap();
    service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap();
    let (dev, _ent) = service
        .consume_pairing_request(&conn, &pairing.pairing_request_id, &pairing.pairing_token, None)
        .unwrap();

    let mut stmt = conn
        .prepare("SELECT action, entity_type, entity_id FROM audit_logs WHERE action = 'DEVICE_REGISTERED'")
        .unwrap();
    let (action, entity_type, entity_id): (String, String, String) = stmt
        .query_row([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap();

    assert_eq!(action, "DEVICE_REGISTERED");
    assert_eq!(entity_type, "devices");
    assert_eq!(entity_id, dev.id);
}

#[test]
fn test_31_device_revocation_audited() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100035");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Audit Test Dev 4", DeviceType::Desktop, None, None)
        .unwrap();
    service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap();
    let (dev, _ent) = service
        .consume_pairing_request(&conn, &pairing.pairing_request_id, &pairing.pairing_token, None)
        .unwrap();

    service.revoke_device(&conn, &session_token, &dev.id).unwrap();

    let mut stmt = conn
        .prepare("SELECT action, entity_type, entity_id FROM audit_logs WHERE action = 'DEVICE_REVOKED'")
        .unwrap();
    let (action, entity_type, entity_id): (String, String, String) = stmt
        .query_row([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap();

    assert_eq!(action, "DEVICE_REVOKED");
    assert_eq!(entity_type, "devices");
    assert_eq!(entity_id, dev.id);
}

#[test]
fn test_32_access_changes_audited() {
    let (mut conn, service, id_service, auth_service) = setup_device_auth_db();
    let (acct_id, _admin_dev, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100036");

    let pairing = service
        .create_pairing_request(&conn, &acct_id, "Audit Test Dev 5", DeviceType::Desktop, None, None)
        .unwrap();
    service
        .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
        .unwrap();
    let (dev, ent) = service
        .consume_pairing_request(&conn, &pairing.pairing_request_id, &pairing.pairing_token, None)
        .unwrap();

    // Verify DEVICE_ACCESS_GRANTED audit event
    let count_granted: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM audit_logs WHERE action = 'DEVICE_ACCESS_GRANTED' AND entity_id = ?1",
            rusqlite::params![ent.id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count_granted, 1);

    // Revoke device and verify DEVICE_ACCESS_REVOKED audit event
    service.revoke_device(&conn, &session_token, &dev.id).unwrap();

    let count_revoked: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM audit_logs WHERE action = 'DEVICE_ACCESS_REVOKED' AND entity_id = ?1",
            rusqlite::params![dev.id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count_revoked, 1);
}

// ================================================================================================
// CONCURRENCY & RACE SAFETY TESTS
// ================================================================================================

#[test]
fn test_33_concurrent_pairing_consumption_single_winner() {
    let temp_dir = std::env::temp_dir();
    let db_path = temp_dir.join(format!("merchant_race_test_{}.db", desktop_lib::device_auth::models::generate_pairing_pin()));
    let _ = std::fs::remove_file(&db_path);

    let (acct_id, req_id, token) = {
        let mut conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        let id_service = IdentityService::new();
        let auth_service = test_auth_service();
        let device_service = DeviceAuthService::new();
        device_service.ensure_schema(&mut conn).unwrap();

        let (acct_id, _admin_dev, session_token, _bu_id) =
            seed_admin_and_merchant_environment(&mut conn, &id_service, &auth_service, "+919811100037");

        let pairing = device_service
            .create_pairing_request(&conn, &acct_id, "Concurrency Test Device", DeviceType::Desktop, None, None)
            .unwrap();
        device_service
            .approve_pairing_request(&conn, &session_token, &pairing.pairing_request_id, Some(&pairing.pairing_pin))
            .unwrap();

        (acct_id, pairing.pairing_request_id, pairing.pairing_token)
    };

    let mut handles = Vec::new();
    for thread_idx in 0..10 {
        let p_path = db_path.clone();
        let r_id = req_id.clone();
        let t_tok = token.clone();
        let h = thread::spawn(move || {
            let conn = Connection::open(&p_path).unwrap();
            conn.pragma_update(None, "busy_timeout", 5000).unwrap();
            let device_service = DeviceAuthService::new();
            let custom_dev_id = format!("dev_concurrent_winner_{}", thread_idx);
            device_service.consume_pairing_request(&conn, &r_id, &t_tok, Some(&custom_dev_id))
        });
        handles.push(h);
    }

    let mut successes = 0;
    let mut already_consumed_errors = 0;

    for h in handles {
        let res = h.join().unwrap();
        match res {
            Ok(_) => successes += 1,
            Err(DeviceAuthError::PairingRequestAlreadyConsumed) => already_consumed_errors += 1,
            Err(other) => panic!("Unexpected concurrent error: {:?}", other),
        }
    }

    // STRICT INVARIANT: Exactly one successful consumption, exactly nine rejected
    assert_eq!(successes, 1, "Exactly one thread must successfully consume the pairing request");
    assert_eq!(already_consumed_errors, 9, "All racing threads must be rejected as already consumed");

    let _ = std::fs::remove_file(&db_path);
}

// ================================================================================================
// IPC COMMANDS END-TO-END VERIFICATION
// ================================================================================================

#[test]
fn test_34_device_auth_ipc_commands_end_to_end() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    let db_manager = DatabaseManager::open_in_memory().unwrap();

    let id_service = IdentityService::new();
    let auth_service = test_auth_service();
    let dev_service = DeviceAuthService::new();

    db_manager
        .with_connection(|c| {
            dev_service.ensure_schema(c)?;
            Ok(())
        })
        .unwrap();

    let (acct_id, _admin_dev, session_token, _bu) = db_manager
        .with_connection(|c| {
            Ok(seed_admin_and_merchant_environment(c, &id_service, &auth_service, "+919811100038"))
        })
        .unwrap();

    // 1. IPC Create pairing request
    let create_input = CreatePairingRequestInput {
        merchant_account_id: acct_id.clone(),
        target_device_name: "POS Terminal Gamma".to_string(),
        target_device_type: DeviceType::Desktop,
        target_device_fingerprint: Some("fp_gamma_123".to_string()),
    };
    let created = device_create_pairing_request_inner(&db_manager, create_input).unwrap();
    assert_eq!(created.target_device_name, "POS Terminal Gamma");

    // 2. IPC Get pairing request
    let fetched = device_get_pairing_request_inner(&db_manager, &created.pairing_request_id).unwrap();
    assert_eq!(fetched.status, PairingRequestStatus::Pending);

    // 3. IPC Approve pairing request
    let approve_input = ApprovePairingRequestInput {
        session_token: session_token.clone(),
        pairing_request_id: created.pairing_request_id.clone(),
        pairing_pin: Some(created.pairing_pin.clone()),
    };
    let approved = device_approve_pairing_request_inner(&db_manager, approve_input).unwrap();
    assert_eq!(approved.status, PairingRequestStatus::Approved);

    // 4. IPC Consume pairing request
    let consume_input = ConsumePairingRequestInput {
        pairing_request_id: created.pairing_request_id.clone(),
        pairing_token: created.pairing_token.clone(),
    };
    let ent = device_consume_pairing_request_inner(&db_manager, consume_input).unwrap();
    assert_eq!(ent.state, DeviceEntitlementState::Active);

    // 5. IPC List merchant devices
    let list_input = ListMerchantDevicesInput {
        merchant_account_id: acct_id.clone(),
    };
    let devices = device_list_merchant_devices_inner(&db_manager, list_input).unwrap();
    assert!(devices.iter().any(|d| d.device_name == "POS Terminal Gamma"));

    // 6. IPC Revoke device
    let revoke_input = RevokeDeviceInput {
        session_token: session_token.clone(),
        device_id: ent.device_id.clone(),
    };
    device_revoke_device_inner(&db_manager, revoke_input).unwrap();

    // 7. IPC Check entitlement after revocation
    let check_input = desktop_lib::device_auth::commands::CheckDeviceEntitlementInput {
        merchant_account_id: acct_id,
        device_id: ent.device_id,
    };
    let check_res = desktop_lib::device_auth::commands::device_check_entitlement_inner(&db_manager, check_input);
    assert!(check_res.is_err(), "Revoked device must be rejected by check_entitlement");
}

#[test]
fn test_35_multi_device_pairing_and_mobile_device_authorization() {
    let (mut conn, device_auth, identity, auth) = setup_device_auth_db();
    let (acct_id, admin_dev_id, session_token, _bu_id) =
        seed_admin_and_merchant_environment(&mut conn, &identity, &auth, "+919876543210");

    // 1. Verify the initial Windows Desktop terminal is active
    let check_desktop = device_auth.check_device_entitlement(&conn, &acct_id, &admin_dev_id).unwrap();
    assert_eq!(check_desktop.state, DeviceEntitlementState::Active);

    // 2. Authorize an Android Smartphone terminal via Pairing
    let pair_mobile = device_auth
        .create_pairing_request(&conn, &acct_id, "Manager Android Phone", DeviceType::Mobile, None, None)
        .expect("Create mobile pairing request");
    assert_eq!(pair_mobile.target_device_name, "Manager Android Phone");

    device_auth
        .approve_pairing_request(&conn, &session_token, &pair_mobile.pairing_request_id, Some(&pair_mobile.pairing_pin))
        .expect("Approve mobile pairing");

    let (dev_mobile, ent_mobile) = device_auth
        .consume_pairing_request(&conn, &pair_mobile.pairing_request_id, &pair_mobile.pairing_token, None)
        .expect("Consume mobile pairing");
    assert_eq!(dev_mobile.device_type, DeviceType::Mobile);
    assert_eq!(ent_mobile.state, DeviceEntitlementState::Active);
    assert_ne!(dev_mobile.id, admin_dev_id, "Mobile and Desktop must have distinct device IDs");

    // 3. Authorize an Android Tablet terminal via Pairing
    let pair_tablet = device_auth
        .create_pairing_request(&conn, &acct_id, "Floor Android Tablet", DeviceType::Tablet, None, None)
        .expect("Create tablet pairing request");
    assert_eq!(pair_tablet.target_device_name, "Floor Android Tablet");

    device_auth
        .approve_pairing_request(&conn, &session_token, &pair_tablet.pairing_request_id, Some(&pair_tablet.pairing_pin))
        .expect("Approve tablet pairing");

    let (dev_tablet, ent_tablet) = device_auth
        .consume_pairing_request(&conn, &pair_tablet.pairing_request_id, &pair_tablet.pairing_token, None)
        .expect("Consume tablet pairing");
    assert_eq!(dev_tablet.device_type, DeviceType::Tablet);
    assert_eq!(ent_tablet.state, DeviceEntitlementState::Active);
    assert_ne!(dev_tablet.id, dev_mobile.id, "Tablet and Mobile must have distinct device IDs");

    // 4. Verify all 3 devices belong to the same merchant account
    let devices_list = device_auth.list_merchant_devices(&conn, &acct_id).unwrap();
    assert_eq!(devices_list.len(), 3);
    assert!(devices_list.iter().any(|d| d.device_type == DeviceType::Desktop));
    assert!(devices_list.iter().any(|d| d.device_type == DeviceType::Mobile));
    assert!(devices_list.iter().any(|d| d.device_type == DeviceType::Tablet));

    // 5. Revoking the mobile phone device must NOT impact the desktop or tablet
    device_auth
        .revoke_device(&conn, &session_token, &dev_mobile.id)
        .expect("Revoke mobile device");

    let check_mobile = device_auth.check_device_entitlement(&conn, &acct_id, &dev_mobile.id);
    assert!(check_mobile.is_err(), "Revoked mobile phone must be denied");

    let check_desktop_after = device_auth.check_device_entitlement(&conn, &acct_id, &admin_dev_id).unwrap();
    assert_eq!(check_desktop_after.state, DeviceEntitlementState::Active, "Desktop must remain active");

    let check_tablet = device_auth.check_device_entitlement(&conn, &acct_id, &dev_tablet.id).unwrap();
    assert_eq!(check_tablet.state, DeviceEntitlementState::Active, "Tablet must remain active");

    // 6. Cross-account merchant isolation check
    let (other_acct, _, _, _) =
        seed_admin_and_merchant_environment(&mut conn, &identity, &auth, "+919876543299");
    let cross_check = device_auth.check_device_entitlement(&conn, &other_acct, &admin_dev_id);
    assert!(cross_check.is_err(), "Cross-merchant device access must be rejected");
}
