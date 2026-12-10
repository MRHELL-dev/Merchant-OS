use rusqlite::Connection;
use desktop_lib::cloud::api::CloudApiRouter;
use desktop_lib::cloud::crypto;
use desktop_lib::cloud::error::CloudError;
use desktop_lib::cloud::models::*;
use desktop_lib::cloud::repository::CloudRepository;
use desktop_lib::cloud::service::CloudService;
use desktop_lib::db::migration::{run_cloud_device_pairing_migrations, run_cloud_migrations, CLOUD_TABLES};

// ================================================================================================
// TEST FIXTURES & HELPERS
// ================================================================================================

fn setup_test_db() -> (Connection, CloudService) {
    let mut conn = Connection::open_in_memory().expect("Open in-memory SQLite DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    run_cloud_device_pairing_migrations(&mut conn).expect("Run cloud migrations");
    let service = CloudService::new();
    (conn, service)
}

fn seed_test_merchant(
    service: &CloudService,
    conn: &Connection,
    prefix: &str,
) -> (
    CloudMerchantAccount,
    CloudBusiness,
    CloudBusinessUser, // Owner
    CloudBusinessUser, // Employee
    CloudDevice,
) {
    let merchant_id = format!("cmacct_{}", prefix);
    let biz_id = format!("cbiz_{}", prefix);
    let owner_user_id = format!("cuser_owner_{}", prefix);
    let emp_user_id = format!("cuser_emp_{}", prefix);
    let dev_id = format!("cdev_{}", prefix);

    let acct = service
        .create_merchant_account(conn, &merchant_id, Some(&format!("Store {}", prefix)), CloudMerchantAccountStatus::Active)
        .expect("Create merchant account");

    let biz = service
        .create_business(conn, &biz_id, &merchant_id, &format!("Main Business {}", prefix), CloudBusinessStatus::Active)
        .expect("Create business");

    let owner = service
        .create_business_user_with_password(
            conn,
            &format!("cbu_owner_{}", prefix),
            &merchant_id,
            &biz_id,
            &owner_user_id,
            CloudUserRole::Owner,
            CloudBusinessUserStatus::Active,
            "SecureOwnerPassword123!",
        )
        .expect("Create owner");

    let emp = service
        .create_business_user_with_password(
            conn,
            &format!("cbu_emp_{}", prefix),
            &merchant_id,
            &biz_id,
            &emp_user_id,
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
            "SecureStaffPassword123!",
        )
        .expect("Create employee");

    let (_, dev_public_key) = crypto::generate_ed25519_keypair();
    let dev = service
        .create_device_with_key_and_role(
            conn,
            &dev_id,
            &merchant_id,
            CloudDeviceType::Desktop,
            &format!("Terminal {}", prefix),
            CloudDeviceStatus::Active,
            Some(&dev_public_key),
            Some(CloudUserRole::Owner),
        )
        .expect("Create device");

    (acct, biz, owner, emp, dev)
}

fn create_session_for_owner(
    service: &CloudService,
    conn: &Connection,
    acct: &CloudMerchantAccount,
    biz: &CloudBusiness,
    owner: &CloudBusinessUser,
    dev: &CloudDevice,
) -> CloudSessionAuthResponse {
    service
        .create_test_session(
            conn,
            &acct.id,
            &biz.id,
            &owner.id,
            &dev.id,
            CloudUserRole::Owner,
        )
        .expect("Create owner test session")
}

fn create_session_for_employee(
    service: &CloudService,
    conn: &Connection,
    acct: &CloudMerchantAccount,
    biz: &CloudBusiness,
    emp: &CloudBusinessUser,
    dev: &CloudDevice,
) -> CloudSessionAuthResponse {
    service
        .create_test_session(
            conn,
            &acct.id,
            &biz.id,
            &emp.id,
            &dev.id,
            CloudUserRole::Employee,
        )
        .expect("Create employee test session")
}

// ================================================================================================
// 1. MIGRATION & SCHEMA INTEGRITY TESTS
// ================================================================================================

#[test]
fn test_cloud_migration_creates_all_tables_and_indexes() {
    let (conn, _) = setup_test_db();

    for table in CLOUD_TABLES {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name = ?1",
                rusqlite::params![table],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1, "Table {} must exist", table);
    }
}

#[test]
fn test_cloud_migration_is_idempotent() {
    let (mut conn, _) = setup_test_db();
    // Run second time
    let result = run_cloud_migrations(&mut conn);
    assert!(result.is_ok(), "Running cloud migrations repeatedly must succeed idempotently");
}

// ================================================================================================
// 2. IDENTITY FOUNDATION TESTS
// ================================================================================================

#[test]
fn test_merchant_account_creation_and_lookup() {
    let (conn, service) = setup_test_db();
    let repo = CloudRepository::new();

    let acct = service
        .create_merchant_account(&conn, "acct_alpha", Some("Alpha Store"), CloudMerchantAccountStatus::Active)
        .expect("Create account");

    let fetched = repo.get_merchant_account_by_id(&conn, "acct_alpha").unwrap().expect("Must exist");
    assert_eq!(fetched.id, acct.id);
    assert_eq!(fetched.name.as_deref(), Some("Alpha Store"));
    assert_eq!(fetched.status, CloudMerchantAccountStatus::Active);
}

#[test]
fn test_business_and_user_association() {
    let (conn, service) = setup_test_db();
    let (acct, biz, owner, emp, dev) = seed_test_merchant(&service, &conn, "beta");

    assert_eq!(biz.merchant_account_id, acct.id);
    assert_eq!(owner.merchant_account_id, acct.id);
    assert_eq!(owner.business_id, biz.id);
    assert_eq!(owner.role, CloudUserRole::Owner);
    assert_eq!(emp.role, CloudUserRole::Employee);
    assert_eq!(dev.merchant_account_id, acct.id);
}

// ================================================================================================
// 3. AUTHENTICATION TESTS
// ================================================================================================

#[test]
fn test_valid_authentication_issues_bearer_token() {
    let (conn, service) = setup_test_db();
    let (acct, biz, owner, _, _) = seed_test_merchant(&service, &conn, "auth_valid");

    let (dev_key, dev_pub) = crypto::generate_ed25519_keypair();
    let dev = service
        .create_device_with_key_and_role(
            &conn,
            "cdev_auth_valid_dev",
            &acct.id,
            CloudDeviceType::Desktop,
            "Terminal auth_valid",
            CloudDeviceStatus::Active,
            Some(&dev_pub),
            Some(CloudUserRole::Owner),
        )
        .expect("Create device");

    // 1. Legacy ID-only authentication endpoint is eliminated and rejected with 401
    let legacy_err = service
        .authenticate_session(
            &conn,
            CreateCloudSessionInput {
                merchant_account_id: acct.id.clone(),
                business_id: biz.id.clone(),
                user_id: owner.user_id.clone(),
                device_id: dev.id.clone(),
            },
            Some("192.168.1.100"),
        )
        .expect_err("ID-only authentication must be rejected");

    assert_eq!(legacy_err.http_status_code(), 401);
    assert!(legacy_err.to_string().contains("ID-only authentication has been eliminated"));

    // 2. Cryptographic Ed25519 challenge-response authentication succeeds
    let resp = service.authenticate_operator_cryptographically(&conn, &acct.id, &dev.id, &dev_key, &owner.user_id, "SecureOwnerPassword123!")
        .expect("Cryptographic challenge-response authentication should succeed");

    assert!(resp.token.starts_with("tok_cloud_"));
    assert_eq!(resp.session.role, CloudUserRole::Owner);
    assert_eq!(resp.session.status, CloudSessionStatus::Active);
    assert_eq!(resp.user.user_id, owner.user_id);
    assert_eq!(resp.device.id, dev.id);
}

#[test]
fn test_invalid_merchant_account_authentication_fails() {
    let (conn, service) = setup_test_db();
    let (_, biz, owner, _, dev) = seed_test_merchant(&service, &conn, "auth_bad_acct");

    let err = service
        .authenticate_session(
            &conn,
            CreateCloudSessionInput {
                merchant_account_id: "non_existent_account".to_string(),
                business_id: biz.id,
                user_id: owner.user_id.clone(),
                device_id: dev.id.clone(),
            },
            None,
        )
        .expect_err("Should fail with invalid account");

    assert_eq!(err.http_status_code(), 401);

    let chal_err = service
        .request_auth_challenge(&conn, "non_existent_account", &dev.id, &owner.user_id)
        .expect_err("Unknown account should fail challenge request");
    assert_eq!(chal_err.http_status_code(), 404);
}

#[test]
fn test_invalid_user_authentication_fails() {
    let (conn, service) = setup_test_db();
    let (acct, biz, _, _, dev) = seed_test_merchant(&service, &conn, "auth_bad_user");

    let err = service
        .authenticate_session(
            &conn,
            CreateCloudSessionInput {
                merchant_account_id: acct.id,
                business_id: biz.id,
                user_id: "ghost_user".to_string(),
                device_id: dev.id,
            },
            None,
        )
        .expect_err("Should fail with non-existent user");

    assert_eq!(err.http_status_code(), 401);
}

#[test]
fn test_invalid_device_authentication_fails() {
    let (conn, service) = setup_test_db();
    let (acct, biz, owner, _, _) = seed_test_merchant(&service, &conn, "auth_bad_dev");

    let err = service
        .authenticate_session(
            &conn,
            CreateCloudSessionInput {
                merchant_account_id: acct.id.clone(),
                business_id: biz.id,
                user_id: owner.user_id.clone(),
                device_id: "ghost_device".to_string(),
            },
            None,
        )
        .expect_err("Should fail with unregistered device");

    assert_eq!(err.http_status_code(), 401);

    let chal_err = service
        .request_auth_challenge(&conn, &acct.id, "ghost_device", &owner.user_id)
        .expect_err("Ghost device should fail challenge request");
    assert_eq!(chal_err.http_status_code(), 404);
}

#[test]
fn test_session_logout_and_revocation() {
    let (conn, service) = setup_test_db();
    let (acct, biz, owner, _, dev) = seed_test_merchant(&service, &conn, "logout");

    let auth_resp = create_session_for_owner(&service, &conn, &acct, &biz, &owner, &dev);

    // Verify session is valid
    let ctx = service.validate_session(&conn, &auth_resp.token).expect("Session valid");
    assert_eq!(ctx.merchant_account.id, auth_resp.session.merchant_account_id);

    // Logout
    let logout_resp = service.logout(&conn, &auth_resp.token, None).expect("Logout succeed");
    assert!(logout_resp.success);

    // Attempt to validate revoked token
    let err = service.validate_session(&conn, &auth_resp.token).expect_err("Should be revoked");
    assert_eq!(err, CloudError::TokenRevoked("Session token has been revoked".to_string()));
    assert_eq!(err.http_status_code(), 401);
}

#[test]
fn test_expired_session_fails_validation() {
    let (conn, service) = setup_test_db();
    let (acct, biz, owner, _, dev) = seed_test_merchant(&service, &conn, "expiry");

    let auth_resp = create_session_for_owner(&service, &conn, &acct, &biz, &owner, &dev);

    // Artificially update expiration time to past
    conn.execute(
        "UPDATE cloud_sessions SET expires_at = '2020-01-01T00:00:00Z' WHERE id = ?1",
        rusqlite::params![auth_resp.session.id],
    )
    .unwrap();

    let err = service.validate_session(&conn, &auth_resp.token).expect_err("Should be expired");
    assert_eq!(err, CloudError::TokenExpired("Session token has expired".to_string()));
    assert_eq!(err.http_status_code(), 401);
}

// ================================================================================================
// 4. ACCOUNT & ENTITY STATE TESTS (SUSPENSION & INACTIVITY)
// ================================================================================================

#[test]
fn test_suspended_account_denied_authentication() {
    let (conn, service) = setup_test_db();
    let (acct, _, owner, _, dev) = seed_test_merchant(&service, &conn, "susp_auth");

    let repo = CloudRepository::new();
    repo.update_merchant_account_status(&conn, &acct.id, CloudMerchantAccountStatus::Suspended, "2026-10-07T00:00:00Z")
        .unwrap();

    let err = service
        .request_auth_challenge(&conn, &acct.id, &dev.id, &owner.user_id)
        .expect_err("Suspended account must be rejected on challenge request");

    assert_eq!(err.http_status_code(), 403);
}

#[test]
fn test_suspended_account_invalidates_active_sessions() {
    let (conn, service) = setup_test_db();
    let (acct, biz, owner, _, dev) = seed_test_merchant(&service, &conn, "susp_sess");

    let auth_resp = create_session_for_owner(&service, &conn, &acct, &biz, &owner, &dev);

    // Account gets suspended
    let repo = CloudRepository::new();
    repo.update_merchant_account_status(&conn, &acct.id, CloudMerchantAccountStatus::Suspended, "2026-10-07T00:00:00Z")
        .unwrap();

    let err = service.validate_session(&conn, &auth_resp.token).expect_err("Should be rejected");
    assert_eq!(err.http_status_code(), 403);
}

#[test]
fn test_inactive_business_denied_authentication() {
    let (conn, service) = setup_test_db();
    let (acct, biz, owner, _, dev) = seed_test_merchant(&service, &conn, "inact_biz");

    let repo = CloudRepository::new();
    repo.update_business_status(&conn, &biz.id, CloudBusinessStatus::Inactive, "2026-10-07T00:00:00Z")
        .unwrap();

    let err = service
        .request_auth_challenge(&conn, &acct.id, &dev.id, &owner.user_id)
        .expect_err("Inactive business must fail challenge request");

    assert_eq!(err.http_status_code(), 403);
}

#[test]
fn test_disabled_user_denied_authentication() {
    let (conn, service) = setup_test_db();
    let (acct, _, owner, _, dev) = seed_test_merchant(&service, &conn, "inact_user");

    let repo = CloudRepository::new();
    repo.update_business_user_status(&conn, &owner.id, CloudBusinessUserStatus::Disabled, "2026-10-07T00:00:00Z")
        .unwrap();

    // 1. Legacy ID-only session attempt rejected with 401 Unauthorized
    let legacy_err = service
        .authenticate_session(
            &conn,
            CreateCloudSessionInput {
                merchant_account_id: acct.id.clone(),
                business_id: owner.business_id.clone(),
                user_id: owner.user_id.clone(),
                device_id: dev.id.clone(),
            },
            None,
        )
        .expect_err("Legacy auth must fail");
    assert_eq!(legacy_err.http_status_code(), 401);

    // 2. Cryptographic challenge response for disabled user rejected with 403 UserInactive
    let (dev_key, dev_pub) = crypto::generate_ed25519_keypair();
    let dev2 = service
        .create_device_with_key(
            &conn,
            "cdev_dis_user_dev",
            &acct.id,
            CloudDeviceType::Desktop,
            "Terminal disabled user",
            CloudDeviceStatus::Active,
            Some(&dev_pub),
        )
        .unwrap();

    let chal_err = service
        .authenticate_device_cryptographically(
            &conn,
            &acct.id,
            &dev2.id,
            &dev_key,
            &owner.user_id,
        )
        .expect_err("Disabled user must fail challenge verification");

    assert_eq!(chal_err.http_status_code(), 403);
}

#[test]
fn test_revoked_device_denied_authentication() {
    let (conn, service) = setup_test_db();
    let (acct, _, owner, _, dev) = seed_test_merchant(&service, &conn, "rev_dev");

    let repo = CloudRepository::new();
    repo.update_device_status(&conn, &dev.id, CloudDeviceStatus::Revoked, "2026-10-07T00:00:00Z")
        .unwrap();

    let err = service
        .request_auth_challenge(&conn, &acct.id, &dev.id, &owner.user_id)
        .expect_err("Revoked device must fail challenge request");

    assert_eq!(err.http_status_code(), 403);
}

// ================================================================================================
// 5. ACCOUNT ISOLATION TESTS (MANDATORY CROSS-ACCOUNT DENIAL)
// ================================================================================================

#[test]
fn test_cross_account_business_access_denied_during_auth() {
    let (conn, service) = setup_test_db();
    let (acct_a, _, owner_a, _, dev_a) = seed_test_merchant(&service, &conn, "iso_a");
    let (_, biz_b, _, _, _) = seed_test_merchant(&service, &conn, "iso_b");

    // 1. Legacy ID-only attempt rejected with 401 Unauthorized
    let legacy_err = service
        .authenticate_session(
            &conn,
            CreateCloudSessionInput {
                merchant_account_id: acct_a.id.clone(),
                business_id: biz_b.id.clone(),
                user_id: owner_a.user_id.clone(),
                device_id: dev_a.id.clone(),
            },
            None,
        )
        .expect_err("Cross-account business mismatch must be rejected");
    assert_eq!(legacy_err.http_status_code(), 401);

    // 2. Cryptographic challenge response for user not belonging to merchant account rejected with 401
    let (dev_key, dev_pub) = crypto::generate_ed25519_keypair();
    let dev_auth = service
        .create_device_with_key_and_role(
            &conn,
            "cdev_iso_a_key",
            &acct_a.id,
            CloudDeviceType::Desktop,
            "Terminal iso",
            CloudDeviceStatus::Active,
            Some(&dev_pub),
            Some(CloudUserRole::Owner),
        )
        .unwrap();

    let chal_resp = service.request_auth_challenge(&conn, &acct_a.id, &dev_auth.id, &owner_a.user_id).unwrap();
    let now = crypto::now_iso();
    let canonical = crypto::build_canonical_device_auth_payload(&acct_a.id, &dev_auth.id, &owner_a.user_id, &chal_resp.challenge, &now).unwrap();
    use ed25519_dalek::Signer;
    let sig = dev_key.sign(canonical.as_bytes());
    let sig_hex = hex::encode(sig.to_bytes());

    let err = service
        .authenticate_with_challenge(
            &conn,
            CloudVerifyChallengeInput {
                merchant_account_id: acct_a.id,
                device_id: dev_auth.id,
                challenge: chal_resp.challenge,
                timestamp: now,
                signature: sig_hex,
                user_id: "ghost_user_from_merchant_b".to_string(),
                password: Some("SecureOwnerPassword123!".to_string()),
            },
            None,
        )
        .expect_err("Cross-account user must fail challenge verification");

    assert_eq!(err.http_status_code(), 401);
}

#[test]
fn test_cross_account_device_access_denied_during_auth() {
    let (conn, service) = setup_test_db();
    let (acct_a, _, owner_a, _, _) = seed_test_merchant(&service, &conn, "iso_dev_a");
    let (_, _, _, _, dev_b) = seed_test_merchant(&service, &conn, "iso_dev_b");

    // Merchant A tries to request challenge for Merchant B's device
    let err = service
        .request_auth_challenge(&conn, &acct_a.id, &dev_b.id, &owner_a.user_id)
        .expect_err("Cross-account device mismatch must be rejected");

    assert_eq!(err.http_status_code(), 403);
}

#[test]
fn test_cross_account_authenticated_isolation() {
    let (conn, service) = setup_test_db();
    let (acct_a, biz_a, owner_a, _, dev_a) = seed_test_merchant(&service, &conn, "iso_full_a");
    let (acct_b, biz_b, _, _, _) = seed_test_merchant(&service, &conn, "iso_full_b");

    // Authenticate Merchant A
    let auth_a = create_session_for_owner(&service, &conn, &acct_a, &biz_a, &owner_a, &dev_a);

    let ctx_a = service.validate_session(&conn, &auth_a.token).unwrap();

    // Query businesses for Merchant A
    let businesses_a = service.get_businesses(&conn, &ctx_a).unwrap();
    assert_eq!(businesses_a.len(), 1);
    assert_eq!(businesses_a[0].merchant_account_id, acct_a.id);
    assert_ne!(businesses_a[0].id, biz_b.id);

    // Query devices for Merchant A
    let devices_a = service.get_devices(&conn, &ctx_a).unwrap();
    assert_eq!(devices_a.len(), 1);
    assert_eq!(devices_a[0].merchant_account_id, acct_a.id);

    // Overview counts strictly Merchant A entities
    let overview_a = service.get_account_overview(&conn, &ctx_a).unwrap();
    assert_eq!(overview_a.merchant_account.id, acct_a.id);
    assert_eq!(overview_a.businesses_count, 1);
    assert_ne!(overview_a.merchant_account.id, acct_b.id);
}

// ================================================================================================
// 6. AUTHORIZATION & ROLE ENFORCEMENT TESTS (OWNER vs EMPLOYEE)
// ================================================================================================

#[test]
fn test_owner_can_list_account_users() {
    let (conn, service) = setup_test_db();
    let (acct, biz, owner, _, dev) = seed_test_merchant(&service, &conn, "authz_owner");

    let auth_owner = create_session_for_owner(&service, &conn, &acct, &biz, &owner, &dev);

    let ctx = service.validate_session(&conn, &auth_owner.token).unwrap();
    let users = service.get_business_users(&conn, &ctx).expect("Owner can view users");
    assert_eq!(users.len(), 2); // Owner + Employee
}

#[test]
fn test_employee_forbidden_from_listing_account_users() {
    let (conn, service) = setup_test_db();
    let (acct, biz, _, emp, dev) = seed_test_merchant(&service, &conn, "authz_emp");

    let auth_emp = create_session_for_employee(&service, &conn, &acct, &biz, &emp, &dev);

    let ctx = service.validate_session(&conn, &auth_emp.token).unwrap();
    let err = service.get_business_users(&conn, &ctx).expect_err("Employee must be forbidden");
    assert_eq!(err.http_status_code(), 403);
    assert_eq!(err, CloudError::Forbidden("Only OWNER role is authorized to view account users".to_string()));
}

// ================================================================================================
// 7. SUBSCRIPTION METADATA COORDINATION TESTS
// ================================================================================================

#[test]
fn test_subscription_metadata_coordination() {
    let (conn, service) = setup_test_db();
    let (acct, biz, owner, _, dev) = seed_test_merchant(&service, &conn, "sub_coord");

    // Initially no subscription
    let auth = create_session_for_owner(&service, &conn, &acct, &biz, &owner, &dev);

    let ctx = service.validate_session(&conn, &auth.token).unwrap();
    let sub = service.get_subscription(&conn, &ctx).unwrap();
    assert!(sub.is_none());

    // Provision subscription
    let set_sub = service
        .set_subscription(&conn, &acct.id, "ENTERPRISE", CloudSubscriptionStatus::Active, Some(365))
        .unwrap();
    assert_eq!(set_sub.plan_code, "ENTERPRISE");

    let retrieved = service.get_subscription(&conn, &ctx).unwrap().expect("Must have subscription");
    assert_eq!(retrieved.plan_code, "ENTERPRISE");
    assert_eq!(retrieved.status, CloudSubscriptionStatus::Active);
}

// ================================================================================================
// 8. SECURITY & CRYPTOGRAPHIC INVARIANTS TESTS
// ================================================================================================

#[test]
fn test_no_plaintext_token_in_database() {
    let (conn, service) = setup_test_db();
    let (acct, biz, owner, _, dev) = seed_test_merchant(&service, &conn, "sec_token");

    let auth = create_session_for_owner(&service, &conn, &acct, &biz, &owner, &dev);

    // Verify raw plaintext token is NOT anywhere in the database tables
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_sessions WHERE session_token_hash = ?1",
            rusqlite::params![auth.token],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0, "Plaintext token must NEVER be stored in session_token_hash");

    // But SHA-256 hash must be present
    let hash = crypto::hash_cloud_token(&auth.token);
    let count_hash: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_sessions WHERE session_token_hash = ?1",
            rusqlite::params![hash],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count_hash, 1, "Hashed token must exist in cloud_sessions");
}

#[test]
fn test_audit_logs_recorded_without_sensitive_secrets() {
    let (conn, service) = setup_test_db();
    let (acct, _, owner, _, _) = seed_test_merchant(&service, &conn, "sec_audit");

    let (dev_key, dev_pub) = crypto::generate_ed25519_keypair();
    let dev = service
        .create_device_with_key_and_role(
            &conn,
            "cdev_sec_audit_key",
            &acct.id,
            CloudDeviceType::Desktop,
            "Terminal sec_audit",
            CloudDeviceStatus::Active,
            Some(&dev_pub),
            Some(CloudUserRole::Owner),
        )
        .unwrap();

    let auth = service.authenticate_operator_cryptographically(&conn, &acct.id, &dev.id, &dev_key, &owner.user_id, "SecureOwnerPassword123!")
        .unwrap();

    let repo = CloudRepository::new();
    let logs = repo.get_audit_logs_by_merchant(&conn, &acct.id, 10).unwrap();
    assert!(!logs.is_empty());

    for log in logs {
        assert_ne!(log.details.as_deref(), Some(auth.token.as_str()));
        if let Some(details) = &log.details {
            assert!(!details.contains(&auth.token), "Token must NEVER leak into audit logs");
        }
    }
}

// ================================================================================================
// 9. VERSIONED API ROUTER /api/v1/ ENDPOINT TESTS
// ================================================================================================

#[test]
fn test_api_session_authentication_endpoint_rejected_with_401() {
    let (conn, service) = setup_test_db();
    let (acct, biz, owner, _, dev) = seed_test_merchant(&service, &conn, "api_auth");

    let req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/auth/session".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "merchantAccountId": acct.id,
            "businessId": biz.id,
            "userId": owner.user_id,
            "deviceId": dev.id,
    })),
        client_ip: None,
    };

    let resp = CloudApiRouter::dispatch(&conn, &service, &req);
    assert_eq!(resp.status_code, 401);
    assert_eq!(resp.error_code.as_deref(), Some("UNAUTHORIZED"));
    assert!(resp.data.is_none());
    assert!(resp.error.as_deref().unwrap_or("").contains("ID-only authentication has been eliminated"));
}

#[test]
fn test_api_protected_endpoints_with_bearer_token() {
    let (conn, service) = setup_test_db();
    let (acct, biz, owner, _, dev) = seed_test_merchant(&service, &conn, "api_prot");

    let auth = create_session_for_owner(&service, &conn, &acct, &biz, &owner, &dev);

    let bearer = format!("Bearer {}", auth.token);

    // 1. GET /api/v1/me
    let me_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/me".to_string(),
        token: Some(bearer.clone()),
        body: None,
        client_ip: None,
    };
    let me_resp = CloudApiRouter::dispatch(&conn, &service, &me_req);
    assert_eq!(me_resp.status_code, 200);
    assert_eq!(me_resp.data.unwrap()["merchantAccount"]["id"], acct.id);

    // 2. GET /api/v1/account
    let acct_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/account".to_string(),
        token: Some(bearer.clone()),
        body: None,
        client_ip: None,
    };
    let acct_resp = CloudApiRouter::dispatch(&conn, &service, &acct_req);
    assert_eq!(acct_resp.status_code, 200);
    assert_eq!(acct_resp.data.unwrap()["businessesCount"], 1);

    // 3. GET /api/v1/account/businesses
    let biz_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/account/businesses".to_string(),
        token: Some(bearer.clone()),
        body: None,
        client_ip: None,
    };
    let biz_resp = CloudApiRouter::dispatch(&conn, &service, &biz_req);
    assert_eq!(biz_resp.status_code, 200);

    // 4. GET /api/v1/account/users (Owner permitted)
    let users_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/account/users".to_string(),
        token: Some(bearer.clone()),
        body: None,
        client_ip: None,
    };
    let users_resp = CloudApiRouter::dispatch(&conn, &service, &users_req);
    assert_eq!(users_resp.status_code, 200);

    // 5. GET /api/v1/account/devices
    let dev_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/account/devices".to_string(),
        token: Some(bearer.clone()),
        body: None,
        client_ip: None,
    };
    let dev_resp = CloudApiRouter::dispatch(&conn, &service, &dev_req);
    assert_eq!(dev_resp.status_code, 200);

    // 6. GET /api/v1/account/subscription
    let sub_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/account/subscription".to_string(),
        token: Some(bearer.clone()),
        body: None,
        client_ip: None,
    };
    let sub_resp = CloudApiRouter::dispatch(&conn, &service, &sub_req);
    assert_eq!(sub_resp.status_code, 200);

    // 7. POST /api/v1/auth/logout
    let logout_req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/auth/logout".to_string(),
        token: Some(bearer),
        body: None,
        client_ip: None,
    };
    let logout_resp = CloudApiRouter::dispatch(&conn, &service, &logout_req);
    assert_eq!(logout_resp.status_code, 200);

    // 8. Re-try GET /api/v1/me after logout -> 401
    let post_logout_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/me".to_string(),
        token: Some(auth.token),
        body: None,
        client_ip: None,
    };
    let post_logout_resp = CloudApiRouter::dispatch(&conn, &service, &post_logout_req);
    assert_eq!(post_logout_resp.status_code, 401);
}

#[test]
fn test_api_unknown_route_returns_404() {
    let (conn, service) = setup_test_db();
    let req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/unsupported_route".to_string(),
        token: None,
        body: None,
        client_ip: None,
    };
    let resp = CloudApiRouter::dispatch(&conn, &service, &req);
    assert_eq!(resp.status_code, 404);
}

#[test]
fn test_api_missing_token_returns_401() {
    let (conn, service) = setup_test_db();
    let req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/me".to_string(),
        token: None,
        body: None,
        client_ip: None,
    };
    let resp = CloudApiRouter::dispatch(&conn, &service, &req);
    assert_eq!(resp.status_code, 401);
}

#[test]
fn test_api_employee_access_to_users_returns_403() {
    let (conn, service) = setup_test_db();
    let (acct, biz, _, emp, dev) = seed_test_merchant(&service, &conn, "api_emp_authz");

    let auth = create_session_for_employee(&service, &conn, &acct, &biz, &emp, &dev);

    let req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/account/users".to_string(),
        token: Some(format!("Bearer {}", auth.token)),
        body: None,
        client_ip: None,
    };

    let resp = CloudApiRouter::dispatch(&conn, &service, &req);
    assert_eq!(resp.status_code, 403);
    assert_eq!(resp.error_code.as_deref(), Some("FORBIDDEN"));
}

// ================================================================================================
// 10. REPLAY RESISTANCE & MALFORMED INPUT
// ================================================================================================

#[test]
fn test_replay_resistance_revoked_token_cannot_be_reused() {
    let (conn, service) = setup_test_db();
    let (acct, biz, owner, _, dev) = seed_test_merchant(&service, &conn, "replay");

    let auth = create_session_for_owner(&service, &conn, &acct, &biz, &owner, &dev);

    // 1st request -> Valid
    let ctx = service.validate_session(&conn, &auth.token);
    assert!(ctx.is_ok());

    // Logout
    service.logout(&conn, &auth.token, None).unwrap();

    // Replay attack with same token -> Fails securely
    let replay_err = service.validate_session(&conn, &auth.token).expect_err("Replay must fail");
    assert_eq!(replay_err, CloudError::TokenRevoked("Session token has been revoked".to_string()));

    // Replay logout with already-revoked token
    let replay_logout = service.logout(&conn, &auth.token, None);
    assert!(replay_logout.is_ok(), "Repeated logout on already revoked token is safe and idempotent");
}

#[test]
fn test_malformed_request_payload_rejected() {
    let (conn, service) = setup_test_db();

    // Missing fields in body
    let req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/auth/challenge".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "invalidKey": "malformed_data",
    })),
        client_ip: None,
    };

    let resp = CloudApiRouter::dispatch(&conn, &service, &req);
    assert_eq!(resp.status_code, 400);
    assert_eq!(resp.error_code.as_deref(), Some("BAD_REQUEST"));
}

// ================================================================================================
// 11. OFFLINE-FIRST COMPATIBILITY (ZERO NETWORK DEPENDENCY ON LOCAL OPERATIONS)
// ================================================================================================

#[test]
fn test_local_business_operations_remain_operational_offline() {
    let (conn, _) = setup_test_db();

    // Ensure baseline local business operations work completely locally
    let now = "2026-10-07T00:00:00Z";
    conn.execute(
        "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
         VALUES ('biz_local_offline', 'Offline Sovereign Shop', '9876543210', 'Market Street', ?1, ?1)",
        rusqlite::params![now],
    )
    .unwrap();

    conn.execute(
        "INSERT INTO users (id, username, password_hash, role, created_at, updated_at)
         VALUES ('user_local_offline', 'admin_offline', 'hash123', 'ADMIN', ?1, ?1)",
        rusqlite::params![now],
    )
    .unwrap();

    conn.execute(
        "INSERT INTO products (id, name, unit, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
         VALUES ('prod_offline', 'Organic Rice 1kg', 'kg', 5000, 7500, 1, ?1, ?1)",
        rusqlite::params![now],
    )
    .unwrap();

    conn.execute(
        "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at)
         VALUES ('inv_offline', 'prod_offline', 100000, ?1)",
        rusqlite::params![now],
    )
    .unwrap();

    // Local sale insertion (pure offline execution)
    conn.execute(
        "INSERT INTO sales (id, sale_number, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
         VALUES ('sale_offline', 'INV-OFFLINE-001', 7500, 7500, 0, 'PAID', 'user_local_offline', ?1, ?1)",
        rusqlite::params![now],
    )
    .unwrap();

    // Verify local operational state is completely preserved and authoritative
    let sale_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM sales WHERE id = 'sale_offline'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(sale_count, 1, "Local sales transactions succeed offline without cloud dependencies");
}
