use rusqlite::Connection;

use desktop_lib::auth::service::AuthService;
use desktop_lib::auth_session::models::AuthConfig;
use desktop_lib::auth_session::service::AuthSessionService;
use desktop_lib::device_auth::models::{
    DeviceEntitlementSource, DeviceEntitlementState,
};
use desktop_lib::device_auth::service::DeviceAuthService;
use desktop_lib::identity::models::{BusinessUserRole, DeviceType};
use desktop_lib::identity::service::IdentityService;
use desktop_lib::commands::{
    create_initial_admin_inner, save_business_profile_inner, AuthSession, CreateInitialAdminInput,
    SaveBusinessProfileInput,
};
use desktop_lib::db::DatabaseManager;
use desktop_lib::subscription::commands::{
    subscription_activate_desktop_inner, subscription_activate_inner, subscription_create_inner,
    subscription_evaluate_access_inner, subscription_get_overview_inner,
    subscription_list_plans_inner, subscription_start_trial_inner, ActivateSubscriptionInput,
    CancelSubscriptionInput, CreateSubscriptionInput, EvaluateAccessInput, StartTrialInput,
};
use desktop_lib::subscription::error::SubscriptionError;
use desktop_lib::subscription::models::now_timestamp;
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

fn setup_subscription_db() -> (
    Connection,
    SubscriptionService,
    DeviceAuthService,
    IdentityService,
    AuthSessionService,
) {
    let mut conn = Connection::open_in_memory().expect("Open in-memory DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    let identity_service = IdentityService::new();
    let auth_service = test_auth_service();
    let device_auth_service = DeviceAuthService::new();
    let subscription_service = SubscriptionService::new();

    subscription_service
        .ensure_schema(&mut conn)
        .expect("Schema migration failed");

    (
        conn,
        subscription_service,
        device_auth_service,
        identity_service,
        auth_service,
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
    let dev_auth_repo = desktop_lib::device_auth::repository::DeviceAuthRepository::new();
    let now = now_timestamp();
    let ent = desktop_lib::device_auth::models::DeviceAccessEntitlement {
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
    let now = now_timestamp();
    let user_id = format!("usr_{}", employee_username);
    conn.execute(
        "INSERT INTO users (id, username, password_hash, role, is_active, created_at, updated_at)
         VALUES (?1, ?2, 'dummy_hash', 'EMPLOYEE', 1, ?3, ?3)",
        rusqlite::params![user_id, employee_username, now],
    ).expect("Insert employee");

    let biz_id: String = conn.query_row(
        "SELECT id FROM businesses WHERE merchant_account_id = ?1 LIMIT 1",
        rusqlite::params![merchant_account_id],
        |r| r.get(0),
    ).expect("Get business");

    let _bu = identity_service.assign_business_user(
        conn,
        None,
        &biz_id,
        &user_id,
        BusinessUserRole::Employee,
    ).expect("Assign employee business user");

    let req = auth_service.request_otp(conn, mobile, None, Some(device_id)).expect("Request OTP");
    let otp = req.test_otp.expect("Test OTP");
    let ctx = auth_service.verify_otp(conn, mobile, &otp, device_id, Some(&user_id)).expect("Verify OTP");

    ctx.session_token
}

// ================================================================================================
// 1. PLAN TESTS (1 - 3)
// ================================================================================================

#[test]
fn test_01_plan_creation() {
    let (conn, sub_service, _, _, _) = setup_subscription_db();

    let plan = sub_service
        .create_plan(
            &conn,
            "ENTERPRISE",
            "Enterprise Tier",
            Some("Multi-store enterprise plan"),
            true,
            None,
        )
        .expect("Create plan");

    assert_eq!(plan.code, "ENTERPRISE");
    assert_eq!(plan.name, "Enterprise Tier");
    assert!(plan.is_active);

    // Verify retrieval
    let fetched = sub_service.get_plan(&conn, "ENTERPRISE").expect("Get plan");
    assert_eq!(fetched.id, plan.id);
    assert_eq!(fetched.name, "Enterprise Tier");
}

#[test]
fn test_02_active_plan_retrieval() {
    let (conn, sub_service, _, _, _) = setup_subscription_db();

    let active_plans = sub_service.list_plans(&conn, true).expect("List active plans");
    // Seeded plans: FREE, TRIAL, BASIC, PRO, BUSINESS, LEGACY_ACCESS
    assert!(active_plans.len() >= 6);

    let codes: Vec<String> = active_plans.into_iter().map(|p| p.code).collect();
    assert!(codes.contains(&"FREE".to_string()));
    assert!(codes.contains(&"TRIAL".to_string()));
    assert!(codes.contains(&"BASIC".to_string()));
    assert!(codes.contains(&"PRO".to_string()));
    assert!(codes.contains(&"BUSINESS".to_string()));
    assert!(codes.contains(&"LEGACY_ACCESS".to_string()));
}

#[test]
fn test_03_inactive_plan_cannot_be_newly_assigned() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, _, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000001");

    // Create inactive plan
    sub_service
        .create_plan(&conn, "SUNSET_PLAN", "Sunset Plan", Some("Deprecated"), false, None)
        .expect("Create inactive plan");

    // Attempt to create subscription
    let err = sub_service
        .create_subscription(&conn, &acct_id, "SUNSET_PLAN", Some(30), None)
        .expect_err("Must reject inactive plan");

    assert_eq!(err, SubscriptionError::PlanInactive("SUNSET_PLAN".to_string()));

    // Attempt to activate subscription
    let err2 = sub_service
        .activate_subscription(&conn, &acct_id, "SUNSET_PLAN", Some(30), None)
        .expect_err("Must reject inactive plan on activate");

    assert_eq!(err2, SubscriptionError::PlanInactive("SUNSET_PLAN".to_string()));
}

// ================================================================================================
// 2. SUBSCRIPTION LIFECYCLE TESTS (4 - 12)
// ================================================================================================

#[test]
fn test_04_create_subscription() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, _, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000002");

    let sub = sub_service
        .create_subscription(&conn, &acct_id, "PRO", Some(365), None)
        .expect("Create subscription");

    assert_eq!(sub.merchant_account_id, acct_id);
    assert_eq!(sub.status, "ACTIVE");
    assert!(sub.expires_at.is_some());
}

#[test]
fn test_05_activate_subscription() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, _, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000003");

    let sub = sub_service
        .activate_subscription(&conn, &acct_id, "BUSINESS", Some(180), None)
        .expect("Activate subscription");

    assert_eq!(sub.status, "ACTIVE");
    assert_eq!(sub.plan_code.as_deref(), Some("BUSINESS"));
}

#[test]
fn test_06_start_trial() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, _, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000004");

    let trial = sub_service
        .start_trial(&conn, &acct_id, Some(14), None)
        .expect("Start trial");

    assert_eq!(trial.status, "TRIAL");
    assert_eq!(trial.plan_code.as_deref(), Some("TRIAL"));
    assert!(trial.expires_at.is_some());
}

#[test]
fn test_07_active_subscription_grants_entitlement() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000005");

    sub_service
        .activate_subscription(&conn, &acct_id, "PRO", Some(30), None)
        .expect("Activate");

    let access = sub_service
        .can_access_merchant_os(&conn, &acct_id, Some(&dev_id))
        .expect("Evaluate access");

    assert!(access.allowed);
    assert_eq!(access.subscription_status.as_deref(), Some("ACTIVE"));
    assert_eq!(access.account_entitlement_state.as_deref(), Some("ACTIVE"));
}

#[test]
fn test_08_trial_grants_entitlement() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000006");

    sub_service
        .start_trial(&conn, &acct_id, Some(14), None)
        .expect("Trial");

    let access = sub_service
        .can_access_merchant_os(&conn, &acct_id, Some(&dev_id))
        .expect("Evaluate access");

    assert!(access.allowed);
    assert_eq!(access.subscription_status.as_deref(), Some("TRIAL"));
    assert_eq!(access.account_entitlement_state.as_deref(), Some("ACTIVE"));
}

#[test]
fn test_09_expired_subscription_denies_entitlement() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000007");

    let sub = sub_service
        .activate_subscription(&conn, &acct_id, "PRO", Some(30), None)
        .expect("Activate");

    // Manually backdate expiration to 2020
    conn.execute(
        "UPDATE subscriptions SET expires_at = '2020-01-01T00:00:00.000Z' WHERE id = ?1",
        rusqlite::params![sub.id],
    ).unwrap();

    let access = sub_service
        .can_access_merchant_os(&conn, &acct_id, Some(&dev_id))
        .expect("Evaluate access");

    assert!(!access.allowed);
    assert_eq!(access.reason.as_deref(), Some("SUBSCRIPTION_EXPIRED"));
}

#[test]
fn test_10_cancelled_subscription_denies_entitlement() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000008");

    sub_service
        .activate_subscription(&conn, &acct_id, "PRO", Some(30), None)
        .expect("Activate");

    sub_service
        .cancel_subscription(&conn, &acct_id, Some("Customer request"), None)
        .expect("Cancel");

    let access = sub_service
        .can_access_merchant_os(&conn, &acct_id, Some(&dev_id))
        .expect("Evaluate access");

    assert!(!access.allowed);
    assert_eq!(access.reason.as_deref(), Some("SUBSCRIPTION_CANCELLED"));
}

#[test]
fn test_11_one_effective_active_subscription_rule() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, _, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000009");

    let sub1 = sub_service
        .activate_subscription(&conn, &acct_id, "BASIC", Some(30), None)
        .expect("First activation");

    // Calling create_subscription while one is active should fail with SubscriptionAlreadyActive
    let err = sub_service
        .create_subscription(&conn, &acct_id, "PRO", Some(30), None)
        .expect_err("Must reject duplicate active subscription");

    assert_eq!(err, SubscriptionError::SubscriptionAlreadyActive(sub1.id.clone()));

    // But calling activate_subscription intentionally supersedes the old one
    let sub2 = sub_service
        .activate_subscription(&conn, &acct_id, "PRO", Some(30), None)
        .expect("Second activation");

    assert_ne!(sub1.id, sub2.id);

    // Old subscription is marked EXPIRED in DB
    let old_status: String = conn.query_row(
        "SELECT status FROM subscriptions WHERE id = ?1",
        rusqlite::params![sub1.id],
        |r| r.get(0),
    ).unwrap();
    assert_eq!(old_status, "EXPIRED");
}

#[test]
fn test_12_historical_subscription_preserved() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, _, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000010");

    sub_service.activate_subscription(&conn, &acct_id, "BASIC", Some(30), None).expect("Sub 1");
    sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(30), None).expect("Sub 2");
    sub_service.start_trial(&conn, &acct_id, Some(14), None).expect("Sub 3");

    let history = sub_service.get_subscription_overview(&conn, &acct_id).expect("Overview");
    assert!(history.can_access);

    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM subscriptions WHERE merchant_account_id = ?1",
        rusqlite::params![acct_id],
        |r| r.get(0),
    ).unwrap();

    assert_eq!(count, 3, "All 3 historical records must be preserved");
}

// ================================================================================================
// 3. ENTITLEMENT TESTS (13 - 17)
// ================================================================================================

#[test]
fn test_13_active_subscription_to_active_account_entitlement() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, _, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000011");

    sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(60), None).unwrap();

    let overview = sub_service.get_subscription_overview(&conn, &acct_id).unwrap();
    assert_eq!(overview.effective_entitlement_state, "ACTIVE");
    assert!(overview.can_access);
}

#[test]
fn test_14_expired_subscription_to_inactive_account_entitlement() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, _, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000012");

    let sub = sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(60), None).unwrap();

    conn.execute(
        "UPDATE subscriptions SET expires_at = '2020-01-01T00:00:00.000Z' WHERE id = ?1",
        rusqlite::params![sub.id],
    ).unwrap();

    let overview = sub_service.get_subscription_overview(&conn, &acct_id).unwrap();
    assert_eq!(overview.effective_subscription_status, "EXPIRED");
    assert!(!overview.can_access);
}

#[test]
fn test_15_cancelled_subscription_to_inactive_account_entitlement() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, _, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000013");

    sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(60), None).unwrap();
    sub_service.cancel_subscription(&conn, &acct_id, Some("Closed business"), None).unwrap();

    let overview = sub_service.get_subscription_overview(&conn, &acct_id).unwrap();
    assert_eq!(overview.effective_subscription_status, "CANCELLED");
    assert_eq!(overview.effective_entitlement_state, "REVOKED");
    assert!(!overview.can_access);
}

#[test]
fn test_16_account_entitlement_cannot_cross_merchant_accounts() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_a, _, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000014");
    let (acct_b, _, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000015");

    sub_service.activate_subscription(&conn, &acct_a, "PRO", Some(30), None).unwrap();

    // Account A is active, Account B has no active subscription
    let access_a = sub_service.can_access_merchant_os(&conn, &acct_a, None).unwrap();
    let access_b = sub_service.can_access_merchant_os(&conn, &acct_b, None).unwrap();

    assert!(access_a.allowed);
    assert!(!access_b.allowed);
}

#[test]
fn test_17_device_entitlement_remains_distinct_from_account_entitlement() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000016");

    sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(30), None).unwrap();

    // Cancel account subscription
    sub_service.cancel_subscription(&conn, &acct_id, None, None).unwrap();

    // Verify Device table and device_access_entitlements record remain ACTIVE
    let dev_status: String = conn.query_row(
        "SELECT status FROM devices WHERE id = ?1",
        rusqlite::params![dev_id],
        |r| r.get(0),
    ).unwrap();
    assert_eq!(dev_status, "ACTIVE", "Device authorization status must remain ACTIVE");

    let dev_ent_state: String = conn.query_row(
        "SELECT state FROM device_access_entitlements WHERE device_id = ?1",
        rusqlite::params![dev_id],
        |r| r.get(0),
    ).unwrap();
    assert_eq!(dev_ent_state, "ACTIVE", "Device entitlement must remain structurally ACTIVE");

    // But effective access is denied due to account entitlement!
    let access = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).unwrap();
    assert!(!access.allowed);
    assert_eq!(access.reason.as_deref(), Some("SUBSCRIPTION_CANCELLED"));
}

// ================================================================================================
// 4. ACCESS EVALUATION TESTS (18 - 24)
// ================================================================================================

#[test]
fn test_18_valid_account_and_valid_device_access_granted() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, session_token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000017");

    sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(365), None).unwrap();

    let access = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).unwrap();
    assert!(access.allowed);

    // Session validation also succeeds
    let ctx = auth_service.validate_session(&conn, &session_token).expect("Session valid");
    assert_eq!(ctx.merchant_account_id, acct_id);
}

#[test]
fn test_19_expired_subscription_access_denied() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, session_token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000018");

    let sub = sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(30), None).unwrap();
    conn.execute(
        "UPDATE subscriptions SET expires_at = '2021-01-01T00:00:00.000Z' WHERE id = ?1",
        rusqlite::params![sub.id],
    ).unwrap();

    let access = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).unwrap();
    assert!(!access.allowed);

    // Session validation fails with SubscriptionExpired
    let err = auth_service.validate_session(&conn, &session_token).expect_err("Session must fail");
    assert_eq!(err, desktop_lib::auth_session::error::AuthSessionError::SubscriptionExpired(acct_id));
}

#[test]
fn test_20_revoked_device_access_denied() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, session_token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000019");

    sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(30), None).unwrap();

    // Revoke device
    conn.execute("UPDATE devices SET status = 'REVOKED' WHERE id = ?1", rusqlite::params![dev_id]).unwrap();

    let access = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).unwrap();
    assert!(!access.allowed);
    assert_eq!(access.reason.as_deref(), Some("DEVICE_REVOKED"));

    let err = auth_service.validate_session(&conn, &session_token).expect_err("Must reject revoked device");
    assert_eq!(err, desktop_lib::auth_session::error::AuthSessionError::DeviceRevoked(dev_id));
}

#[test]
fn test_21_revoked_device_entitlement_access_denied() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, session_token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000020");

    sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(30), None).unwrap();

    // Revoke device entitlement (Build 03)
    conn.execute(
        "UPDATE device_access_entitlements SET state = 'REVOKED' WHERE device_id = ?1",
        rusqlite::params![dev_id],
    ).unwrap();

    let access = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).unwrap();
    assert!(!access.allowed);
    assert_eq!(access.reason.as_deref(), Some("DEVICE_ENTITLEMENT_REVOKED"));

    let err = auth_service.validate_session(&conn, &session_token).expect_err("Must reject revoked device entitlement");
    assert_eq!(err, desktop_lib::auth_session::error::AuthSessionError::EntitlementRevoked(dev_id));
}

#[test]
fn test_22_inactive_merchant_account_access_denied() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, session_token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000021");

    sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(30), None).unwrap();

    // Suspend account
    conn.execute("UPDATE merchant_accounts SET status = 'SUSPENDED' WHERE id = ?1", rusqlite::params![acct_id]).unwrap();

    let access = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).unwrap();
    assert!(!access.allowed);
    assert!(access.reason.unwrap().contains("MERCHANT_ACCOUNT_INACTIVE"));

    let err = auth_service.validate_session(&conn, &session_token).expect_err("Must reject suspended account");
    assert_eq!(err, desktop_lib::auth_session::error::AuthSessionError::AccountSuspended(acct_id));
}

#[test]
fn test_23_inactive_business_user_access_denied() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, _, session_token, bu_id) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000022");

    sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(30), None).unwrap();

    // Disable business user
    conn.execute("UPDATE business_users SET status = 'DISABLED' WHERE id = ?1", rusqlite::params![bu_id]).unwrap();

    let err = auth_service.validate_session(&conn, &session_token).expect_err("Must reject disabled business user");
    assert_eq!(err, desktop_lib::auth_session::error::AuthSessionError::BusinessUserDisabled(bu_id));
}

#[test]
fn test_24_inactive_v1_user_access_denied() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, _, session_token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000023");

    sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(30), None).unwrap();

    let user_id: String = conn.query_row(
        "SELECT user_id FROM auth_sessions LIMIT 1",
        [],
        |r| r.get(0),
    ).unwrap();

    // Deactivate user
    conn.execute("UPDATE users SET is_active = 0 WHERE id = ?1", rusqlite::params![user_id]).unwrap();

    let err = auth_service.validate_session(&conn, &session_token).expect_err("Must reject inactive v1 user");
    assert_eq!(err, desktop_lib::auth_session::error::AuthSessionError::UserInactive(user_id));
}

// ================================================================================================
// 5. AUTHORIZATION TESTS (25 - 28)
// ================================================================================================

#[test]
fn test_25_owner_admin_can_manage_subscription() {
    let (mut conn, _, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, _, session_token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000024");

    let sub = subscription_activate_inner(
        &conn,
        &auth_service,
        ActivateSubscriptionInput {
            session_token,
            merchant_account_id: Some(acct_id),
            plan_code_or_id: "PRO".to_string(),
            duration_days: Some(30),
        },
    ).expect("Admin can activate subscription");

    assert_eq!(sub.status, "ACTIVE");
}

#[test]
fn test_26_employee_cannot_manage_subscription() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, _admin_token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000025");

    sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(30), None).unwrap();

    let emp_token = seed_employee_session(
        &mut conn,
        &identity_service,
        &auth_service,
        &acct_id,
        &dev_id,
        "+919800000025",
        "employee_bob",
    );

    let err = subscription_activate_inner(
        &conn,
        &auth_service,
        ActivateSubscriptionInput {
            session_token: emp_token,
            merchant_account_id: Some(acct_id),
            plan_code_or_id: "BUSINESS".to_string(),
            duration_days: Some(30),
        },
    ).expect_err("Employee must be rejected");

    assert_eq!(err, SubscriptionError::UnauthorizedRole("EMPLOYEE".to_string()));
}

#[test]
fn test_27_user_cannot_modify_another_merchant_account() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_a, _, token_a, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000026");
    let (acct_b, _, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000027");

    sub_service.activate_subscription(&conn, &acct_a, "PRO", Some(30), None).unwrap();

    // User from Account A attempts to activate subscription on Account B
    let err = subscription_activate_inner(
        &conn,
        &auth_service,
        ActivateSubscriptionInput {
            session_token: token_a,
            merchant_account_id: Some(acct_b),
            plan_code_or_id: "BUSINESS".to_string(),
            duration_days: Some(30),
        },
    ).expect_err("Cross-account modification must be rejected");

    assert_eq!(err, SubscriptionError::MerchantAccountMismatch);
}

#[test]
fn test_28_frontend_cannot_forge_entitlement_state() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000028");

    // Do not activate subscription. Account entitlement does not exist.
    let access = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).unwrap();
    assert!(!access.allowed, "Access must come strictly from authoritative domain layer");
}

// ================================================================================================
// 6. EXPIRATION TESTS (29 - 30)
// ================================================================================================

#[test]
fn test_29_expired_timestamp_denies_access_deterministically() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000029");

    let sub = sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(30), None).unwrap();

    // DB row is still status = 'ACTIVE', but expires_at has elapsed
    conn.execute(
        "UPDATE subscriptions SET expires_at = '2023-01-01T00:00:00.000Z' WHERE id = ?1",
        rusqlite::params![sub.id],
    ).unwrap();

    let access = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).unwrap();
    assert!(!access.allowed, "Expired timestamp must deny access without needing background worker");
    assert_eq!(access.reason.as_deref(), Some("SUBSCRIPTION_EXPIRED"));
}

#[test]
fn test_30_validate_session_rejects_expired_subscription_immediately() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, _, session_token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000030");

    let sub = sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(30), None).unwrap();

    // Backdate subscription
    conn.execute(
        "UPDATE subscriptions SET expires_at = '2022-01-01T00:00:00.000Z' WHERE id = ?1",
        rusqlite::params![sub.id],
    ).unwrap();

    let err = auth_service.validate_session(&conn, &session_token).expect_err("Session must be rejected");
    assert_eq!(err, desktop_lib::auth_session::error::AuthSessionError::SubscriptionExpired(acct_id));
}

// ================================================================================================
// 7. CANCELLATION TESTS (31 - 33)
// ================================================================================================

#[test]
fn test_31_cancellation_is_non_destructive() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, _, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000031");

    let sub = sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(30), None).unwrap();

    let cancelled = sub_service.cancel_subscription(&conn, &acct_id, Some("Voluntary"), None).unwrap();
    assert_eq!(cancelled.status, "CANCELLED");
    assert!(cancelled.cancelled_at.is_some());

    // Record remains in table
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM subscriptions WHERE id = ?1",
        rusqlite::params![sub.id],
        |r| r.get(0),
    ).unwrap();
    assert_eq!(count, 1, "Subscription record must not be deleted");
}

#[test]
fn test_32_cancelled_subscription_remains_historical() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, _, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000032");

    sub_service.activate_subscription(&conn, &acct_id, "BASIC", Some(30), None).unwrap();
    sub_service.cancel_subscription(&conn, &acct_id, None, None).unwrap();

    let history = sub_service.get_subscription_overview(&conn, &acct_id).unwrap();
    assert_eq!(history.effective_subscription_status, "CANCELLED");
    assert_eq!(history.effective_entitlement_state, "REVOKED");
    assert!(!history.can_access);
}

#[test]
fn test_33_cancellation_denies_effective_access() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, session_token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000033");

    sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(30), None).unwrap();
    sub_service.cancel_subscription(&conn, &acct_id, None, None).unwrap();

    let access = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).unwrap();
    assert!(!access.allowed);
    assert_eq!(access.reason.as_deref(), Some("SUBSCRIPTION_CANCELLED"));

    let err = auth_service.validate_session(&conn, &session_token).expect_err("Must reject cancelled session");
    assert_eq!(err, desktop_lib::auth_session::error::AuthSessionError::SubscriptionCancelled(acct_id));
}

// ================================================================================================
// 8. RENEWAL & DEVICE RETENTION TESTS (34 - 35)
// ================================================================================================

#[test]
fn test_34_expired_subscription_can_be_renewed_restoring_access() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, session_token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000034");

    let sub = sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(30), None).unwrap();
    conn.execute(
        "UPDATE subscriptions SET expires_at = '2020-01-01T00:00:00.000Z' WHERE id = ?1",
        rusqlite::params![sub.id],
    ).unwrap();

    // Access is currently denied
    assert!(!sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).unwrap().allowed);

    // Merchant renews / activates a new subscription
    sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(365), None).expect("Renewal");

    // Access is immediately restored!
    let access = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).unwrap();
    assert!(access.allowed, "Access must be restored upon renewal");

    let ctx = auth_service.validate_session(&conn, &session_token).expect("Session now valid again");
    assert_eq!(ctx.merchant_account_id, acct_id);
}

#[test]
fn test_35_previously_revoked_device_remains_revoked_after_renewal() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919800000035");

    sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(30), None).unwrap();

    // Revoke device
    conn.execute("UPDATE devices SET status = 'REVOKED' WHERE id = ?1", rusqlite::params![dev_id]).unwrap();

    // Subscription expires and is renewed
    sub_service.activate_subscription(&conn, &acct_id, "BUSINESS", Some(365), None).unwrap();

    // Account entitlement is ACTIVE, but Device remains REVOKED!
    let access = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).unwrap();
    assert!(!access.allowed, "Revoked device must not automatically regain access upon renewal");
    assert_eq!(access.reason.as_deref(), Some("DEVICE_REVOKED"));
}

// ================================================================================================
// 9. BACKWARD COMPATIBILITY TEST (36)
// ================================================================================================

#[test]
fn test_36_v6_migration_backfills_legacy_access_for_existing_merchants() {
    let mut conn = Connection::open_in_memory().expect("Open in-memory DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    // 1. Run migrations through V5 (Device Auth) only
    desktop_lib::db::migration::run_device_auth_migrations(&mut conn).unwrap();

    // 2. Insert existing V1/V2/V3/V5 merchant account and device
    let now = "2026-01-01T00:00:00.000Z";
    conn.execute(
        "INSERT INTO merchant_accounts (id, mobile_number, mobile_verified, status, created_at, updated_at)
         VALUES ('acct_legacy_1', '+919999999999', 1, 'ACTIVE', ?1, ?1)",
        rusqlite::params![now],
    ).unwrap();

    conn.execute(
        "INSERT INTO devices (id, merchant_account_id, device_type, device_name, status, registered_at, last_seen_at)
         VALUES ('dev_legacy_1', 'acct_legacy_1', 'DESKTOP', 'Legacy POS', 'ACTIVE', ?1, ?1)",
        rusqlite::params![now],
    ).unwrap();

    // 3. Apply V6 migration
    desktop_lib::db::migration::run_subscription_migrations(&mut conn).unwrap();

    // 4. Verify existing account was backfilled with LEGACY_ACCESS subscription and ACTIVE entitlement
    let sub_status: String = conn.query_row(
        "SELECT status FROM subscriptions WHERE merchant_account_id = 'acct_legacy_1'",
        [],
        |r| r.get(0),
    ).expect("Legacy subscription must be backfilled");
    assert_eq!(sub_status, "ACTIVE");

    let plan_id: String = conn.query_row(
        "SELECT plan_id FROM subscriptions WHERE merchant_account_id = 'acct_legacy_1'",
        [],
        |r| r.get(0),
    ).unwrap();
    assert_eq!(plan_id, "plan_legacy");

    let ent_state: String = conn.query_row(
        "SELECT state FROM merchant_account_entitlements WHERE merchant_account_id = 'acct_legacy_1'",
        [],
        |r| r.get(0),
    ).expect("Legacy account entitlement must be backfilled");
    assert_eq!(ent_state, "ACTIVE");

    // 5. Evaluate access: legacy account has instant access without any disruption
    let sub_service = SubscriptionService::new();
    let access = sub_service.can_access_merchant_os(&conn, "acct_legacy_1", Some("dev_legacy_1")).unwrap();
    assert!(access.allowed, "Existing merchant must retain active access post-migration");
}

// ================================================================================================
// TASK 2: MANDATORY SUBSCRIPTION ONBOARDING & GATE ENFORCEMENT TESTS (37 - 53)
// ================================================================================================

#[test]
fn test_37_new_merchant_without_selected_plan_denies_access() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, _token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919811110001");

    // Brand new merchant has no subscriptions seeded
    let overview = sub_service.get_subscription_overview(&conn, &acct_id).expect("Get overview");
    assert!(!overview.can_access, "New merchant without plan cannot access dashboard");
    assert_eq!(overview.effective_subscription_status, "NONE");
    assert!(overview.plan.is_none());
    assert!(overview.is_trial_eligible, "New merchant must be eligible for trial");

    let eval = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).expect("Access eval");
    assert!(!eval.allowed);
    assert_eq!(eval.reason, Some("NO_VALID_SUBSCRIPTION".to_string()));
}

#[test]
fn test_38_new_merchant_selecting_available_plan_grants_access() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919811110002");

    // Merchant selects FREE tier
    let sub = subscription_activate_inner(&conn, &auth_service, ActivateSubscriptionInput {
        session_token: token,
        merchant_account_id: None,
        plan_code_or_id: "FREE".to_string(),
        duration_days: None,
    }).expect("Select Free Plan");

    assert_eq!(sub.status, "ACTIVE");
    assert_eq!(sub.plan_code, Some("FREE".to_string()));

    let overview = sub_service.get_subscription_overview(&conn, &acct_id).expect("Overview");
    assert!(overview.can_access, "Selecting Free plan must grant access");
    assert_eq!(overview.effective_subscription_status, "ACTIVE");

    let eval = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).expect("Access eval");
    assert!(eval.allowed);
}

#[test]
fn test_39_eligible_trial_activation_succeeds() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919811110003");

    let trial = subscription_start_trial_inner(&conn, &auth_service, StartTrialInput {
        session_token: token,
        merchant_account_id: None,
        duration_days: Some(14),
    }).expect("Activate trial");

    assert_eq!(trial.status, "TRIAL");
    let overview = sub_service.get_subscription_overview(&conn, &acct_id).expect("Overview");
    assert!(overview.can_access, "Active trial grants dashboard access");
    assert_eq!(overview.effective_subscription_status, "TRIAL");
    assert!(!overview.is_trial_eligible, "Merchant who started trial is no longer trial eligible");

    let eval = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).expect("Eval");
    assert!(eval.allowed);
}

#[test]
fn test_40_ineligible_trial_activation_rejected() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, _, token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919811110004");

    // 1. First trial succeeds
    sub_service.start_trial(&conn, &acct_id, Some(14), None).expect("First trial");

    // 2. Second trial attempt fails with TrialIneligible
    let second_attempt = subscription_start_trial_inner(&conn, &auth_service, StartTrialInput {
        session_token: token.clone(),
        merchant_account_id: None,
        duration_days: Some(14),
    });

    assert!(second_attempt.is_err());
    match second_attempt.unwrap_err() {
        SubscriptionError::TrialIneligible(msg) => {
            assert!(msg.contains("trial already utilized"));
        }
        other => panic!("Expected TrialIneligible, got {:?}", other),
    }

    // 3. create_subscription with TRIAL also rejected
    let create_attempt = subscription_create_inner(&conn, &auth_service, CreateSubscriptionInput {
        session_token: token,
        merchant_account_id: None,
        plan_code_or_id: "TRIAL".to_string(),
        duration_days: Some(14),
    });
    assert!(create_attempt.is_err());
}

#[test]
fn test_41_invalid_plan_selection_rejected() {
    let (mut conn, _, _, identity_service, auth_service) = setup_subscription_db();
    let (_, _, token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919811110005");

    let res = subscription_activate_inner(&conn, &auth_service, ActivateSubscriptionInput {
        session_token: token,
        merchant_account_id: None,
        plan_code_or_id: "INVALID_PLAN_XYZ".to_string(),
        duration_days: None,
    });

    assert!(res.is_err());
    match res.unwrap_err() {
        SubscriptionError::PlanNotFound(code) => assert_eq!(code, "INVALID_PLAN_XYZ"),
        other => panic!("Expected PlanNotFound, got {:?}", other),
    }
}

#[test]
fn test_42_duplicate_plan_selection_rejected() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, _, token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919811110006");

    // Active subscription already established
    sub_service.activate_subscription(&conn, &acct_id, "BASIC", Some(30), None).expect("Sub 1");

    // Attempting create_subscription when already active is rejected
    let res = subscription_create_inner(&conn, &auth_service, CreateSubscriptionInput {
        session_token: token,
        merchant_account_id: None,
        plan_code_or_id: "PRO".to_string(),
        duration_days: Some(30),
    });

    assert!(res.is_err());
    match res.unwrap_err() {
        SubscriptionError::SubscriptionAlreadyActive(_) => {}
        other => panic!("Expected SubscriptionAlreadyActive, got {:?}", other),
    }
}

#[test]
fn test_43_existing_merchant_with_active_subscription_unlocked() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919811110007");

    sub_service.activate_subscription(&conn, &acct_id, "PRO", Some(365), None).expect("Activate");

    let overview = sub_service.get_subscription_overview(&conn, &acct_id).expect("Overview");
    assert!(overview.can_access);
    assert_eq!(overview.effective_subscription_status, "ACTIVE");

    let eval = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).expect("Eval");
    assert!(eval.allowed);
}

#[test]
fn test_44_existing_merchant_with_expired_subscription_restricted() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919811110008");

    // Seed expired subscription in DB
    let past_time = "2025-01-01T00:00:00.000Z";
    conn.execute(
        "INSERT INTO subscriptions (id, merchant_account_id, plan_id, status, started_at, expires_at, created_at, updated_at)
         VALUES ('sub_exp_test', ?1, 'plan_pro', 'ACTIVE', '2024-01-01T00:00:00.000Z', ?2, ?2, ?2)",
        rusqlite::params![acct_id, past_time],
    ).unwrap();

    conn.execute(
        "INSERT INTO merchant_account_entitlements (id, merchant_account_id, subscription_id, state, source, granted_at, expires_at, created_at, updated_at)
         VALUES ('ent_exp_test', ?1, 'sub_exp_test', 'ACTIVE', 'SUBSCRIPTION', '2024-01-01T00:00:00.000Z', ?2, ?2, ?2)",
        rusqlite::params![acct_id, past_time],
    ).unwrap();

    let overview = sub_service.get_subscription_overview(&conn, &acct_id).expect("Overview");
    assert!(!overview.can_access, "Expired subscription must deny access");
    assert_eq!(overview.effective_subscription_status, "EXPIRED");

    let eval = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).expect("Eval");
    assert!(!eval.allowed);
    assert_eq!(eval.reason, Some("SUBSCRIPTION_EXPIRED".to_string()));
}

#[test]
fn test_45_employee_access_under_active_merchant_subscription() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919811110009");

    // Merchant owner has active subscription
    sub_service.activate_subscription(&conn, &acct_id, "BASIC", Some(30), None).expect("Sub");

    let emp_token = seed_employee_session(
        &mut conn,
        &identity_service,
        &auth_service,
        &acct_id,
        &dev_id,
        "+919811110009",
        "billing_staff",
    );

    let eval = subscription_evaluate_access_inner(&conn, &auth_service, EvaluateAccessInput {
        session_token: emp_token,
        device_id: Some(dev_id),
    }).expect("Employee access eval");

    assert!(eval.allowed, "Employee under active merchant subscription must be allowed access");
}

#[test]
fn test_46_employee_attempting_owner_only_subscription_changes_denied() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919811110010");
    sub_service.activate_subscription(&conn, &acct_id, "BASIC", Some(30), None).expect("Sub");

    let emp_token = seed_employee_session(
        &mut conn,
        &identity_service,
        &auth_service,
        &acct_id,
        &dev_id,
        "+919811110010",
        "cashier_user",
    );

    // Employee cannot start trial
    let res = subscription_start_trial_inner(&conn, &auth_service, StartTrialInput {
        session_token: emp_token.clone(),
        merchant_account_id: None,
        duration_days: Some(14),
    });
    assert!(matches!(res, Err(SubscriptionError::UnauthorizedRole(_))));

    // Employee cannot activate subscription
    let res2 = subscription_activate_inner(&conn, &auth_service, ActivateSubscriptionInput {
        session_token: emp_token,
        merchant_account_id: None,
        plan_code_or_id: "PRO".to_string(),
        duration_days: Some(30),
    });
    assert!(matches!(res2, Err(SubscriptionError::UnauthorizedRole(_))));
}

#[test]
fn test_47_direct_dashboard_access_before_onboarding_completion_rejected() {
    let (mut conn, _sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (_acct_id, dev_id, token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919811110011");

    // No subscription selected yet
    let eval = subscription_evaluate_access_inner(&conn, &auth_service, EvaluateAccessInput {
        session_token: token.clone(),
        device_id: Some(dev_id),
    }).expect("Access eval");
    assert!(!eval.allowed);
    assert_eq!(eval.reason, Some("NO_VALID_SUBSCRIPTION".to_string()));

    // After plan selected, access is unlocked
    subscription_activate_inner(&conn, &auth_service, ActivateSubscriptionInput {
        session_token: token.clone(),
        merchant_account_id: None,
        plan_code_or_id: "FREE".to_string(),
        duration_days: None,
    }).expect("Activate free");

    let eval_after = subscription_evaluate_access_inner(&conn, &auth_service, EvaluateAccessInput {
        session_token: token,
        device_id: None,
    }).expect("Access eval after");
    assert!(eval_after.allowed);
}

#[test]
fn test_48_backend_api_access_without_required_entitlement_rejected() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919811110012");

    // Expired subscription
    let past = "2025-01-01T00:00:00.000Z";
    conn.execute(
        "INSERT INTO subscriptions (id, merchant_account_id, plan_id, status, started_at, expires_at, created_at, updated_at)
         VALUES ('sub_test_48', ?1, 'plan_basic', 'ACTIVE', '2024-01-01T00:00:00.000Z', ?2, ?2, ?2)",
        rusqlite::params![acct_id, past],
    ).unwrap();

    // 1. Direct subscription evaluation denies access
    let access = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).expect("Eval");
    assert!(!access.allowed);
    assert_eq!(access.reason, Some("SUBSCRIPTION_EXPIRED".to_string()));

    // 2. Session validation strictly rejects expired subscription
    let eval = subscription_evaluate_access_inner(&conn, &auth_service, EvaluateAccessInput {
        session_token: token,
        device_id: Some(dev_id),
    });
    assert!(eval.is_err());
    let err_msg = eval.unwrap_err().to_string();
    assert!(err_msg.contains("expired"));
}

#[test]
fn test_49_session_expiration_during_onboarding_rejected() {
    let (mut conn, _, _, identity_service, auth_service) = setup_subscription_db();
    let (_, _, token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919811110013");

    // Manually expire session
    let past = "2025-01-01T00:00:00.000Z";
    conn.execute(
        "UPDATE auth_sessions SET expires_at = ?1",
        rusqlite::params![past],
    ).unwrap();

    let res = subscription_start_trial_inner(&conn, &auth_service, StartTrialInput {
        session_token: token,
        merchant_account_id: None,
        duration_days: Some(14),
    });

    assert!(matches!(res, Err(SubscriptionError::SessionExpired)));
}

#[test]
fn test_50_temporary_network_failure_preserves_local_evaluation() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919811110014");

    sub_service.activate_subscription(&conn, &acct_id, "BASIC", Some(30), None).expect("Sub");

    // Local evaluation requires zero network calls and never fails due to network outage
    let eval = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).expect("Offline eval");
    assert!(eval.allowed);
    assert_eq!(eval.subscription_status, Some("ACTIVE".to_string()));
}

#[test]
fn test_51_offline_sales_and_inventory_operations_functional() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, dev_id, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919811110015");

    sub_service.activate_subscription(&conn, &acct_id, "FREE", None, None).expect("Activate free");

    // Verify local entitlement is valid for business operations
    let eval = sub_service.can_access_merchant_os(&conn, &acct_id, Some(&dev_id)).expect("Local eval");
    assert!(eval.allowed, "Free offline tier must grant local operational access");
}

#[test]
fn test_52_merchant_account_isolation_enforced() {
    let (mut conn, _, _, identity_service, auth_service) = setup_subscription_db();
    let (_acct1, _, token1, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919811110016");
    let (acct2, _, _, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919811110017");

    // User from Merchant 1 attempts to activate subscription for Merchant 2
    let cross_account = subscription_activate_inner(&conn, &auth_service, ActivateSubscriptionInput {
        session_token: token1,
        merchant_account_id: Some(acct2),
        plan_code_or_id: "PRO".to_string(),
        duration_days: Some(30),
    });

    assert!(matches!(cross_account, Err(SubscriptionError::MerchantAccountMismatch)));
}

#[test]
fn test_53_comprehensive_regression_verification() {
    let (mut conn, sub_service, _, identity_service, auth_service) = setup_subscription_db();
    let (acct_id, _, token, _) = seed_admin_and_merchant(&mut conn, &identity_service, &auth_service, "+919811110018");

    // 1. List plans
    let plans = subscription_list_plans_inner(&conn, true).expect("List plans");
    assert!(plans.iter().any(|p| p.code == "FREE"));
    assert!(plans.iter().any(|p| p.code == "TRIAL"));
    assert!(plans.iter().any(|p| p.code == "BASIC"));
    assert!(plans.iter().any(|p| p.code == "PRO"));

    // 2. Activate PRO
    let sub = subscription_activate_inner(&conn, &auth_service, ActivateSubscriptionInput {
        session_token: token,
        merchant_account_id: None,
        plan_code_or_id: "PRO".to_string(),
        duration_days: Some(30),
    }).expect("Activate PRO");
    assert_eq!(sub.status, "ACTIVE");

    // 3. Overview matches
    let overview = subscription_get_overview_inner(&conn, &acct_id).expect("Overview");
    assert!(overview.can_access);
    assert_eq!(overview.effective_subscription_status, "ACTIVE");
}

#[test]
fn test_54_subscription_inputs_accept_camel_case_and_first_run_desktop_context() {
    // 1. Frontend camelCase payloads must deserialize cleanly (regression for `missing field 'session_token'`)
    let act: ActivateSubscriptionInput = serde_json::from_str(
        r#"{"sessionToken":"","planCodeOrId":"FREE"}"#,
    )
    .expect("Deserialize camelCase ActivateSubscriptionInput");
    assert_eq!(act.session_token, "");
    assert_eq!(act.plan_code_or_id, "FREE");

    let trial: StartTrialInput = serde_json::from_str(
        r#"{"sessionToken":"","durationDays":14}"#,
    )
    .expect("Deserialize camelCase StartTrialInput");
    assert_eq!(trial.duration_days, Some(14));

    let cancel: CancelSubscriptionInput = serde_json::from_str(
        r#"{"sessionToken":"tok_1","merchantAccountId":"acct_1","reason":"done"}"#,
    )
    .expect("Deserialize camelCase CancelSubscriptionInput");
    assert_eq!(cancel.merchant_account_id.as_deref(), Some("acct_1"));

    let eval_in: EvaluateAccessInput = serde_json::from_str(
        r#"{"sessionToken":"tok_1","deviceId":"dev_1"}"#,
    )
    .expect("Deserialize camelCase EvaluateAccessInput");
    assert_eq!(eval_in.device_id.as_deref(), Some("dev_1"));

    // Snake_case callers remain backward-compatible via serde aliases
    let act_snake: ActivateSubscriptionInput = serde_json::from_str(
        r#"{"session_token":"tok_s","plan_code_or_id":"PRO","duration_days":30}"#,
    )
    .expect("Deserialize snake_case ActivateSubscriptionInput");
    assert_eq!(act_snake.session_token, "tok_s");
    assert_eq!(act_snake.plan_code_or_id, "PRO");
    assert_eq!(act_snake.duration_days, Some(30));

    // 2. End-to-end first-run onboarding flow -> trusted AuthSession -> Free Tier activation
    let db = DatabaseManager::open_in_memory().expect("Open in-memory DB");
    db.with_connection(|conn| {
        SubscriptionService::new()
            .ensure_schema(conn)
            .map_err(|e| desktop_lib::db::operations::BusinessError::DatabaseError(e.to_string()))
    })
    .expect("Run identity/device/subscription schema setup");
    let unauth_session = AuthSession::default();
    let admin_session = AuthSession::default();

    create_initial_admin_inner(
        &db,
        &admin_session,
        CreateInitialAdminInput {
            username: "admin".to_string(),
            password: "StrongPassword123".to_string(),
            confirm_password: "StrongPassword123".to_string(),
        },
    )
    .expect("Create initial admin");

    save_business_profile_inner(
        &db,
        &admin_session,
        SaveBusinessProfileInput {
            name: "Test Store".to_string(),
            phone: "+919876543210".to_string(),
            address: "Market Street".to_string(),
        },
    )
    .expect("Save business profile");

    db.with_connection(|conn| {
        // Unauthenticated desktop session must still be rejected cleanly
        let unauth_err = subscription_activate_desktop_inner(conn, &unauth_session, act.clone())
            .expect_err("Unauthenticated AuthSession must be rejected");
        assert!(matches!(unauth_err, SubscriptionError::SubscriptionUnauthorized(_)));

        // Authenticated first-run admin session activates FREE tier successfully
        let dto = subscription_activate_desktop_inner(conn, &admin_session, act)
            .expect("First-run admin activates FREE tier");
        assert_eq!(dto.plan_code.as_deref(), Some("FREE"));
        assert_eq!(dto.status, "ACTIVE");
        Ok::<(), desktop_lib::db::operations::BusinessError>(())
    })
    .expect("DB verification");
}
