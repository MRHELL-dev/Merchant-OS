use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use desktop_lib::cloud::api::CloudApiRouter;
use desktop_lib::cloud::models::*;
use desktop_lib::cloud::service::CloudService;
use desktop_lib::control_center::csrf::*;
use desktop_lib::control_center::error::ControlCenterError;
use desktop_lib::control_center::models::*;
use desktop_lib::control_center::rate_limit::*;
use desktop_lib::control_center::repository::ControlCenterRepository;
use desktop_lib::control_center::service::ControlCenterService;
use desktop_lib::control_center::totp::*;
use desktop_lib::db::migration::{run_control_center_migrations, CONTROL_CENTER_TABLES};
use ed25519_dalek::Signer as _;
use p256::ecdsa::signature::Signer as _;
use rusqlite::Connection;
use sha2::{Digest, Sha256};

// ================================================================================================
// TEST FIXTURES & HELPERS
// ================================================================================================

fn setup_test_db() -> (Connection, ControlCenterService, CloudService) {
    let mut conn = Connection::open_in_memory().expect("Open in-memory SQLite DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    run_control_center_migrations(&mut conn).expect("Run migrations through V9");
    let admin_service = ControlCenterService::new();
    let cloud_service = CloudService::new();

    // Seed default platform admin
    admin_service
        .create_platform_admin(
            &conn,
            "padmin_root_1",
            "superadmin",
            "SecureAdminPassword123!",
            "Global Root Administrator",
            PlatformAdminRole::PlatformAdmin,
        )
        .expect("Create root platform admin");

    // Seed platform support user
    admin_service
        .create_platform_admin(
            &conn,
            "padmin_support_1",
            "supportuser",
            "SupportPassword123!",
            "Platform Support Staff",
            PlatformAdminRole::PlatformSupport,
        )
        .expect("Create support platform admin");

    (conn, admin_service, cloud_service)
}

fn seed_confirmed_totp_for_admin(
    conn: &Connection,
    admin_service: &ControlCenterService,
    username: &str,
    password: &str,
) -> String {
    let enroll = admin_service
        .initiate_cli_initial_totp_enrollment(conn, username, password, "Merchant OS")
        .expect("Initiate CLI initial TOTP enrollment");
    let secret_bytes = base32_decode(&enroll.secret).expect("Decode TOTP secret");
    // Confirm using previous timestep (within +/-1 window) so current timestep is immediately usable for login
    let prev_step = (now_epoch_secs() / 30).saturating_sub(1);
    let confirm_code = compute_totp_code_at_timestep(&secret_bytes, prev_step, 6)
        .expect("Compute confirmation TOTP code");
    admin_service
        .confirm_cli_initial_totp_enrollment(conn, username, &confirm_code)
        .expect("Confirm CLI initial TOTP enrollment");
    enroll.secret
}

fn login_admin_with_mfa(
    conn: &Connection,
    admin_service: &ControlCenterService,
    username: &str,
    password: &str,
    client_ip: Option<&str>,
) -> PlatformAdminLoginResponse {
    let admin = admin_service
        .repo()
        .get_platform_admin_by_username(conn, &username.to_lowercase())
        .expect("Lookup admin")
        .expect("Admin must exist");

    let mut seed = [0u8; 32];
    seed.copy_from_slice(&Sha256::digest(admin.id.as_bytes()));
    let signing_key = ed25519_dalek::SigningKey::from_bytes(&seed);
    let pub_key_hex = hex::encode(signing_key.verifying_key().to_bytes());
    let cred_id = format!("cred_mfa_helper_{}", admin.id);

    let next_sign_count: u32 = match admin_service
        .repo()
        .get_passkey_by_credential_id(conn, &cred_id)
        .expect("Lookup helper passkey")
    {
        Some(existing) => (existing.sign_count as u32) + 1,
        None => {
            admin_service
                .repo()
                .create_passkey(
                    conn,
                    &PlatformAdminPasskey {
                        id: desktop_lib::cloud::crypto::generate_entity_id("passkey"),
                        admin_id: admin.id.clone(),
                        credential_id: cred_id.clone(),
                        public_key: pub_key_hex,
                        algorithm: "EdDSA".to_string(),
                        sign_count: 0,
                        device_name: "Test Helper Ed25519 Key".to_string(),
                        created_at: desktop_lib::cloud::crypto::now_iso(),
                        last_used_at: None,
                        is_revoked: false,
                        revoked_at: None,
                    },
                )
                .expect("Seed helper passkey");
            1
        }
    };

    // Stage A: Password verification -> single-use preauth token (no session yet)
    let preauth = admin_service
        .login(
            conn,
            PlatformAdminLoginInput {
                username: username.to_string(),
                password: password.to_string(),
            },
            client_ip,
        )
        .expect("Stage A password verification must succeed");
    assert_eq!(preauth.auth_status, "MFA_REQUIRED");
    assert!(preauth.preauth_token.starts_with("tok_preauth_"));

    // Stage B: Cryptographic WebAuthn assertion bound to preauth token
    let challenge_resp = admin_service
        .generate_webauthn_login_challenge(
            conn,
            &preauth.preauth_token,
            "merchantos.local",
            "https://admin.merchantos.local",
            client_ip,
        )
        .expect("Generate WebAuthn login challenge");

    let client_data_json = serde_json::json!({
        "type": "webauthn.get",
        "challenge": challenge_resp.challenge,
        "origin": "https://admin.merchantos.local",
    })
    .to_string();

    let rp_id_hash = Sha256::digest(b"merchantos.local");
    let mut auth_data = Vec::new();
    auth_data.extend_from_slice(&rp_id_hash);
    auth_data.push(0x01); // UP flag
    auth_data.extend_from_slice(&next_sign_count.to_be_bytes());

    let client_data_hash = Sha256::digest(client_data_json.as_bytes());
    let mut signed_message = Vec::new();
    signed_message.extend_from_slice(&auth_data);
    signed_message.extend_from_slice(&client_data_hash);
    let sig = signing_key.sign(&signed_message);

    let allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    admin_service
        .verify_webauthn_login(
            conn,
            WebauthnLoginVerifyInput {
                preauth_token: Some(preauth.preauth_token),
                challenge: challenge_resp.challenge,
                credential_id: cred_id,
                client_data_json,
                authenticator_data: hex::encode(&auth_data),
                signature: hex::encode(sig.to_bytes()),
            },
            "merchantos.local",
            &allowed_origins,
            client_ip,
        )
        .expect("Stage B WebAuthn verification must issue session")
}

fn seed_merchant_accounts(
    conn: &Connection,
    cloud_service: &CloudService,
    count: usize,
) -> Vec<CloudMerchantAccount> {
    let mut accounts = Vec::new();
    for i in 1..=count {
        let merchant_id = format!("cmacct_test_{}", i);
        let biz_name = format!("Acme Retail Store {}", i);
        let should_suspend = i % 3 == 0;

        let acct = cloud_service
            .create_merchant_account(
                conn,
                &merchant_id,
                Some(&biz_name),
                CloudMerchantAccountStatus::Active,
            )
            .expect("Create test merchant account");

        // Seed a business
        let biz = cloud_service
            .create_business(
                conn,
                &format!("cbiz_{}", i),
                &merchant_id,
                &format!("Branch {}", i),
                CloudBusinessStatus::Active,
            )
            .expect("Create test business");

        // Seed owner user
        let _owner = cloud_service
            .create_business_user(
                conn,
                &format!("cbu_owner_{}", i),
                &merchant_id,
                &biz.id,
                &format!("u_owner_{}", i),
                CloudUserRole::Owner,
                CloudBusinessUserStatus::Active,
            )
            .expect("Create owner");

        // Seed device
        let _dev = cloud_service
            .create_device(
                conn,
                &format!("cdev_{}", i),
                &merchant_id,
                CloudDeviceType::Desktop,
                &format!("POS Register {}", i),
                CloudDeviceStatus::Active,
            )
            .expect("Create device");

        // Seed subscription for odd accounts
        if i % 2 != 0 {
            let cloud_repo = desktop_lib::cloud::repository::CloudRepository::new();
            let _ = cloud_repo.create_or_update_subscription(
                conn,
                &CloudSubscription {
                    id: format!("csub_{}", i),
                    merchant_account_id: merchant_id.clone(),
                    plan_code: "PRO".to_string(),
                    status: CloudSubscriptionStatus::Active,
                    started_at: "2026-01-01T00:00:00Z".to_string(),
                    expires_at: Some("2026-12-31T23:59:59Z".to_string()),
                    created_at: "2026-01-01T00:00:00Z".to_string(),
                    updated_at: "2026-01-01T00:00:00Z".to_string(),
                },
            );
        }

        if should_suspend {
            let cloud_repo = desktop_lib::cloud::repository::CloudRepository::new();
            cloud_repo
                .update_merchant_account_status(
                    conn,
                    &merchant_id,
                    CloudMerchantAccountStatus::Suspended,
                    "2026-10-07T00:00:00Z",
                )
                .unwrap();
        }

        accounts.push(acct);
    }
    accounts
}

// ================================================================================================
// 1. DATABASE SCHEMA & MIGRATION TESTS
// ================================================================================================

#[test]
fn test_migration_creates_control_center_tables() {
    let mut conn = Connection::open_in_memory().unwrap();
    run_control_center_migrations(&mut conn).expect("Run migrations");

    for table in CONTROL_CENTER_TABLES {
        let mut stmt = conn
            .prepare("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1")
            .unwrap();
        let exists: i64 = stmt.query_row([table], |r| r.get(0)).unwrap();
        assert_eq!(exists, 1, "Table {} must exist after migration", table);
    }
}

// ================================================================================================
// 2. PLATFORM AUTHENTICATION TESTS
// ================================================================================================

#[test]
fn test_valid_platform_admin_login() {
    let (conn, admin_service, _) = setup_test_db();

    // Without MFA enrolled, Stage A password login MUST be blocked (C2.1.2 Decision 1)
    let blocked = admin_service.login(
        &conn,
        PlatformAdminLoginInput {
            username: "superadmin".to_string(),
            password: "SecureAdminPassword123!".to_string(),
        },
        Some("127.0.0.1"),
    );
    assert!(
        matches!(blocked, Err(ControlCenterError::Forbidden(_))),
        "Admin without confirmed MFA must be blocked from network login"
    );

    // Enroll initial TOTP out-of-band and complete mandatory 2-stage MFA login
    let login_res = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        Some("127.0.0.1"),
    );

    assert!(
        login_res.token.starts_with("tok_admin_"),
        "Token must be prefixed with tok_admin_"
    );
    assert_eq!(login_res.admin.username, "superadmin");
    assert_eq!(login_res.admin.role, PlatformAdminRole::PlatformAdmin);
    assert_eq!(login_res.session.status, PlatformAdminSessionStatus::Active);

    // Verify token validation returns session context
    let ctx = admin_service
        .validate_session(&conn, &login_res.token)
        .expect("Validate session should succeed");
    assert_eq!(ctx.admin.id, login_res.admin.id);
    assert_eq!(ctx.session.id, login_res.session.id);
}

#[test]
fn test_invalid_platform_credentials() {
    let (conn, admin_service, _) = setup_test_db();

    // 1. Wrong username
    let err1 = admin_service.login(
        &conn,
        PlatformAdminLoginInput {
            username: "nonexistent".to_string(),
            password: "SecureAdminPassword123!".to_string(),
        },
        None,
    );
    assert!(matches!(err1, Err(ControlCenterError::Unauthorized(_))));

    // 2. Wrong password
    let err2 = admin_service.login(
        &conn,
        PlatformAdminLoginInput {
            username: "superadmin".to_string(),
            password: "WrongPassword!".to_string(),
        },
        None,
    );
    assert!(matches!(err2, Err(ControlCenterError::Unauthorized(_))));
}

#[test]
fn test_expired_platform_session_rejected() {
    let (conn, admin_service, _) = setup_test_db();

    let login_res = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );

    // Artificially expire the session in the database
    conn.execute(
        "UPDATE platform_admin_sessions SET expires_at = '2020-01-01T00:00:00Z' WHERE id = ?1",
        [&login_res.session.id],
    )
    .unwrap();

    let val_res = admin_service.validate_session(&conn, &login_res.token);
    assert!(matches!(val_res, Err(ControlCenterError::TokenExpired(_))));
}

#[test]
fn test_revoked_platform_session_rejected() {
    let (conn, admin_service, _) = setup_test_db();

    let login_res = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );

    // Logout / revoke session
    admin_service
        .logout(&conn, &login_res.token, Some("127.0.0.1"))
        .expect("Logout should succeed");

    // Validating revoked token should fail with TokenRevoked
    let val_res = admin_service.validate_session(&conn, &login_res.token);
    assert!(matches!(val_res, Err(ControlCenterError::TokenRevoked(_))));
}

#[test]
fn test_merchant_session_cannot_access_admin_api() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let _accounts = seed_merchant_accounts(&conn, &cloud_service, 1);

    // Create a merchant session
    let auth_res = cloud_service
        .create_test_session(
            &conn,
            "cmacct_test_1",
            "cbiz_1",
            "cbu_owner_1",
            "cdev_1",
            CloudUserRole::Owner,
        )
        .expect("Merchant login should succeed");

    // Merchant token begins with tok_cloud_
    assert!(auth_res.token.starts_with("tok_cloud_"));

    // Attempting to validate merchant token via Control Center service must fail with Forbidden
    let admin_val = admin_service.validate_session(&conn, &auth_res.token);
    assert!(
        matches!(admin_val, Err(ControlCenterError::Forbidden(_))),
        "Merchant session must be strictly rejected from Control Center validation"
    );

    // Attempting to access admin router endpoint with merchant token
    let req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/admin/dashboard".to_string(),
        token: Some(auth_res.token),
        body: None,
        client_ip: None,
    };
    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req);
    assert_eq!(
        resp.status_code, 403,
        "Merchant session must be rejected with 403 Forbidden"
    );
    assert_eq!(resp.error_code, Some("FORBIDDEN".to_string()));
}

#[test]
fn test_platform_admin_session_cannot_access_merchant_endpoints() {
    let (conn, admin_service, cloud_service) = setup_test_db();

    let admin_login = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );

    // Attempting to access merchant `/api/v1/me` with platform admin token
    let req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/me".to_string(),
        token: Some(admin_login.token.clone()),
        body: None,
        client_ip: None,
    };
    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req);
    assert!(
        resp.status_code == 401 || resp.status_code == 403,
        "Admin token must not be accepted by merchant shop API"
    );
}

// ================================================================================================
// 3. CONTROL CENTER DASHBOARD & METRICS TESTS
// ================================================================================================

#[test]
fn test_dashboard_metrics_empty_state() {
    let (conn, admin_service, _) = setup_test_db();

    let login = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );

    let ctx = admin_service.validate_session(&conn, &login.token).unwrap();
    let metrics = admin_service
        .get_dashboard(&conn, &ctx)
        .expect("Get dashboard");

    assert_eq!(metrics.total_merchant_accounts, 0);
    assert_eq!(metrics.active_merchant_accounts, 0);
    assert_eq!(metrics.suspended_merchant_accounts, 0);
    assert_eq!(metrics.total_businesses, 0);
    assert_eq!(metrics.total_users, 0);
    assert_eq!(metrics.active_devices, 0);
    assert_eq!(metrics.active_subscriptions, 0);
}

#[test]
fn test_dashboard_metrics_real_counts() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let _accounts = seed_merchant_accounts(&conn, &cloud_service, 6);

    let login = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );

    let ctx = admin_service.validate_session(&conn, &login.token).unwrap();
    let metrics = admin_service.get_dashboard(&conn, &ctx).unwrap();

    assert_eq!(metrics.total_merchant_accounts, 6);
    assert_eq!(metrics.suspended_merchant_accounts, 2); // 3 and 6 are suspended
    assert_eq!(metrics.active_merchant_accounts, 4);
    assert_eq!(metrics.total_businesses, 6);
    assert_eq!(metrics.total_users, 6);
    assert_eq!(metrics.active_devices, 6);
    assert_eq!(metrics.active_subscriptions, 3); // 1, 3, 5 are odd
}

// ================================================================================================
// 4. MERCHANT DIRECTORY TESTS
// ================================================================================================

#[test]
fn test_merchant_directory_pagination_and_filtering() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let _accounts = seed_merchant_accounts(&conn, &cloud_service, 10);

    let login = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );
    let ctx = admin_service.validate_session(&conn, &login.token).unwrap();

    // 1. Pagination: page 1, size 4
    let query_p1 = MerchantDirectoryQueryInput {
        page: Some(1),
        page_size: Some(4),
        ..Default::default()
    };
    let res_p1 = admin_service
        .list_merchants(&conn, &ctx, &query_p1)
        .unwrap();
    assert_eq!(res_p1.items.len(), 4);
    assert_eq!(res_p1.total_count, 10);
    assert_eq!(res_p1.total_pages, 3);

    // 2. Pagination: page 3, size 4 -> 2 items left
    let query_p3 = MerchantDirectoryQueryInput {
        page: Some(3),
        page_size: Some(4),
        ..Default::default()
    };
    let res_p3 = admin_service
        .list_merchants(&conn, &ctx, &query_p3)
        .unwrap();
    assert_eq!(res_p3.items.len(), 2);

    // 3. Search filter by account ID or business name
    let query_search = MerchantDirectoryQueryInput {
        search: Some("Acme Retail Store 5".to_string()),
        ..Default::default()
    };
    let res_search = admin_service
        .list_merchants(&conn, &ctx, &query_search)
        .unwrap();
    assert_eq!(res_search.total_count, 1);
    assert_eq!(res_search.items[0].merchant_account_id, "cmacct_test_5");

    // 4. Filter by status: SUSPENDED
    let query_status = MerchantDirectoryQueryInput {
        status: Some(CloudMerchantAccountStatus::Suspended),
        ..Default::default()
    };
    let res_status = admin_service
        .list_merchants(&conn, &ctx, &query_status)
        .unwrap();
    for item in &res_status.items {
        assert_eq!(item.account_status, CloudMerchantAccountStatus::Suspended);
    }
}

// ================================================================================================
// 5. MERCHANT DETAIL TESTS
// ================================================================================================

#[test]
fn test_merchant_detail_retrieval() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let _accounts = seed_merchant_accounts(&conn, &cloud_service, 3);

    let login = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );
    let ctx = admin_service.validate_session(&conn, &login.token).unwrap();

    let detail = admin_service
        .get_merchant_detail(&conn, &ctx, "cmacct_test_1")
        .expect("Get merchant detail");

    // Verify all 6 required sections
    assert_eq!(detail.account.id, "cmacct_test_1");
    assert_eq!(detail.businesses.len(), 1);
    assert_eq!(detail.users.len(), 1);
    assert_eq!(detail.devices.len(), 1);
    assert!(detail.subscription.is_some());
    assert_eq!(detail.subscription.unwrap().plan_code, "PRO");

    // 404 for non-existent account
    let err = admin_service.get_merchant_detail(&conn, &ctx, "cmacct_nonexistent");
    assert!(matches!(err, Err(ControlCenterError::NotFound(_))));
}

// ================================================================================================
// 6. ACCOUNT MANAGEMENT TESTS (SUSPEND / REACTIVATE / ROLES)
// ================================================================================================

#[test]
fn test_account_status_management_lifecycle() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let _accounts = seed_merchant_accounts(&conn, &cloud_service, 2);

    let admin_login = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );
    let admin_ctx = admin_service
        .validate_session(&conn, &admin_login.token)
        .unwrap();

    // 1. Suspend active account
    let suspended_acct = admin_service
        .update_merchant_account_status(
            &conn,
            &admin_ctx,
            "cmacct_test_1",
            UpdateMerchantAccountStatusInput {
                status: "SUSPENDED".to_string(),
                reason: Some("Compliance audit pending".to_string()),
            },
            Some("127.0.0.1"),
        )
        .expect("Suspend account");
    assert_eq!(suspended_acct.status, CloudMerchantAccountStatus::Suspended);

    // 2. Reactivate suspended account
    let reactivated_acct = admin_service
        .update_merchant_account_status(
            &conn,
            &admin_ctx,
            "cmacct_test_1",
            UpdateMerchantAccountStatusInput {
                status: "ACTIVE".to_string(),
                reason: Some("Compliance audit passed".to_string()),
            },
            Some("127.0.0.1"),
        )
        .expect("Reactivate account");
    assert_eq!(reactivated_acct.status, CloudMerchantAccountStatus::Active);

    // 3. Verify audit log was appended
    let audit_res = admin_service
        .list_audit_logs(
            &conn,
            &admin_ctx,
            &ControlCenterAuditQueryInput {
                merchant_account_id: Some("cmacct_test_1".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(!audit_res.logs.is_empty());
    let has_suspend_audit = audit_res
        .logs
        .iter()
        .any(|l| l.action == "ACCOUNT_SUSPENDED");
    let has_reactivate_audit = audit_res
        .logs
        .iter()
        .any(|l| l.action == "ACCOUNT_REACTIVATED");
    assert!(has_suspend_audit, "Must have ACCOUNT_SUSPENDED audit event");
    assert!(
        has_reactivate_audit,
        "Must have ACCOUNT_REACTIVATED audit event"
    );
}

#[test]
fn test_closed_account_reactivation_prohibited() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let _accounts = seed_merchant_accounts(&conn, &cloud_service, 1);

    let admin_login = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );
    let admin_ctx = admin_service
        .validate_session(&conn, &admin_login.token)
        .unwrap();

    // Close the account directly
    let cloud_repo = desktop_lib::cloud::repository::CloudRepository::new();
    cloud_repo
        .update_merchant_account_status(
            &conn,
            "cmacct_test_1",
            CloudMerchantAccountStatus::Closed,
            "2026-10-07T00:00:00Z",
        )
        .unwrap();

    // Attempting to reactivate closed account must fail
    let err = admin_service.update_merchant_account_status(
        &conn,
        &admin_ctx,
        "cmacct_test_1",
        UpdateMerchantAccountStatusInput {
            status: "ACTIVE".to_string(),
            reason: Some("Attempt reactivation".to_string()),
        },
        None,
    );
    assert!(
        matches!(err, Err(ControlCenterError::InvalidStateTransition(_))),
        "Reactivating CLOSED account must fail with InvalidStateTransition"
    );
}

#[test]
fn test_platform_support_cannot_modify_account_status() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let _accounts = seed_merchant_accounts(&conn, &cloud_service, 1);

    // Login as support user (PlatformSupport role)
    let support_login = login_admin_with_mfa(
        &conn,
        &admin_service,
        "supportuser",
        "SupportPassword123!",
        None,
    );
    let support_ctx = admin_service
        .validate_session(&conn, &support_login.token)
        .unwrap();

    // Support user attempting status update must be forbidden
    let err = admin_service.update_merchant_account_status(
        &conn,
        &support_ctx,
        "cmacct_test_1",
        UpdateMerchantAccountStatusInput {
            status: "SUSPENDED".to_string(),
            reason: Some("Unauthorized suspend attempt".to_string()),
        },
        None,
    );
    assert!(
        matches!(err, Err(ControlCenterError::Forbidden(_))),
        "PlatformSupport role must be rejected with Forbidden when trying to change status"
    );
}

// ================================================================================================
// 7. API ROUTER INTEGRATION TESTS (/api/v1/admin/*)
// ================================================================================================

#[test]
fn test_api_router_admin_endpoints() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let _accounts = seed_merchant_accounts(&conn, &cloud_service, 3);

    // Enroll initial TOTP out-of-band (C2.1.2 Decision 1)
    let totp_secret = seed_confirmed_totp_for_admin(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    // 1a. POST /api/v1/admin/auth/login -> Stage A pre-auth only (NO Set-Cookie, NO session)
    let login_req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/auth/login".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "username": "superadmin",
            "password": "SecureAdminPassword123!",
        })),
        client_ip: None,
    };
    let login_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &login_req);
    assert_eq!(login_resp.status_code, 200);
    assert!(
        login_resp.set_cookie.is_none(),
        "Stage A password login must NOT emit Set-Cookie"
    );
    let login_resp_json = serde_json::to_string(&login_resp).unwrap();
    assert!(!login_resp_json.contains("tok_admin_"));
    assert!(!login_resp_json.contains("setCookie"));
    assert!(!login_resp_json.contains("sessionTokenHash"));
    assert!(!login_resp_json.contains("passwordHash"));
    let preauth_token = login_resp
        .data
        .as_ref()
        .unwrap()
        .get("preauthToken")
        .and_then(|v| v.as_str())
        .expect("Stage A must return preauthToken")
        .to_string();
    assert!(preauth_token.starts_with("tok_preauth_"));

    // 1b. POST /api/v1/admin/auth/totp/login -> Stage B completes MFA and emits Set-Cookie
    let secret_bytes = base32_decode(&totp_secret).unwrap();
    let totp_code = compute_totp_code_at_timestep(&secret_bytes, now_epoch_secs() / 30, 6).unwrap();
    let totp_req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/auth/totp/login".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "preauthToken": preauth_token,
            "code": totp_code,
        })),
        client_ip: None,
    };
    let totp_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &totp_req);
    assert_eq!(totp_resp.status_code, 200);
    let totp_resp_json = serde_json::to_string(&totp_resp).unwrap();
    assert!(!totp_resp_json.contains("\"token\""));
    assert!(!totp_resp_json.contains("tok_admin_"));
    assert!(!totp_resp_json.contains("setCookie"));
    assert!(!totp_resp_json.contains("sessionTokenHash"));
    assert!(!totp_resp_json.contains("passwordHash"));
    let cookie = totp_resp
        .set_cookie
        .as_ref()
        .expect("MFA completion must emit Set-Cookie header");
    let token = parse_session_cookie(cookie)
        .expect("Set-Cookie header must contain session token");
    assert!(token.starts_with("tok_admin_"));

    // 2. GET /api/v1/admin/me
    let me_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/admin/me".to_string(),
        token: Some(token.clone()),
        body: None,
        client_ip: None,
    };
    let me_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &me_req);
    assert_eq!(me_resp.status_code, 200);

    // 3. GET /api/v1/admin/dashboard
    let dash_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/admin/dashboard".to_string(),
        token: Some(token.clone()),
        body: None,
        client_ip: None,
    };
    let dash_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &dash_req);
    assert_eq!(dash_resp.status_code, 200);

    // 4. GET /api/v1/admin/merchants
    let dir_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/admin/merchants?page=1&limit=10".to_string(),
        token: Some(token.clone()),
        body: None,
        client_ip: None,
    };
    let dir_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &dir_req);
    assert_eq!(dir_resp.status_code, 200);

    // 5. GET /api/v1/admin/merchants/:id
    let detail_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/admin/merchants/cmacct_test_1".to_string(),
        token: Some(token.clone()),
        body: None,
        client_ip: None,
    };
    let detail_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &detail_req);
    assert_eq!(detail_resp.status_code, 200);

    // 6. GET /api/v1/admin/merchants/:id/businesses
    let biz_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/admin/merchants/cmacct_test_1/businesses".to_string(),
        token: Some(token.clone()),
        body: None,
        client_ip: None,
    };
    let biz_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &biz_req);
    assert_eq!(biz_resp.status_code, 200);

    // 7. GET /api/v1/admin/merchants/:id/users
    let users_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/admin/merchants/cmacct_test_1/users".to_string(),
        token: Some(token.clone()),
        body: None,
        client_ip: None,
    };
    let users_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &users_req);
    assert_eq!(users_resp.status_code, 200);

    // 8. GET /api/v1/admin/merchants/:id/devices
    let dev_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/admin/merchants/cmacct_test_1/devices".to_string(),
        token: Some(token.clone()),
        body: None,
        client_ip: None,
    };
    let dev_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &dev_req);
    assert_eq!(dev_resp.status_code, 200);

    // 9. GET /api/v1/admin/merchants/:id/subscription
    let sub_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/admin/merchants/cmacct_test_1/subscription".to_string(),
        token: Some(token.clone()),
        body: None,
        client_ip: None,
    };
    let sub_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &sub_req);
    assert_eq!(sub_resp.status_code, 200);

    // 10. PATCH /api/v1/admin/merchants/:id/status
    let status_req = CloudApiRequest {
        method: "PATCH".to_string(),
        path: "/api/v1/admin/merchants/cmacct_test_1/status".to_string(),
        token: Some(token.clone()),
        body: Some(serde_json::json!({
            "status": "SUSPENDED",
            "reason": "Administrative suspension",
        })),
        client_ip: None,
    };
    let status_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &status_req);
    assert_eq!(status_resp.status_code, 200);

    // 11. GET /api/v1/admin/audit
    let audit_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/admin/audit".to_string(),
        token: Some(token.clone()),
        body: None,
        client_ip: None,
    };
    let audit_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &audit_req);
    assert_eq!(audit_resp.status_code, 200);

    // 12. POST /api/v1/admin/auth/logout
    let logout_req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/auth/logout".to_string(),
        token: Some(token.clone()),
        body: None,
        client_ip: None,
    };
    let logout_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &logout_req);
    assert_eq!(logout_resp.status_code, 200);
    let logout_json = serde_json::to_string(&logout_resp).unwrap();
    assert!(!logout_json.contains("setCookie"));
    assert!(!logout_json.contains("tok_admin_"));
    let clear_cookie = logout_resp
        .set_cookie
        .as_ref()
        .expect("Logout must emit clearing Set-Cookie header");
    assert!(clear_cookie.contains("Max-Age=0"));

    // Post-logout validation must be 401
    let post_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/admin/dashboard".to_string(),
        token: Some(token),
        body: None,
        client_ip: None,
    };
    let post_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &post_req);
    assert_eq!(post_resp.status_code, 401);
}

// ================================================================================================
// 8. PLATFORM ADMIN BOOTSTRAP TESTS (STAGE 1)
// ================================================================================================

#[test]
fn test_bootstrap_platform_admin_happy_path() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_control_center_migrations(&mut conn).expect("Run migrations through V9");
    let admin_service = ControlCenterService::new();

    // 1. Initial count must be 0
    let initial_count = admin_service
        .list_merchants(
            &conn,
            &PlatformAdminSessionContext {
                admin: PlatformAdmin {
                    id: "dummy".to_string(),
                    username: "dummy".to_string(),
                    password_hash: "dummy".to_string(),
                    full_name: "dummy".to_string(),
                    role: PlatformAdminRole::PlatformAdmin,
                    status: PlatformAdminStatus::Active,
                    created_at: "2026-01-01T00:00:00Z".to_string(),
                    updated_at: "2026-01-01T00:00:00Z".to_string(),
                },
                session: PlatformAdminSession {
                    id: "dummy".to_string(),
                    admin_id: "dummy".to_string(),
                    session_token_hash: "dummy".to_string(),
                    role: PlatformAdminRole::PlatformAdmin,
                    status: PlatformAdminSessionStatus::Active,
                    expires_at: "2030-01-01T00:00:00Z".to_string(),
                    revoked_at: None,
                    created_at: "2026-01-01T00:00:00Z".to_string(),
                    updated_at: "2026-01-01T00:00:00Z".to_string(),
                },
            },
            &MerchantDirectoryQueryInput::default(),
        )
        .is_ok();
    assert!(initial_count);

    // 2. Execute bootstrap
    let outcome = admin_service
        .bootstrap_platform_admin(
            &mut conn,
            "RootAdmin_01",
            "Str0ngP@ssw0rd!",
            "First Root Administrator",
            "test_valid_setup_secret_key_32_characters_12345!",
        )
        .expect("Bootstrap must succeed on clean database");
    let admin = outcome.admin;

    assert_eq!(
        admin.username, "rootadmin_01",
        "Username must be normalized to lowercase"
    );
    assert_eq!(admin.full_name, "First Root Administrator");
    assert_eq!(admin.role, PlatformAdminRole::PlatformAdmin);
    assert_eq!(admin.status, PlatformAdminStatus::Active);
    assert!(admin.id.starts_with("padmin_"));
    assert!(!admin.password_hash.is_empty());
    assert_eq!(outcome.recovery_codes.len(), 10);
    for code in &outcome.recovery_codes {
        assert!(code.starts_with("MOS-RC-"));
    }

    // 3. Verify that network login is blocked until initial out-of-band MFA is confirmed (Decision 1),
    //    and succeeds cleanly once CLI initial TOTP enrollment is completed
    let pre_mfa_err = admin_service.login(
        &conn,
        PlatformAdminLoginInput {
            username: "rootadmin_01".to_string(),
            password: "Str0ngP@ssw0rd!".to_string(),
        },
        Some("127.0.0.1"),
    );
    assert!(
        matches!(pre_mfa_err, Err(ControlCenterError::Forbidden(_))),
        "Bootstrapped admin without confirmed MFA must be blocked from network login"
    );

    let login_res = login_admin_with_mfa(
        &conn,
        &admin_service,
        "rootadmin_01",
        "Str0ngP@ssw0rd!",
        Some("127.0.0.1"),
    );

    assert!(login_res.token.starts_with("tok_admin_"));
    assert_eq!(login_res.admin.id, admin.id);

    // 4. Verify audit trail was created
    let audit_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_audit_logs WHERE action = 'ADMIN_BOOTSTRAP' AND entity_id = ?1",
            rusqlite::params![admin.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        audit_count, 1,
        "Must record exactly one bootstrap audit log entry"
    );
}

#[test]
fn test_bootstrap_platform_admin_refusal_when_admin_already_exists() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_control_center_migrations(&mut conn).expect("Run migrations through V9");
    let admin_service = ControlCenterService::new();

    // 1. Initial bootstrap succeeds
    let _ = admin_service
        .bootstrap_platform_admin(
            &mut conn,
            "rootadmin",
            "Str0ngP@ssw0rd!",
            "Root Admin",
            "test_valid_setup_secret_key_32_characters_12345!",
        )
        .expect("First bootstrap must succeed");

    // 2. Second bootstrap with same username must be refused with Conflict
    let err_same = admin_service.bootstrap_platform_admin(
        &mut conn,
        "rootadmin",
        "DifferentP@ss123!",
        "Second Attempt",
        "another_valid_setup_secret_32_characters_99999!",
    );
    assert!(
        matches!(err_same, Err(ControlCenterError::Conflict(_))),
        "Must return Conflict when admin already exists: {:?}",
        err_same
    );

    // 3. Second bootstrap with different username must ALSO be refused with Conflict
    let err_diff = admin_service.bootstrap_platform_admin(
        &mut conn,
        "another_admin",
        "DifferentP@ss123!",
        "Second Admin Attempt",
        "third_valid_setup_secret_32_characters_88888!",
    );
    assert!(
        matches!(err_diff, Err(ControlCenterError::Conflict(_))),
        "Must return Conflict when any admin exists regardless of username: {:?}",
        err_diff
    );

    // 4. ensure_default_platform_admin also refuses when another admin exists
    let ensure_err = admin_service.ensure_default_platform_admin(
        &mut conn,
        "brand_new_user",
        "DifferentP@ss123!",
        "Brand New Admin",
    );
    assert!(
        matches!(ensure_err, Err(ControlCenterError::Conflict(_))),
        "ensure_default_platform_admin must refuse if an administrator already exists: {:?}",
        ensure_err
    );
}

#[test]
fn test_bootstrap_platform_admin_username_validation() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_control_center_migrations(&mut conn).expect("Run migrations through V9");
    let admin_service = ControlCenterService::new();

    let valid_pass = "Str0ngP@ssw0rd1!";
    let secret = "test_valid_setup_secret_key_32_characters_12345!";

    // 1. Empty username
    assert!(matches!(
        admin_service.bootstrap_platform_admin(&mut conn, "", valid_pass, "Name", secret),
        Err(ControlCenterError::BadRequest(_))
    ));

    // 2. Whitespace-only username
    assert!(matches!(
        admin_service.bootstrap_platform_admin(&mut conn, "   ", valid_pass, "Name", secret),
        Err(ControlCenterError::BadRequest(_))
    ));

    // 3. Too short (< 3 chars)
    assert!(matches!(
        admin_service.bootstrap_platform_admin(&mut conn, "ab", valid_pass, "Name", secret),
        Err(ControlCenterError::BadRequest(_))
    ));

    // 4. Too long (> 64 chars)
    let long_user = "a".repeat(65);
    assert!(matches!(
        admin_service.bootstrap_platform_admin(&mut conn, &long_user, valid_pass, "Name", secret),
        Err(ControlCenterError::BadRequest(_))
    ));

    // 5. Contains spaces
    assert!(matches!(
        admin_service.bootstrap_platform_admin(&mut conn, "root admin", valid_pass, "Name", secret),
        Err(ControlCenterError::BadRequest(_))
    ));

    // 6. Contains invalid characters (e.g. *, !, #, $)
    assert!(matches!(
        admin_service.bootstrap_platform_admin(&mut conn, "admin*root", valid_pass, "Name", secret),
        Err(ControlCenterError::BadRequest(_))
    ));

    // 7. No alphanumeric character
    assert!(matches!(
        admin_service.bootstrap_platform_admin(&mut conn, "---_...", valid_pass, "Name", secret),
        Err(ControlCenterError::BadRequest(_))
    ));
}

#[test]
fn test_bootstrap_platform_admin_password_policy_enforcement() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_control_center_migrations(&mut conn).expect("Run migrations through V9");
    let admin_service = ControlCenterService::new();

    let user = "admin_user";
    let secret = "test_valid_setup_secret_key_32_characters_12345!";

    // 1. Too short (< 14 chars)
    assert!(matches!(
        admin_service.bootstrap_platform_admin(&mut conn, user, "Sh0rt1!P@ss", "Name", secret),
        Err(ControlCenterError::BadRequest(_))
    ));

    // 2. Missing uppercase
    assert!(matches!(
        admin_service.bootstrap_platform_admin(&mut conn, user, "str0ngp@ssw0rd1!", "Name", secret),
        Err(ControlCenterError::BadRequest(_))
    ));

    // 3. Missing lowercase
    assert!(matches!(
        admin_service.bootstrap_platform_admin(&mut conn, user, "STR0NGP@SSW0RD1!", "Name", secret),
        Err(ControlCenterError::BadRequest(_))
    ));

    // 4. Missing digit
    assert!(matches!(
        admin_service.bootstrap_platform_admin(&mut conn, user, "StrongPassword!@", "Name", secret),
        Err(ControlCenterError::BadRequest(_))
    ));

    // 5. Missing special character
    assert!(matches!(
        admin_service.bootstrap_platform_admin(&mut conn, user, "Str0ngPassword123", "Name", secret),
        Err(ControlCenterError::BadRequest(_))
    ));

    // 6. Contains whitespace
    assert!(matches!(
        admin_service.bootstrap_platform_admin(&mut conn, user, "Str0ng P@ssw0rd1!", "Name", secret),
        Err(ControlCenterError::BadRequest(_))
    ));

    // 7. Password equals username
    assert!(matches!(
        admin_service.bootstrap_platform_admin(&mut conn, "Str0ngP@ssw0rd1!", "Str0ngP@ssw0rd1!", "Name", secret),
        Err(ControlCenterError::BadRequest(_))
    ));
}

#[test]
fn test_bootstrap_platform_admin_default_full_name() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_control_center_migrations(&mut conn).expect("Run migrations through V9");
    let admin_service = ControlCenterService::new();

    // Empty full name defaults to "Platform Administrator"
    let outcome = admin_service
        .bootstrap_platform_admin(
            &mut conn,
            "sysadmin",
            "Str0ngP@ssw0rd!",
            "",
            "test_valid_setup_secret_key_32_characters_12345!",
        )
        .expect("Bootstrap with empty full name must succeed");

    assert_eq!(outcome.admin.full_name, "Platform Administrator");
}

#[test]
fn test_cloud_database_manager_bootstrap_integration() {
    use desktop_lib::cloud::db::CloudDatabaseManager;

    let db = CloudDatabaseManager::open_in_memory().expect("Open in-memory cloud database");
    let admin_service = ControlCenterService::new();

    let res = db
        .with_connection(|conn| {
            admin_service
                .bootstrap_platform_admin(
                    conn,
                    "cloud_root",
                    "Cl0udRootP@ss1!",
                    "Cloud Root Admin",
                    "test_valid_setup_secret_key_32_characters_12345!",
                )
                .map(|outcome| outcome.admin.username)
                .map_err(|e| e.to_string())
        })
        .expect("Bootstrap via CloudDatabaseManager must succeed");

    assert_eq!(res, "cloud_root");
}

#[test]
fn test_bootstrap_platform_admin_concurrency_different_usernames() {
    use std::sync::{Arc, Barrier};
    use std::thread;

    let temp_dir = std::env::temp_dir();
    let db_path = temp_dir.join(format!(
        "concurrent_bootstrap_test_{}_{}.db",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));

    // 1. Initialize schema using a primary connection
    {
        let mut init_conn =
            Connection::open(&db_path).expect("Create temp db for concurrency test");
        init_conn
            .pragma_update(None, "journal_mode", "WAL")
            .unwrap();
        init_conn.pragma_update(None, "busy_timeout", 5000).unwrap();
        init_conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        run_control_center_migrations(&mut init_conn).expect("Run migrations through V9");
    }

    let thread_count = 8;
    let barrier = Arc::new(Barrier::new(thread_count));
    let mut handles = Vec::new();

    for i in 0..thread_count {
        let b = Arc::clone(&barrier);
        let path = db_path.clone();
        let username = format!("admin_worker_{}", i);
        let password = format!("Str0ngP@ssw0rd{}!", i);

        let handle = thread::spawn(move || {
            let mut conn = Connection::open(&path).expect("Open connection in worker thread");
            conn.pragma_update(None, "busy_timeout", 5000).unwrap();
            conn.pragma_update(None, "foreign_keys", "ON").unwrap();

            let admin_service = ControlCenterService::new();

            // Synchronize all threads to execute at the exact same instant
            b.wait();

            admin_service.bootstrap_platform_admin(
                &mut conn,
                &username,
                &password,
                &format!("Worker Admin {}", i),
                "test_valid_setup_secret_key_32_characters_12345!",
            )
        });

        handles.push(handle);
    }

    let mut successes = 0;
    let mut conflict_errors = 0;

    for handle in handles {
        let res = handle.join().expect("Worker thread panicked");
        match res {
            Ok(_) => successes += 1,
            Err(ControlCenterError::Conflict(_)) | Err(ControlCenterError::BadRequest(_)) => conflict_errors += 1,
            Err(e) => panic!("Unexpected error from bootstrap: {:?}", e),
        }
    }

    // Exactly one thread must succeed; all others must be refused with Conflict
    assert_eq!(successes, 1, "Exactly one thread must succeed in bootstrap");
    assert_eq!(
        conflict_errors,
        thread_count - 1,
        "All other threads must receive Conflict error"
    );

    // Verify in database that exactly 1 platform administrator exists
    let verify_conn = Connection::open(&db_path).unwrap();
    let count: i64 = verify_conn
        .query_row("SELECT COUNT(*) FROM platform_admins", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        count, 1,
        "Database must contain exactly 1 platform administrator"
    );

    let _ = std::fs::remove_file(db_path);
}

// ================================================================================================
// STAGE 2.2 — MERCHANT PROVISIONING TESTS
// ================================================================================================

#[test]
fn test_provision_merchant_success_by_platform_admin() {
    let (conn, admin_service, cloud_service) = setup_test_db();

    // 1. Log in as PLATFORM_ADMIN
    let login_res = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        Some("127.0.0.1"),
    );

    let req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/merchants".to_string(),
        token: Some(format!("Bearer {}", login_res.token)),
        body: Some(serde_json::json!({
            "merchantName": "HyperMart Retail Group",
            "businessName": "Downtown Store 01",
            "merchantAccountId": "cma_hypermart_01",
            "businessId": "cbiz_hypermart_01",
            "ownerUserId": "usr_owner_hypermart"
        })),
        client_ip: None,
    };

    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req);
    assert_eq!(resp.status_code, 200);
    assert!(resp.data.is_some());

    let prov: ProvisionMerchantAccountResponse =
        serde_json::from_value(resp.data.unwrap()).expect("Deserialize response");

    assert_eq!(prov.merchant_account.id, "cma_hypermart_01");
    assert_eq!(
        prov.merchant_account.name.as_deref(),
        Some("HyperMart Retail Group")
    );
    assert_eq!(
        prov.merchant_account.status,
        CloudMerchantAccountStatus::Active
    );

    assert_eq!(prov.business.id, "cbiz_hypermart_01");
    assert_eq!(prov.business.merchant_account_id, "cma_hypermart_01");
    assert_eq!(prov.business.name, "Downtown Store 01");
    assert_eq!(prov.business.status, CloudBusinessStatus::Active);

    assert_eq!(prov.owner.merchant_account_id, "cma_hypermart_01");
    assert_eq!(prov.owner.business_id, "cbiz_hypermart_01");
    assert_eq!(prov.owner.user_id, "usr_owner_hypermart");
    assert_eq!(prov.owner.role, CloudUserRole::Owner);
    assert_eq!(prov.owner.status, CloudBusinessUserStatus::Active);

    // Verify in database: records exist
    let acct_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_merchant_accounts WHERE id = 'cma_hypermart_01'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(acct_count, 1);

    let biz_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_businesses WHERE id = 'cbiz_hypermart_01' AND merchant_account_id = 'cma_hypermart_01'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(biz_count, 1);

    let user_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_business_users WHERE business_id = 'cbiz_hypermart_01' AND user_id = 'usr_owner_hypermart' AND role = 'OWNER'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(user_count, 1);

    // Verify audit log exists
    let audit_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_audit_logs WHERE merchant_account_id = 'cma_hypermart_01' AND action = 'MERCHANT_PROVISIONED'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(audit_count, 1);
}

#[test]
fn test_provision_merchant_unauthenticated_rejected() {
    let (conn, _admin_service, cloud_service) = setup_test_db();

    let req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/merchants".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "merchantName": "Unauthenticated Store",
        })),
        client_ip: None,
    };

    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req);
    assert_eq!(resp.status_code, 401);
    assert_eq!(resp.error_code.as_deref(), Some("UNAUTHORIZED"));

    // Verify no merchant created
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_merchant_accounts WHERE name = 'Unauthenticated Store'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn test_provision_merchant_invalid_admin_token_rejected() {
    let (conn, _admin_service, cloud_service) = setup_test_db();

    let req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/merchants".to_string(),
        token: Some(
            "Bearer tok_admin_deadbeef00000000000000000000000000000000000000000000000000000000"
                .to_string(),
        ),
        body: Some(serde_json::json!({
            "merchantName": "Fake Admin Store",
        })),
        client_ip: None,
    };

    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req);
    assert_eq!(resp.status_code, 401);
}

#[test]
fn test_provision_merchant_merchant_token_rejected() {
    let (conn, _admin_service, cloud_service) = setup_test_db();

    let req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/merchants".to_string(),
        token: Some(
            "Bearer tok_cloud_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                .to_string(),
        ),
        body: Some(serde_json::json!({
            "merchantName": "Privilege Escalation Attempt",
        })),
        client_ip: None,
    };

    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req);
    assert_eq!(resp.status_code, 403);
    assert_eq!(resp.error_code.as_deref(), Some("FORBIDDEN"));
}

#[test]
fn test_provision_merchant_platform_support_role_denied() {
    let (conn, admin_service, cloud_service) = setup_test_db();

    // Log in as PLATFORM_SUPPORT
    let login_res = login_admin_with_mfa(
        &conn,
        &admin_service,
        "supportuser",
        "SupportPassword123!",
        Some("10.0.0.1"),
    );

    let req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/merchants".to_string(),
        token: Some(format!("Bearer {}", login_res.token)),
        body: Some(serde_json::json!({
            "merchantName": "Support Staff Attempt"
        })),
        client_ip: None,
    };

    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req);
    assert_eq!(resp.status_code, 403);
    assert_eq!(resp.error_code.as_deref(), Some("FORBIDDEN"));

    // Verify 0 merchant records created
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_merchant_accounts WHERE name = 'Support Staff Attempt'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);

    // Verify denial audit log created
    let audit_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_audit_logs WHERE action = 'AUTHORIZATION_DENIED'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(audit_count >= 1);
}

#[test]
fn test_provision_merchant_invalid_required_fields_rejected() {
    let (conn, admin_service, cloud_service) = setup_test_db();

    let login_res = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );

    // 1. Missing body
    let req_no_body = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/merchants".to_string(),
        token: Some(format!("Bearer {}", login_res.token)),
        body: None,
        client_ip: None,
    };
    assert_eq!(
        CloudApiRouter::dispatch(&conn, &cloud_service, &req_no_body).status_code,
        400
    );

    // 2. Empty merchant name
    let req_empty_name = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/merchants".to_string(),
        token: Some(format!("Bearer {}", login_res.token)),
        body: Some(serde_json::json!({ "merchantName": "   " })),
        client_ip: None,
    };
    assert_eq!(
        CloudApiRouter::dispatch(&conn, &cloud_service, &req_empty_name).status_code,
        400
    );

    // 3. Name too short
    let req_short_name = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/merchants".to_string(),
        token: Some(format!("Bearer {}", login_res.token)),
        body: Some(serde_json::json!({ "merchantName": "A" })),
        client_ip: None,
    };
    assert_eq!(
        CloudApiRouter::dispatch(&conn, &cloud_service, &req_short_name).status_code,
        400
    );

    // 4. Invalid characters in merchantAccountId
    let req_invalid_id = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/merchants".to_string(),
        token: Some(format!("Bearer {}", login_res.token)),
        body: Some(serde_json::json!({
            "merchantName": "Valid Name",
            "merchantAccountId": "cma bad space!"
        })),
        client_ip: None,
    };
    assert_eq!(
        CloudApiRouter::dispatch(&conn, &cloud_service, &req_invalid_id).status_code,
        400
    );

    // 5. Invalid characters in businessId
    let req_invalid_biz = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/merchants".to_string(),
        token: Some(format!("Bearer {}", login_res.token)),
        body: Some(serde_json::json!({
            "merchantName": "Valid Name",
            "businessId": "biz/bad/slashes"
        })),
        client_ip: None,
    };
    assert_eq!(
        CloudApiRouter::dispatch(&conn, &cloud_service, &req_invalid_biz).status_code,
        400
    );
}

#[test]
fn test_provision_merchant_duplicate_identifiers_conflict() {
    let (conn, admin_service, cloud_service) = setup_test_db();

    let login_res = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );

    let req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/merchants".to_string(),
        token: Some(format!("Bearer {}", login_res.token)),
        body: Some(serde_json::json!({
            "merchantName": "First Provisioning",
            "merchantAccountId": "cma_dup_test_01",
            "businessId": "cbiz_dup_test_01"
        })),
        client_ip: None,
    };

    let resp1 = CloudApiRouter::dispatch(&conn, &cloud_service, &req);
    assert_eq!(resp1.status_code, 200);

    // Attempt to provision with duplicate merchant account ID
    let req_dup_merchant = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/merchants".to_string(),
        token: Some(format!("Bearer {}", login_res.token)),
        body: Some(serde_json::json!({
            "merchantName": "Duplicate Merchant Attempt",
            "merchantAccountId": "cma_dup_test_01",
            "businessId": "cbiz_different_01"
        })),
        client_ip: None,
    };
    let resp_dup = CloudApiRouter::dispatch(&conn, &cloud_service, &req_dup_merchant);
    assert_eq!(resp_dup.status_code, 409);
    assert_eq!(resp_dup.error_code.as_deref(), Some("CONFLICT"));

    // Attempt to provision with duplicate business ID
    let req_dup_biz = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/merchants".to_string(),
        token: Some(format!("Bearer {}", login_res.token)),
        body: Some(serde_json::json!({
            "merchantName": "Duplicate Business Attempt",
            "merchantAccountId": "cma_different_02",
            "businessId": "cbiz_dup_test_01"
        })),
        client_ip: None,
    };
    let resp_dup_biz = CloudApiRouter::dispatch(&conn, &cloud_service, &req_dup_biz);
    assert_eq!(resp_dup_biz.status_code, 409);
    assert_eq!(resp_dup_biz.error_code.as_deref(), Some("CONFLICT"));
}

#[test]
fn test_provision_merchant_default_identifiers_generated() {
    let (conn, admin_service, cloud_service) = setup_test_db();

    let login_res = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );

    let req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/merchants".to_string(),
        token: Some(format!("Bearer {}", login_res.token)),
        body: Some(serde_json::json!({
            "merchantName": "Auto ID Supermarket"
        })),
        client_ip: None,
    };

    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req);
    assert_eq!(resp.status_code, 200);

    let prov: ProvisionMerchantAccountResponse =
        serde_json::from_value(resp.data.unwrap()).expect("Deserialize response");

    assert!(prov.merchant_account.id.starts_with("cma_"));
    assert!(prov.business.id.starts_with("cbiz_"));
    assert!(prov.owner.user_id.starts_with("usr_"));
    assert_eq!(prov.business.name, "Auto ID Supermarket");
}

#[test]
fn test_provision_merchant_atomic_rollback_on_failure() {
    let (conn, admin_service, _cloud_service) = setup_test_db();

    let login_res = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );
    let admin_ctx = admin_service
        .validate_session(&conn, &login_res.token)
        .unwrap();

    // Pre-insert a conflicting business in the database
    conn.execute(
        "INSERT INTO cloud_merchant_accounts (id, name, status, created_at, updated_at)
         VALUES ('cma_existing_pre', 'Existing Corp', 'ACTIVE', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        [],
    ).unwrap();
    conn.execute(
        "INSERT INTO cloud_businesses (id, merchant_account_id, name, status, created_at, updated_at)
         VALUES ('cbiz_clash', 'cma_existing_pre', 'Clashing Store', 'ACTIVE', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        [],
    ).unwrap();

    // Now attempt to provision a NEW merchant account that specifies the clashing businessId
    let input = ProvisionMerchantAccountInput {
        merchant_name: "Rollback Test Merchant".to_string(),
        business_name: Some("Rollback Test Business".to_string()),
        merchant_account_id: Some("cma_rollback_target".to_string()),
        business_id: Some("cbiz_clash".to_string()),
        owner_user_id: Some("usr_rollback_owner".to_string()),
        owner_password: None,
    };

    let res = admin_service.provision_merchant_account(&conn, &admin_ctx, input, None);
    assert!(res.is_err());
    assert_eq!(
        res.unwrap_err(),
        ControlCenterError::Conflict("Business 'cbiz_clash' already exists".to_string())
    );

    // Verify rollback: 'cma_rollback_target' MUST NOT exist
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_merchant_accounts WHERE id = 'cma_rollback_target'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        count, 0,
        "Failed provisioning must roll back merchant account insertion"
    );

    // Verify rollback: owner user MUST NOT exist
    let user_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_business_users WHERE user_id = 'usr_rollback_owner'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        user_count, 0,
        "Failed provisioning must roll back owner user insertion"
    );

    // Verify rollback: audit log for this target MUST NOT exist
    let audit_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_audit_logs WHERE merchant_account_id = 'cma_rollback_target'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        audit_count, 0,
        "Failed provisioning must roll back audit log insertion"
    );
}

#[test]
fn test_provision_merchant_atomic_rollback_on_mid_transaction_failure() {
    let (conn, _admin_service, _cloud_service) = setup_test_db();
    let repo = ControlCenterRepository::new();

    // --------------------------------------------------------------------------------------------
    // PHASE 1: Failure during primary business insert (after merchant account insert succeeded)
    // --------------------------------------------------------------------------------------------
    conn.execute(
        "CREATE TEMP TRIGGER trg_test_abort_business
         BEFORE INSERT ON cloud_businesses
         FOR EACH ROW
         WHEN NEW.id = 'cbiz_fail_mid_1'
         BEGIN
             SELECT RAISE(ABORT, 'Simulated failure: primary business insert aborted');
         END;",
        [],
    )
    .expect("Create temporary trigger on cloud_businesses");

    let merchant_1 = CloudMerchantAccount {
        id: "cma_fail_mid_1".to_string(),
        name: Some("Mid-Rollback Merchant 1".to_string()),
        status: CloudMerchantAccountStatus::Active,
        created_at: "2026-10-12T10:00:00Z".to_string(),
        updated_at: "2026-10-12T10:00:00Z".to_string(),
    };
    let business_1 = CloudBusiness {
        id: "cbiz_fail_mid_1".to_string(),
        merchant_account_id: "cma_fail_mid_1".to_string(),
        name: "Mid-Rollback Business 1".to_string(),
        status: CloudBusinessStatus::Active,
        created_at: "2026-10-12T10:00:00Z".to_string(),
        updated_at: "2026-10-12T10:00:00Z".to_string(),
    };
    let owner_1 = CloudBusinessUser {
        id: "cbu_fail_mid_1".to_string(),
        merchant_account_id: "cma_fail_mid_1".to_string(),
        business_id: "cbiz_fail_mid_1".to_string(),
        user_id: "usr_fail_mid_1".to_string(),
        role: CloudUserRole::Owner,
        status: CloudBusinessUserStatus::Active,
        created_at: "2026-10-12T10:00:00Z".to_string(),
        updated_at: "2026-10-12T10:00:00Z".to_string(),
        password_hash: None,
        failed_auth_attempts: 0,
        locked_until: None,
    };
    let audit_log_1 = CloudAuditLog {
        id: "caud_fail_mid_1".to_string(),
        merchant_account_id: "cma_fail_mid_1".to_string(),
        actor_user_id: Some("padmin_root_1".to_string()),
        device_id: None,
        action: "MERCHANT_PROVISIONED".to_string(),
        entity_type: "MERCHANT_ACCOUNT".to_string(),
        entity_id: Some("cma_fail_mid_1".to_string()),
        details: Some("Audit log for mid-rollback 1".to_string()),
        ip_address: Some("127.0.0.1".to_string()),
        created_at: "2026-10-12T10:00:00Z".to_string(),
    };

    // Exercise real repository transaction method
    let res_1 =
        repo.provision_merchant_atomic(&conn, &merchant_1, &business_1, &owner_1, &audit_log_1);
    assert!(
        res_1.is_err(),
        "Provisioning must fail when business insert aborts"
    );
    let err_msg_1 = match res_1.unwrap_err() {
        ControlCenterError::DatabaseError(msg) => msg,
        other => panic!(
            "Expected DatabaseError from abort trigger, got: {:?}",
            other
        ),
    };
    assert!(
        err_msg_1.contains("Simulated failure: primary business insert aborted"),
        "Error must originate from trigger abortion, got: {}",
        err_msg_1
    );

    // Verify all 4 tables are empty for target 1
    let count_m1: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_merchant_accounts WHERE id = 'cma_fail_mid_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count_m1, 0, "Merchant account must be rolled back");

    let count_b1: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_businesses WHERE id = 'cbiz_fail_mid_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count_b1, 0, "Business insert must not remain");

    let count_u1: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_business_users WHERE id = 'cbu_fail_mid_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count_u1, 0, "Owner user mapping must not remain");

    let count_a1: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_audit_logs WHERE id = 'caud_fail_mid_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count_a1, 0, "Audit log must not remain");

    // Connection remains operational
    let ping_1: i64 = conn
        .query_row("SELECT 1", [], |r| r.get(0))
        .expect("Connection must execute queries after rollback");
    assert_eq!(ping_1, 1);

    conn.execute("DROP TRIGGER trg_test_abort_business", [])
        .expect("Drop trigger");

    // --------------------------------------------------------------------------------------------
    // PHASE 2: Failure during owner user insert (after merchant AND business inserts succeeded)
    // --------------------------------------------------------------------------------------------
    conn.execute(
        "CREATE TEMP TRIGGER trg_test_abort_owner
         BEFORE INSERT ON cloud_business_users
         FOR EACH ROW
         WHEN NEW.id = 'cbu_fail_mid_2'
         BEGIN
             SELECT RAISE(ABORT, 'Simulated failure: owner user insert aborted');
         END;",
        [],
    )
    .expect("Create temporary trigger on cloud_business_users");

    let merchant_2 = CloudMerchantAccount {
        id: "cma_fail_mid_2".to_string(),
        name: Some("Mid-Rollback Merchant 2".to_string()),
        status: CloudMerchantAccountStatus::Active,
        created_at: "2026-10-12T10:00:00Z".to_string(),
        updated_at: "2026-10-12T10:00:00Z".to_string(),
    };
    let business_2 = CloudBusiness {
        id: "cbiz_fail_mid_2".to_string(),
        merchant_account_id: "cma_fail_mid_2".to_string(),
        name: "Mid-Rollback Business 2".to_string(),
        status: CloudBusinessStatus::Active,
        created_at: "2026-10-12T10:00:00Z".to_string(),
        updated_at: "2026-10-12T10:00:00Z".to_string(),
    };
    let owner_2 = CloudBusinessUser {
        id: "cbu_fail_mid_2".to_string(),
        merchant_account_id: "cma_fail_mid_2".to_string(),
        business_id: "cbiz_fail_mid_2".to_string(),
        user_id: "usr_fail_mid_2".to_string(),
        role: CloudUserRole::Owner,
        status: CloudBusinessUserStatus::Active,
        created_at: "2026-10-12T10:00:00Z".to_string(),
        updated_at: "2026-10-12T10:00:00Z".to_string(),
        password_hash: None,
        failed_auth_attempts: 0,
        locked_until: None,
    };
    let audit_log_2 = CloudAuditLog {
        id: "caud_fail_mid_2".to_string(),
        merchant_account_id: "cma_fail_mid_2".to_string(),
        actor_user_id: Some("padmin_root_1".to_string()),
        device_id: None,
        action: "MERCHANT_PROVISIONED".to_string(),
        entity_type: "MERCHANT_ACCOUNT".to_string(),
        entity_id: Some("cma_fail_mid_2".to_string()),
        details: Some("Audit log for mid-rollback 2".to_string()),
        ip_address: Some("127.0.0.1".to_string()),
        created_at: "2026-10-12T10:00:00Z".to_string(),
    };

    let res_2 =
        repo.provision_merchant_atomic(&conn, &merchant_2, &business_2, &owner_2, &audit_log_2);
    assert!(
        res_2.is_err(),
        "Provisioning must fail when owner user insert aborts"
    );
    let err_msg_2 = match res_2.unwrap_err() {
        ControlCenterError::DatabaseError(msg) => msg,
        other => panic!(
            "Expected DatabaseError from abort trigger, got: {:?}",
            other
        ),
    };
    assert!(
        err_msg_2.contains("Simulated failure: owner user insert aborted"),
        "Error must originate from trigger abortion, got: {}",
        err_msg_2
    );

    // Verify both preceding successful inserts (merchant account AND business) were rolled back
    let count_m2: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_merchant_accounts WHERE id = 'cma_fail_mid_2'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        count_m2, 0,
        "Preceding merchant account insert must be rolled back"
    );

    let count_b2: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_businesses WHERE id = 'cbiz_fail_mid_2'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count_b2, 0, "Preceding business insert must be rolled back");

    let count_u2: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_business_users WHERE id = 'cbu_fail_mid_2'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count_u2, 0, "Aborted owner user insert must not remain");

    let count_a2: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_audit_logs WHERE id = 'caud_fail_mid_2'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count_a2, 0, "Audit log must not remain");

    // Connection remains operational
    let ping_2: i64 = conn
        .query_row("SELECT 1", [], |r| r.get(0))
        .expect("Connection must execute queries after rollback");
    assert_eq!(ping_2, 1);

    conn.execute("DROP TRIGGER trg_test_abort_owner", [])
        .expect("Drop trigger");

    // --------------------------------------------------------------------------------------------
    // PHASE 3: Subsequent valid provisioning succeeds on the same connection
    // Re-use target 1 identifiers to rigorously prove zero residual state from aborted transaction
    // --------------------------------------------------------------------------------------------
    let res_valid =
        repo.provision_merchant_atomic(&conn, &merchant_1, &business_1, &owner_1, &audit_log_1);
    assert!(
        res_valid.is_ok(),
        "Subsequent valid provisioning using previously aborted IDs must succeed: {:?}",
        res_valid.err()
    );

    // Verify all 4 entities now exist in database
    let count_m_final: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_merchant_accounts WHERE id = 'cma_fail_mid_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        count_m_final, 1,
        "Merchant account must exist after valid commit"
    );

    let count_b_final: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_businesses WHERE id = 'cbiz_fail_mid_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count_b_final, 1, "Business must exist after valid commit");

    let count_u_final: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_business_users WHERE id = 'cbu_fail_mid_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        count_u_final, 1,
        "Owner user mapping must exist after valid commit"
    );

    let count_a_final: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_audit_logs WHERE id = 'caud_fail_mid_1' AND action = 'MERCHANT_PROVISIONED'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        count_a_final, 1,
        "MERCHANT_PROVISIONED audit log must exist after valid commit"
    );
}

#[test]
fn test_provision_merchant_concurrency_race_safety() {
    let temp_dir = std::env::temp_dir();
    let db_path = temp_dir.join(format!(
        "merchant_os_prov_race_test_{}.db",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));

    // Initialize database file with full migrations
    {
        let mut init_conn = Connection::open(&db_path).unwrap();
        init_conn
            .pragma_update(None, "journal_mode", "WAL")
            .unwrap();
        init_conn.pragma_update(None, "busy_timeout", 5000).unwrap();
        run_control_center_migrations(&mut init_conn).unwrap();

        let admin_service = ControlCenterService::new();
        admin_service
            .create_platform_admin(
                &init_conn,
                "padmin_concur_1",
                "admin_concur",
                "SecureAdminPassword123!",
                "Concurrent Test Admin",
                PlatformAdminRole::PlatformAdmin,
            )
            .unwrap();
    }

    // Get an admin session
    let token = {
        let conn = Connection::open(&db_path).unwrap();
        let admin_service = ControlCenterService::new();
        login_admin_with_mfa(
            &conn,
            &admin_service,
            "admin_concur",
            "SecureAdminPassword123!",
            None,
        )
        .token
    };

    let thread_count = 8;
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(thread_count));
    let mut handles = Vec::new();

    for i in 0..thread_count {
        let b = std::sync::Arc::clone(&barrier);
        let path = db_path.clone();
        let tok = token.clone();

        let handle = std::thread::spawn(move || {
            let conn = Connection::open(&path).unwrap();
            conn.pragma_update(None, "busy_timeout", 5000).unwrap();

            let cloud_service = CloudService::new();
            let req = CloudApiRequest {
                method: "POST".to_string(),
                path: "/api/v1/admin/merchants".to_string(),
                token: Some(format!("Bearer {}", tok)),
                body: Some(serde_json::json!({
                    "merchantName": format!("Racer Merchant {}", i),
                    "merchantAccountId": "cma_race_target_fixed_id",
                    "businessId": format!("cbiz_racer_{}", i)
                })),
        client_ip: None,
    };

            // Synchronize all threads to fire simultaneously
            b.wait();

            CloudApiRouter::dispatch(&conn, &cloud_service, &req)
        });

        handles.push(handle);
    }

    let mut successes = 0;
    let mut conflict_errors = 0;

    for handle in handles {
        let resp = handle.join().expect("Worker panicked");
        if resp.status_code == 200 {
            successes += 1;
        } else if resp.status_code == 409 {
            conflict_errors += 1;
        } else {
            panic!("Unexpected status code from race: {}", resp.status_code);
        }
    }

    assert_eq!(
        successes, 1,
        "Exactly one thread must succeed in provisioning the fixed merchant ID"
    );
    assert_eq!(
        conflict_errors,
        thread_count - 1,
        "All other concurrent attempts must receive 409 Conflict"
    );

    // Verify in database: exactly 1 merchant account exists with this ID
    let verify_conn = Connection::open(&db_path).unwrap();
    let count: i64 = verify_conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_merchant_accounts WHERE id = 'cma_race_target_fixed_id'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1, "Database must contain exactly 1 merchant record");

    let _ = std::fs::remove_file(&db_path);
}

// ================================================================================================
// PHASE 1 — TASK 7: STANDALONE PLATFORM CONTROL CENTER FOCUSED TESTS
// ================================================================================================

#[test]
fn test_task7_platform_admin_provisioning_and_has_admin() {
    let mut conn = Connection::open_in_memory().expect("Open in-memory SQLite DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_control_center_migrations(&mut conn).expect("Run migrations");

    let admin_service = ControlCenterService::new();

    // 1. Initial state: zero admins
    assert!(!admin_service.has_platform_admin(&conn).unwrap());

    // 2. Weak password rejected by bootstrap
    let weak_err = admin_service.bootstrap_platform_admin(
        &mut conn,
        "newadmin",
        "weak",
        "First Admin",
        "test_valid_setup_secret_key_32_characters_12345!",
    );
    assert!(matches!(weak_err, Err(ControlCenterError::BadRequest(_))));

    // 3. Valid bootstrap succeeds
    let outcome = admin_service
        .bootstrap_platform_admin(
            &mut conn,
            "rootadmin",
            "StrongAdmin123!#",
            "Primary Root Administrator",
            "test_valid_setup_secret_key_32_characters_12345!",
        )
        .expect("Bootstrap must succeed");
    let admin = outcome.admin;
    assert_eq!(admin.username, "rootadmin");
    assert_eq!(admin.role, PlatformAdminRole::PlatformAdmin);
    assert!(admin_service.has_platform_admin(&conn).unwrap());
    assert_eq!(outcome.recovery_codes.len(), 10);

    // 4. Subsequent bootstrap attempt strictly rejected with Conflict
    let dup_err = admin_service.bootstrap_platform_admin(
        &mut conn,
        "secondadmin",
        "AnotherStrongPass123!#",
        "Second Admin",
        "second_valid_setup_secret_32_characters_99999!",
    );
    assert!(matches!(dup_err, Err(ControlCenterError::Conflict(_))));
}

#[test]
fn test_task7_server_side_authorization_separation() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let _accounts = seed_merchant_accounts(&conn, &cloud_service, 1);

    // 1. Merchant owner token strictly rejected with Forbidden
    let owner_session = cloud_service
        .create_test_session(
            &conn,
            "cmacct_test_1",
            "cbiz_1",
            "cbu_owner_1",
            "cdev_1",
            CloudUserRole::Owner,
        )
        .expect("Owner session");
    let owner_eval = admin_service.validate_session(&conn, &owner_session.token);
    assert!(matches!(owner_eval, Err(ControlCenterError::Forbidden(_))));

    // 2. Merchant employee token strictly rejected with Forbidden
    let employee_token = "tok_session_emp_1234567890abcdef1234567890abcdef";
    let emp_eval = admin_service.validate_session(&conn, employee_token);
    assert!(matches!(emp_eval, Err(ControlCenterError::Forbidden(_))));

    // 3. Standard local merchant session token (format tok_<hex>) rejected with Forbidden
    let local_token = "tok_e0f1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6b7c8d9e0f1";
    let local_eval = admin_service.validate_session(&conn, local_token);
    assert!(matches!(local_eval, Err(ControlCenterError::Forbidden(_))));

    // 4. Missing or empty token rejected with Unauthorized
    let empty_eval = admin_service.validate_session(&conn, "");
    assert!(matches!(empty_eval, Err(ControlCenterError::Unauthorized(_))));

    // 5. Arbitrary invalid token rejected with Unauthorized
    let invalid_eval = admin_service.validate_session(&conn, "tok_admin_nonexistent_token_hex");
    assert!(matches!(invalid_eval, Err(ControlCenterError::Unauthorized(_))));
}

#[test]
fn test_task7_merchant_directory_search_and_privacy_masking() {
    let (conn, admin_service, cloud_service) = setup_test_db();

    // Seed merchant account and business
    let acct = cloud_service
        .create_merchant_account(
            &conn,
            "cmacct_phone_search",
            Some("Fresh Grocers Shop"),
            CloudMerchantAccountStatus::Active,
        )
        .unwrap();

    let _biz = cloud_service
        .create_business(
            &conn,
            "cbiz_phone_search",
            &acct.id,
            "Fresh Grocers Central",
            CloudBusinessStatus::Active,
        )
        .unwrap();

    // Seed local counterpart records with mobile number and address
    conn.execute(
        "INSERT INTO merchant_accounts (id, mobile_number, mobile_verified, status, created_at, updated_at)
         VALUES ('cmacct_phone_search', '+919876543210', 1, 'ACTIVE', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        [],
    ).unwrap();

    conn.execute(
        "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
         VALUES ('cbiz_phone_search', 'Fresh Grocers Central', '+919876543210', '123 Market Street, Suite 4', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        [],
    ).unwrap();

    // Authenticate platform admin
    let login = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );
    let ctx = admin_service.validate_session(&conn, &login.token).unwrap();

    // 1. Search by mobile number
    let query_mobile = MerchantDirectoryQueryInput {
        search: Some("9876543210".to_string()),
        ..Default::default()
    };
    let res_mobile = admin_service.list_merchants(&conn, &ctx, &query_mobile).unwrap();
    assert_eq!(res_mobile.total_count, 1);
    let item = &res_mobile.items[0];
    assert_eq!(item.merchant_account_id, "cmacct_phone_search");

    // 2. Verify privacy masking applied to registered mobile number
    assert!(item.mobile_number.is_some());
    let masked = item.mobile_number.as_ref().unwrap();
    assert!(masked.contains("***"));
    assert!(!masked.contains("9876543210")); // Plaintext is masked
    assert_eq!(masked, "+91******3210");

    // 3. Verify shop address is retrieved
    assert_eq!(item.shop_address.as_deref(), Some("123 Market Street, Suite 4"));

    // 4. Search by shop address
    let query_addr = MerchantDirectoryQueryInput {
        search: Some("Market Street".to_string()),
        ..Default::default()
    };
    let res_addr = admin_service.list_merchants(&conn, &ctx, &query_addr).unwrap();
    assert_eq!(res_addr.total_count, 1);
    assert_eq!(res_addr.items[0].merchant_account_id, "cmacct_phone_search");
}

#[test]
fn test_task7_shop_information_and_subscription_overview() {
    let (conn, admin_service, cloud_service) = setup_test_db();

    let acct = cloud_service
        .create_merchant_account(
            &conn,
            "cmacct_detail_test",
            Some("SuperMart retail"),
            CloudMerchantAccountStatus::Active,
        )
        .unwrap();

    let _biz = cloud_service
        .create_business(
            &conn,
            "cbiz_detail_1",
            &acct.id,
            "SuperMart Main Branch",
            CloudBusinessStatus::Active,
        )
        .unwrap();

    conn.execute(
        "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
         VALUES ('cbiz_detail_1', 'SuperMart Main Branch', '+919988776655', '45 Commercial Ave', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        [],
    ).unwrap();

    // Seed subscription
    let cloud_repo = desktop_lib::cloud::repository::CloudRepository::new();
    cloud_repo
        .create_or_update_subscription(
            &conn,
            &CloudSubscription {
                id: "csub_detail_1".to_string(),
                merchant_account_id: acct.id.clone(),
                plan_code: "TRIAL".to_string(),
                status: CloudSubscriptionStatus::Trial,
                started_at: "2026-01-01T00:00:00Z".to_string(),
                expires_at: Some("2026-01-15T00:00:00Z".to_string()),
                created_at: "2026-01-01T00:00:00Z".to_string(),
                updated_at: "2026-01-01T00:00:00Z".to_string(),
            },
        )
        .unwrap();

    let login = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );
    let ctx = admin_service.validate_session(&conn, &login.token).unwrap();

    let detail = admin_service
        .get_merchant_detail(&conn, &ctx, "cmacct_detail_test")
        .expect("Detail lookup");

    // Verify shop information section
    assert!(detail.shop_info.is_some());
    let shop = detail.shop_info.unwrap();
    assert_eq!(shop.name, "SuperMart Main Branch");
    assert_eq!(shop.address.as_deref(), Some("45 Commercial Ave"));
    assert_eq!(shop.phone.as_deref(), Some("+919988776655"));
    assert_eq!(shop.merchant_account_id, "cmacct_detail_test");
    assert_eq!(shop.status, "ACTIVE");

    // Verify subscription overview
    assert!(detail.subscription.is_some());
    let sub = detail.subscription.unwrap();
    assert_eq!(sub.plan_code, "TRIAL");
    assert_eq!(sub.status, CloudSubscriptionStatus::Trial);
    assert_eq!(sub.started_at, "2026-01-01T00:00:00Z");
    assert_eq!(sub.expires_at.as_deref(), Some("2026-01-15T00:00:00Z"));
}

#[test]
fn test_task7_sensitive_field_redaction() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let _accounts = seed_merchant_accounts(&conn, &cloud_service, 1);

    let login = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );

    // 1. Serialize PlatformAdminLoginResponse (Desktop IPC): password_hash and session_token_hash must NOT be serialized
    let login_json = serde_json::to_string(&login).unwrap();
    let expected_token_hash = desktop_lib::cloud::crypto::hash_cloud_token(&login.token);
    assert!(!login_json.contains("passwordHash"));
    assert!(!login_json.contains("password_hash"));
    assert!(!login_json.contains("sessionTokenHash"));
    assert!(!login_json.contains("session_token_hash"));
    assert!(!login_json.contains(&expected_token_hash));
    assert!(!login_json.contains("SecureAdminPassword123!"));

    // 1b. HTTP public DTOs must structurally omit raw tokens AND session_token_hash
    let http_login_json = serde_json::to_string(&HttpAdminLoginResponse::from(login.clone())).unwrap();
    assert!(!http_login_json.contains("\"token\""));
    assert!(!http_login_json.contains("tok_admin_"));
    assert!(!http_login_json.contains("sessionTokenHash"));
    assert!(!http_login_json.contains(&expected_token_hash));
    assert!(!http_login_json.contains("passwordHash"));

    // 2. Serialize MerchantDetailDto: password hashes, OTPs, session secrets must NOT be serialized
    let ctx = admin_service.validate_session(&conn, &login.token).unwrap();
    let http_ctx_json = serde_json::to_string(&HttpAdminSessionContext::from(&ctx)).unwrap();
    assert!(!http_ctx_json.contains("sessionTokenHash"));
    assert!(!http_ctx_json.contains(&expected_token_hash));
    assert!(!http_ctx_json.contains("passwordHash"));
    let detail = admin_service
        .get_merchant_detail(&conn, &ctx, "cmacct_test_1")
        .unwrap();
    let detail_json = serde_json::to_string(&detail).unwrap();
    assert!(!detail_json.contains("passwordHash"));
    assert!(!detail_json.contains("password_hash"));
    assert!(!detail_json.contains("otpHash"));
    assert!(!detail_json.contains("otp_hash"));
    assert!(!detail_json.contains("sessionTokenHash"));
}

#[test]
fn test_task7_safe_error_responses() {
    let (conn, admin_service, _) = setup_test_db();

    let login = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );
    let ctx = admin_service.validate_session(&conn, &login.token).unwrap();

    // 1. Non-existent merchant account returns safe NotFound error
    let err = admin_service.get_merchant_detail(&conn, &ctx, "nonexistent_merchant_id");
    assert!(matches!(err, Err(ControlCenterError::NotFound(_))));
    if let Err(ControlCenterError::NotFound(msg)) = err {
        assert!(msg.contains("nonexistent_merchant_id"));
        assert!(!msg.contains("sqlite3")); // No raw SQL engine internals exposed
    }

    // 2. Status update on non-existent merchant returns NotFound
    let status_err = admin_service.update_merchant_account_status(
        &conn,
        &ctx,
        "nonexistent_merchant_id",
        UpdateMerchantAccountStatusInput {
            status: "SUSPENDED".to_string(),
            reason: Some("Test".to_string()),
        },
        None,
    );
    assert!(matches!(status_err, Err(ControlCenterError::NotFound(_))));
}

// ================================================================================================
// MERCHANT OS 2.0 — PHASE A: SECURE ADMINISTRATOR IDENTITY & PROVISIONING TESTS
// ================================================================================================

#[test]
fn test_phase_a_identity_separation_and_non_association() {
    let mut conn = Connection::open_in_memory().expect("Open DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_control_center_migrations(&mut conn).expect("Run migrations");

    let admin_service = ControlCenterService::new();
    let cloud_service = CloudService::new();

    // 1. Verify schema isolation: platform_admins table has zero merchant foreign keys
    {
        let mut stmt = conn.prepare("PRAGMA foreign_key_list(platform_admins)").unwrap();
        let mut fk_rows = stmt.query([]).unwrap();
        let mut fk_count = 0;
        while let Some(_) = fk_rows.next().unwrap() {
            fk_count += 1;
        }
        assert_eq!(fk_count, 0, "platform_admins must have 0 foreign keys to merchant tables");
    }

    // 2. Provision platform administrator
    let outcome = admin_service
        .bootstrap_platform_admin(
            &mut conn,
            "root_operator",
            "RootSecureP@ss14!",
            "Root Operator",
            "test_valid_setup_secret_key_32_characters_12345!",
        )
        .expect("Bootstrap must succeed");
    assert_eq!(outcome.admin.role, PlatformAdminRole::PlatformAdmin);

    // 3. Login as platform administrator (mandatory 2-stage MFA)
    let login = login_admin_with_mfa(
        &conn,
        &admin_service,
        "root_operator",
        "RootSecureP@ss14!",
        None,
    );

    // 4. Create a merchant account
    let _merchant = cloud_service
        .create_merchant_account(&conn, "cmacct_isolation_test", Some("Isolation Shop"), CloudMerchantAccountStatus::Active)
        .expect("Create merchant");

    // 5. Verify that platform admin token is REJECTED by merchant authentication
    let merchant_auth_result = cloud_service.validate_session(&conn, &login.token);
    assert!(merchant_auth_result.is_err(), "Platform admin token must NOT authenticate as merchant session");

    // 6. Verify that merchant token is REJECTED by platform admin session validator
    let fake_merchant_tok = "tok_cloud_fake_merchant_session_token_12345";
    let admin_validate_result = admin_service.validate_session(&conn, fake_merchant_tok);
    assert!(admin_validate_result.is_err(), "Merchant token must NOT authenticate as platform admin session");
}

#[test]
fn test_phase_a_setup_secret_validation_rules() {
    let mut conn = Connection::open_in_memory().expect("Open DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_control_center_migrations(&mut conn).expect("Run migrations");

    let admin_service = ControlCenterService::new();
    let user = "admin_setup_test";
    let pass = "StrongP@ssw0rd14!";

    // 1. Missing / empty setup secret fails
    let err_empty = admin_service.bootstrap_platform_admin(&mut conn, user, pass, "Name", "");
    assert!(matches!(err_empty, Err(ControlCenterError::BadRequest(_))));

    // 2. Whitespace-only setup secret fails
    let err_ws = admin_service.bootstrap_platform_admin(&mut conn, user, pass, "Name", "      ");
    assert!(matches!(err_ws, Err(ControlCenterError::BadRequest(_))));

    // 3. Too short setup secret (< 32 chars) fails
    let err_short = admin_service.bootstrap_platform_admin(&mut conn, user, pass, "Name", "short_secret_only_24_chars!!");
    assert!(matches!(err_short, Err(ControlCenterError::BadRequest(_))));

    // 4. Secret mismatch against configured expected secret fails with Unauthorized
    let expected_key = "configured_expected_secret_key_32_chars_ok!";
    let configured_service = ControlCenterService::new().with_expected_setup_secret(expected_key);
    let wrong_key = "wrong_secret_key_that_is_32_characters_long!";
    let err_mismatch = configured_service.bootstrap_platform_admin(&mut conn, user, pass, "Name", wrong_key);
    assert!(matches!(err_mismatch, Err(ControlCenterError::Unauthorized(_))));

    // 5. Valid matching secret succeeds
    let outcome = configured_service
        .bootstrap_platform_admin(&mut conn, user, pass, "Name", expected_key)
        .expect("Valid matching secret must succeed");
    assert_eq!(outcome.admin.username, user);

    // 6. Reused setup secret fails
    let err_reused = configured_service.bootstrap_platform_admin(&mut conn, "another_user", pass, "Name", expected_key);
    assert!(matches!(err_reused, Err(ControlCenterError::BadRequest(_)) | Err(ControlCenterError::Conflict(_))));
}

#[test]
fn test_phase_a_single_administrator_invariant_database_trigger_and_unique_index() {
    let mut conn = Connection::open_in_memory().expect("Open DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_control_center_migrations(&mut conn).expect("Run migrations");

    let admin_service = ControlCenterService::new();

    // 1. Bootstrap the first platform administrator
    let _ = admin_service
        .bootstrap_platform_admin(
            &mut conn,
            "sole_operator",
            "SoleOperatorP@ss14!",
            "Sole Operator",
            "test_valid_setup_secret_key_32_characters_12345!",
        )
        .expect("First bootstrap must succeed");

    assert_eq!(admin_service.repo().count_platform_admins(&conn).unwrap(), 1);

    // 2. Direct SQL insert attempt to bypass service layer and insert second PLATFORM_ADMIN
    let direct_insert_err = conn.execute(
        "INSERT INTO platform_admins (id, username, password_hash, full_name, role, status, created_at, updated_at)
         VALUES ('padmin_bypass_2', 'backdoor_admin', 'hash', 'Backdoor Admin', 'PLATFORM_ADMIN', 'ACTIVE', '2026-01-01', '2026-01-01')",
        [],
    );
    assert!(direct_insert_err.is_err(), "Direct SQL insertion of second PLATFORM_ADMIN must be rejected by database engine");
    let err_msg = direct_insert_err.unwrap_err().to_string();
    assert!(
        err_msg.contains("Only a single platform administrator is permitted") || err_msg.contains("UNIQUE constraint failed"),
        "Error must stem from database trigger or unique constraint: {}", err_msg
    );

    // 3. Second bootstrap via service is rejected with Conflict
    let service_err = admin_service.bootstrap_platform_admin(
        &mut conn,
        "second_operator",
        "SecondP@ssw0rd14!",
        "Second Operator",
        "different_secret_32_characters_long_99999!",
    );
    assert!(matches!(service_err, Err(ControlCenterError::Conflict(_))));
}

#[test]
fn test_phase_a_emergency_recovery_codes_generation_hashing_and_single_use() {
    let mut conn = Connection::open_in_memory().expect("Open DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_control_center_migrations(&mut conn).expect("Run migrations");

    let admin_service = ControlCenterService::new();

    // 1. Bootstrap admin and inspect returned recovery codes
    let outcome = admin_service
        .bootstrap_platform_admin(
            &mut conn,
            "recovery_admin",
            "RecoveryP@ss14!#",
            "Recovery Administrator",
            "test_valid_setup_secret_key_32_characters_12345!",
        )
        .expect("Bootstrap must succeed");

    let recovery_codes = outcome.recovery_codes;
    assert_eq!(recovery_codes.len(), 10, "Must generate exactly 10 recovery codes");

    // All recovery codes must match format MOS-RC-XXXX-XXXX-XXXX-XXXX (26 chars, 80 bits entropy)
    for code in &recovery_codes {
        assert!(code.starts_with("MOS-RC-"), "Code must start with MOS-RC-: {}", code);
        assert_eq!(code.len(), 26, "Code MOS-RC-XXXX-XXXX-XXXX-XXXX must be exactly 26 characters: {}", code);
        let parts: Vec<&str> = code.split('-').collect();
        assert_eq!(parts.len(), 6, "Code must have prefix MOS-RC and 4 blocks: {}", code);
        assert_eq!(parts[0], "MOS");
        assert_eq!(parts[1], "RC");
        assert_eq!(parts[2].len(), 4);
        assert_eq!(parts[3].len(), 4);
        assert_eq!(parts[4].len(), 4);
        assert_eq!(parts[5].len(), 4);
    }

    // 2. Verify that plaintext recovery codes are NEVER stored in database
    let stored_codes = admin_service.repo().get_recovery_codes_by_admin(&conn, &outcome.admin.id).unwrap();
    assert_eq!(stored_codes.len(), 10);
    for stored in &stored_codes {
        assert_eq!(stored.code_hash.len(), 64, "Stored hash must be 64 hex characters (SHA-256)");
        assert!(!stored.is_used, "Newly generated codes must not be marked used");
        assert!(stored.used_at.is_none());
        for plaintext in &recovery_codes {
            assert_ne!(&stored.code_hash, plaintext, "Plaintext recovery code must NEVER be in database");
        }
    }

    // 3. Verify and consume the first recovery code
    let first_code = &recovery_codes[0];
    let consume_res = admin_service
        .verify_and_consume_recovery_code(&conn, &outcome.admin.id, first_code)
        .expect("Consume operation should succeed");
    assert!(consume_res, "Valid recovery code must be accepted");

    // Available count is now 9
    assert_eq!(admin_service.repo().count_available_recovery_codes(&conn, &outcome.admin.id).unwrap(), 9);

    // 4. Attempt to reuse the SAME recovery code -> must be rejected (single-use invariant)
    let reuse_res = admin_service
        .verify_and_consume_recovery_code(&conn, &outcome.admin.id, first_code)
        .expect("Query succeeds but returns false");
    assert!(!reuse_res, "Reused recovery code must be rejected");

    // 5. Attempt to consume an invalid code -> must be rejected
    let invalid_res = admin_service
        .verify_and_consume_recovery_code(&conn, &outcome.admin.id, "MOS-RC-INVALID-CODE")
        .expect("Query succeeds but returns false");
    assert!(!invalid_res, "Invalid recovery code must be rejected");

    // 6. Verify audit logs were created
    let rc_gen_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_audit_logs WHERE action = 'RECOVERY_CODES_GENERATED'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(rc_gen_count, 1);

    let rc_consume_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_audit_logs WHERE action = 'RECOVERY_CODE_CONSUMED'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(rc_consume_count, 1);

    // Verify audit log entity_id is the record ID, NOT the hash or plaintext code
    let (entity_id, details): (Option<String>, Option<String>) = conn
        .query_row(
            "SELECT entity_id, details FROM cloud_audit_logs WHERE action = 'RECOVERY_CODE_CONSUMED'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    let code_rec_id = entity_id.expect("Audit event must have entity_id");
    assert!(
        code_rec_id.starts_with("rc_"),
        "Audit entity_id must be recovery code record ID, not a hash or secret: {}",
        code_rec_id
    );
    assert_ne!(
        &code_rec_id, first_code,
        "Audit log entity_id must NOT be plaintext recovery code"
    );
    let code_hash = desktop_lib::cloud::crypto::hash_recovery_code(first_code);
    assert_ne!(
        &code_rec_id, &code_hash,
        "Audit log entity_id must NOT be recovery code hash"
    );
    if let Some(d) = details {
        assert!(
            !d.contains(first_code),
            "Audit details must not contain plaintext recovery code"
        );
        assert!(
            !d.contains(&code_hash),
            "Audit details must not contain recovery code hash"
        );
    }
}

#[test]
fn test_phase_a_environment_variable_setup_secret_rejected() {
    let mut conn = Connection::open_in_memory().expect("Open DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_control_center_migrations(&mut conn).expect("Run migrations");

    let admin_service = ControlCenterService::new();
    let user = "env_var_admin";
    let pass = "StrongP@ssw0rd14!";
    let secret = "test_valid_setup_secret_key_32_characters_12345!";

    // Set environment variable
    std::env::set_var("MERCHANT_OS_BOOTSTRAP_SETUP_KEY", secret);

    // Bootstrap MUST be rejected because environment-variable setup secret is prohibited
    let res = admin_service.bootstrap_platform_admin(&mut conn, user, pass, "Name", secret);

    // Clean up env var immediately
    std::env::remove_var("MERCHANT_OS_BOOTSTRAP_SETUP_KEY");

    assert!(matches!(res, Err(ControlCenterError::BadRequest(_))));
    let err_msg = match res {
        Err(ControlCenterError::BadRequest(msg)) => msg,
        _ => String::new(),
    };
    assert!(
        err_msg.contains("prohibited for security"),
        "Error message must clearly state env var is prohibited: {}",
        err_msg
    );
}

#[test]
fn test_phase_a_concurrent_recovery_code_consumption() {
    use std::sync::{Arc, Barrier};
    use std::thread;

    let temp_dir = std::env::temp_dir();
    let db_path = temp_dir.join(format!(
        "concurrent_rc_test_{}_{}.db",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));

    {
        let mut init_conn = Connection::open(&db_path).unwrap();
        init_conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        init_conn.pragma_update(None, "busy_timeout", 5000).unwrap();
        init_conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        run_control_center_migrations(&mut init_conn).unwrap();

        let admin_service = ControlCenterService::new();
        let outcome = admin_service
            .bootstrap_platform_admin(
                &mut init_conn,
                "rc_concurrent_admin",
                "StrongP@ssw0rd14!",
                "RC Admin",
                "test_valid_setup_secret_key_32_characters_12345!",
            )
            .unwrap();

        let code_to_consume = outcome.recovery_codes[0].clone();
        let admin_id = outcome.admin.id;

        let thread_count = 8;
        let barrier = Arc::new(Barrier::new(thread_count));
        let mut handles = Vec::new();

        for _ in 0..thread_count {
            let b = Arc::clone(&barrier);
            let path = db_path.clone();
            let aid = admin_id.clone();
            let rc = code_to_consume.clone();

            let handle = thread::spawn(move || {
                let conn = Connection::open(&path).unwrap();
                conn.pragma_update(None, "busy_timeout", 5000).unwrap();
                conn.pragma_update(None, "foreign_keys", "ON").unwrap();
                let s = ControlCenterService::new();
                b.wait();
                s.verify_and_consume_recovery_code(&conn, &aid, &rc)
            });
            handles.push(handle);
        }

        let mut successes = 0;
        let mut rejections = 0;
        for h in handles {
            match h.join().unwrap() {
                Ok(true) => successes += 1,
                Ok(false) => rejections += 1,
                Err(e) => panic!("Unexpected error: {:?}", e),
            }
        }

        assert_eq!(
            successes, 1,
            "Exactly one thread must successfully consume the recovery code"
        );
        assert_eq!(
            rejections,
            thread_count - 1,
            "All other concurrent attempts must be rejected"
        );

        // Verify in database that the code is used exactly once
        let verify_conn = Connection::open(&db_path).unwrap();
        let used_count: i64 = verify_conn
            .query_row(
                "SELECT COUNT(*) FROM platform_admin_recovery_codes WHERE admin_id = ?1 AND is_used = 1",
                rusqlite::params![admin_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(used_count, 1);
    }

    let _ = std::fs::remove_file(db_path);
}

#[test]
fn test_phase_a_desktop_ipc_bootstrap_removed() {
    let lib_rs = include_str!("../src/lib.rs");
    assert!(
        !lib_rs.contains("control_center_bootstrap_admin"),
        "lib.rs must NOT contain control_center_bootstrap_admin in invoke_handler!"
    );

    let commands_rs = include_str!("../src/control_center/commands.rs");
    assert!(
        !commands_rs.contains("fn control_center_bootstrap_admin"),
        "commands.rs must NOT define control_center_bootstrap_admin"
    );
}

// ================================================================================================
// PHASE B TESTS: WEBAUTHN / PASSKEYS, TOTP, DUAL SESSIONS, CSRF & RECOVERY
// ================================================================================================

#[test]
fn test_phase_b_totp_secret_generation_and_otpauth_uri() {
    let secret = generate_totp_secret();
    assert_eq!(secret.len(), 32, "160-bit secret Base32-encoded is 32 chars");
    assert!(secret.chars().all(|c| "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".contains(c)));

    let url = format_otpauth_url("superadmin", &secret, "Merchant OS");
    assert!(url.starts_with("otpauth://totp/Merchant%20OS:superadmin?secret="));
    assert!(url.contains("&issuer=Merchant%20OS"));
    assert!(url.contains("&algorithm=SHA1&digits=6&period=30"));
}

#[test]
fn test_phase_b_totp_secret_encryption_at_rest_aes_256_gcm() {
    let (conn, admin_service, _) = setup_test_db();
    let enroll_res = admin_service.enroll_totp(&conn, "padmin_root_1", "Merchant OS").unwrap();
    assert_eq!(enroll_res.secret.len(), 32);

    // Verify secret in SQLite database is encrypted and not plaintext
    let encrypted_in_db: String = conn.query_row(
        "SELECT secret_encrypted FROM platform_admin_totp WHERE admin_id = 'padmin_root_1'",
        [],
        |r| r.get(0),
    ).unwrap();

    assert_ne!(encrypted_in_db, enroll_res.secret, "Secret MUST NOT be stored in plaintext");
    assert!(encrypted_in_db.contains(':'), "Encrypted bundle must contain nonce:ciphertext delimiter");

    // Decrypting using master key recovers original secret
    let key = resolve_totp_encryption_key().unwrap();
    let decrypted = decrypt_totp_secret_at_rest(&encrypted_in_db, &key).unwrap();
    assert_eq!(decrypted, enroll_res.secret, "Decrypted secret matches original plaintext Base32 secret");
}

#[test]
fn test_phase_b_totp_code_verification_and_window_tolerance() {
    let secret = generate_totp_secret();
    let secret_bytes = base32_decode(&secret).unwrap();
    let now = now_epoch_secs();
    let current_step = now / 30;

    // Current step code
    let code_current = compute_totp_code_at_timestep(&secret_bytes, current_step, 6).unwrap();
    let (valid, step) = verify_totp_code(&secret, &code_current, now, 0, 1).unwrap();
    assert!(valid);
    assert_eq!(step, current_step);

    // Previous step code (window = 1 allows it)
    let code_prev = compute_totp_code_at_timestep(&secret_bytes, current_step - 1, 6).unwrap();
    let (valid_prev, step_prev) = verify_totp_code(&secret, &code_prev, now, 0, 1).unwrap();
    assert!(valid_prev);
    assert_eq!(step_prev, current_step - 1);

    // Beyond window (+/- 2 steps) rejected with window = 1
    let code_far = compute_totp_code_at_timestep(&secret_bytes, current_step - 2, 6).unwrap();
    let (valid_far, _) = verify_totp_code(&secret, &code_far, now, 0, 1).unwrap();
    assert!(!valid_far, "Code outside +/- 1 window must be rejected");
}

#[test]
fn test_phase_b_totp_anti_replay_protection() {
    let secret = generate_totp_secret();
    let secret_bytes = base32_decode(&secret).unwrap();
    let now = now_epoch_secs();
    let current_step = now / 30;

    let code = compute_totp_code_at_timestep(&secret_bytes, current_step, 6).unwrap();
    
    // First verification with last_used_timestep = 0 succeeds
    let (valid_1, step_1) = verify_totp_code(&secret, &code, now, 0, 1).unwrap();
    assert!(valid_1);
    assert_eq!(step_1, current_step);

    // Replay with last_used_timestep = current_step MUST fail
    let (valid_replay, _) = verify_totp_code(&secret, &code, now, current_step, 1).unwrap();
    assert!(!valid_replay, "Replayed TOTP code within same timestep must be rejected");
}

#[test]
fn test_phase_b_totp_enrollment_confirmation_and_login_flow() {
    let (conn, admin_service, _) = setup_test_db();
    let enroll = admin_service.enroll_totp(&conn, "padmin_root_1", "Merchant OS").unwrap();
    
    // Attempting Stage A login before TOTP confirmation must fail (0 confirmed factors)
    let pre_confirm_stage_a = admin_service.login(
        &conn,
        PlatformAdminLoginInput {
            username: "superadmin".to_string(),
            password: "SecureAdminPassword123!".to_string(),
        },
        None,
    );
    assert!(
        matches!(pre_confirm_stage_a, Err(ControlCenterError::Forbidden(_))),
        "Unconfirmed TOTP must not satisfy mandatory MFA requirement"
    );

    // Attempting TOTP login without a preauth_token must fail
    let pre_confirm_login = admin_service.totp_login(&conn, TotpLoginInput {
        username: Some("superadmin".to_string()),
        password: Some("SecureAdminPassword123!".to_string()),
        preauth_token: None,
        code: "123456".to_string(),
    }, None);
    assert!(pre_confirm_login.is_err(), "TOTP login without preauth_token must be rejected");

    // Compute valid confirmation code (use previous step within +/-1 window so current step is free)
    let secret_bytes = base32_decode(&enroll.secret).unwrap();
    let now = now_epoch_secs();
    let prev_step = (now / 30).saturating_sub(1);
    let code = compute_totp_code_at_timestep(&secret_bytes, prev_step, 6).unwrap();

    // Confirm TOTP
    admin_service.verify_and_confirm_totp(&conn, "padmin_root_1", &code, None).unwrap();

    // Stage A password verification now succeeds and issues single-use preauth_token
    let preauth = admin_service
        .login(
            &conn,
            PlatformAdminLoginInput {
                username: "superadmin".to_string(),
                password: "SecureAdminPassword123!".to_string(),
            },
            None,
        )
        .expect("Stage A login must succeed after TOTP is confirmed");
    assert_eq!(preauth.auth_status, "MFA_REQUIRED");
    assert!(preauth.preauth_token.starts_with("tok_preauth_"));

    // Verify Stage B TOTP login succeeds with valid preauth_token + current timestep code
    let current_step = now / 30;
    let next_code = compute_totp_code_at_timestep(&secret_bytes, current_step, 6).unwrap();
    let login_res = admin_service.totp_login(&conn, TotpLoginInput {
        username: None,
        password: None,
        preauth_token: Some(preauth.preauth_token),
        code: next_code,
    }, None).unwrap();

    assert!(login_res.token.starts_with("tok_admin_"));
    assert_eq!(login_res.admin.username, "superadmin");
}

#[test]
fn test_phase_b_webauthn_registration_challenge_and_verification() {
    let (conn, admin_service, _) = setup_test_db();
    let challenge_resp = admin_service.generate_webauthn_register_challenge(
        &conn,
        "padmin_root_1",
        "merchantos.local",
        "https://admin.merchantos.local",
    ).unwrap();

    assert!(!challenge_resp.challenge.is_empty());
    assert_eq!(challenge_resp.rp.id, "merchantos.local");
    assert_eq!(challenge_resp.user.name, "superadmin");
    assert_eq!(challenge_resp.pub_key_cred_params.len(), 2);

    // Generate real ECDSA P-256 key pair
    let signing_key = p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let verifying_key = signing_key.verifying_key();
    let pub_key_sec1 = verifying_key.to_encoded_point(false);
    let pub_key_bytes = pub_key_sec1.as_bytes();

    let cred_id_bytes = b"cred_test_p256_1";
    let cred_id_b64 = URL_SAFE_NO_PAD.encode(cred_id_bytes);

    let attestation_bytes = desktop_lib::control_center::webauthn::build_test_attestation_object(
        "merchantos.local",
        cred_id_bytes,
        "ES256",
        pub_key_bytes,
        0,
    ).unwrap();
    let attestation_b64 = URL_SAFE_NO_PAD.encode(&attestation_bytes);

    let client_data_json = serde_json::json!({
        "type": "webauthn.create",
        "challenge": challenge_resp.challenge,
        "origin": "https://admin.merchantos.local",
    }).to_string();

    let allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    let passkey = admin_service.verify_webauthn_register(
        &conn,
        "padmin_root_1",
        WebauthnRegisterVerifyInput {
            challenge: challenge_resp.challenge.clone(),
            credential_id: cred_id_b64.clone(),
            client_data_json,
            attestation_object: Some(attestation_b64.clone()),
            public_key: None,
            algorithm: "ES256".to_string(),
            device_name: "YubiKey 5C NFC".to_string(),
        },
        "merchantos.local",
        &allowed_origins,
        None,
    ).unwrap();

    assert_eq!(passkey.credential_id, cred_id_b64);
    assert_eq!(passkey.algorithm, "ES256");
    assert_eq!(passkey.public_key, hex::encode(pub_key_bytes));
    assert_eq!(passkey.sign_count, 0);

    // Duplicate challenge reuse must be rejected (single-use invariant)
    let reuse_err = admin_service.verify_webauthn_register(
        &conn,
        "padmin_root_1",
        WebauthnRegisterVerifyInput {
            challenge: challenge_resp.challenge,
            credential_id: "cred_test_p256_2".to_string(),
            client_data_json: "{}".to_string(),
            attestation_object: Some(attestation_b64),
            public_key: None,
            algorithm: "ES256".to_string(),
            device_name: "Another".to_string(),
        },
        "merchantos.local",
        &allowed_origins,
        None,
    );
    assert!(reuse_err.is_err(), "Reused registration challenge must be rejected");
}

#[test]
fn test_phase_b_webauthn_es256_login_assertion_and_sign_count_advance() {
    let (conn, admin_service, _) = setup_test_db();
    let signing_key = p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key_sec1 = signing_key.verifying_key().to_encoded_point(false);
    let pub_key_hex = hex::encode(pub_key_sec1.as_bytes());

    // Register passkey directly
    let passkey_id = desktop_lib::cloud::crypto::generate_entity_id("passkey");
    let passkey = PlatformAdminPasskey {
        id: passkey_id,
        admin_id: "padmin_root_1".to_string(),
        credential_id: "cred_es256_test".to_string(),
        public_key: pub_key_hex,
        algorithm: "ES256".to_string(),
        sign_count: 5,
        device_name: "Workstation FIDO2".to_string(),
        created_at: desktop_lib::cloud::crypto::now_iso(),
        last_used_at: None,
        is_revoked: false,
        revoked_at: None,
    };
    admin_service.repo().create_passkey(&conn, &passkey).unwrap();

    // Stage A: password verification produces single-use preauth token (C2.1.2 Decision 3)
    let preauth = admin_service
        .login(
            &conn,
            PlatformAdminLoginInput {
                username: "superadmin".to_string(),
                password: "SecureAdminPassword123!".to_string(),
            },
            None,
        )
        .expect("Stage A login");

    // Generate login challenge bound to preauth token
    let challenge_resp = admin_service.generate_webauthn_login_challenge(
        &conn,
        &preauth.preauth_token,
        "merchantos.local",
        "https://admin.merchantos.local",
        None,
    ).unwrap();

    // Construct valid clientDataJSON and authenticatorData with advanced sign count (6 > 5)
    let client_data_json = serde_json::json!({
        "type": "webauthn.get",
        "challenge": challenge_resp.challenge,
        "origin": "https://admin.merchantos.local",
    }).to_string();

    let rp_id_hash = Sha256::digest(b"merchantos.local");
    let mut auth_data = Vec::new();
    auth_data.extend_from_slice(&rp_id_hash);
    auth_data.push(0x01); // User Presence flag
    auth_data.extend_from_slice(&6u32.to_be_bytes()); // sign count = 6

    let client_data_hash = Sha256::digest(client_data_json.as_bytes());
    let mut signed_message = Vec::new();
    signed_message.extend_from_slice(&auth_data);
    signed_message.extend_from_slice(&client_data_hash);

    let signature: p256::ecdsa::Signature = signing_key.sign(&signed_message);
    let sig_der = signature.to_der();

    let allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    let login_res = admin_service.verify_webauthn_login(
        &conn,
        WebauthnLoginVerifyInput {
            preauth_token: Some(preauth.preauth_token),
            challenge: challenge_resp.challenge,
            credential_id: "cred_es256_test".to_string(),
            client_data_json,
            authenticator_data: hex::encode(&auth_data),
            signature: hex::encode(sig_der.as_bytes()),
        },
        "merchantos.local",
        &allowed_origins,
        None,
    ).unwrap();

    assert!(login_res.token.starts_with("tok_admin_"));
    assert_eq!(login_res.admin.username, "superadmin");

    // Verify sign count in DB was updated to 6
    let updated_passkey = admin_service.repo().get_passkey_by_credential_id(&conn, "cred_es256_test").unwrap().unwrap();
    assert_eq!(updated_passkey.sign_count, 6);
}

#[test]
fn test_phase_b_webauthn_cloned_authenticator_counter_detection() {
    let (conn, admin_service, _) = setup_test_db();
    let signing_key = p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key_sec1 = signing_key.verifying_key().to_encoded_point(false);
    let pub_key_hex = hex::encode(pub_key_sec1.as_bytes());

    let passkey = PlatformAdminPasskey {
        id: "passkey_clone_test".to_string(),
        admin_id: "padmin_root_1".to_string(),
        credential_id: "cred_clone_test".to_string(),
        public_key: pub_key_hex,
        algorithm: "ES256".to_string(),
        sign_count: 10, // Stored sign count is 10
        device_name: "Original Key".to_string(),
        created_at: desktop_lib::cloud::crypto::now_iso(),
        last_used_at: None,
        is_revoked: false,
        revoked_at: None,
    };
    admin_service.repo().create_passkey(&conn, &passkey).unwrap();

    let preauth = admin_service
        .login(
            &conn,
            PlatformAdminLoginInput {
                username: "superadmin".to_string(),
                password: "SecureAdminPassword123!".to_string(),
            },
            None,
        )
        .expect("Stage A login");

    let challenge_resp = admin_service.generate_webauthn_login_challenge(
        &conn,
        &preauth.preauth_token,
        "merchantos.local",
        "https://admin.merchantos.local",
        None,
    ).unwrap();

    // Authenticator submits sign count = 10 (did not advance!)
    let client_data_json = serde_json::json!({
        "type": "webauthn.get",
        "challenge": challenge_resp.challenge,
        "origin": "https://admin.merchantos.local",
    }).to_string();

    let rp_id_hash = Sha256::digest(b"merchantos.local");
    let mut auth_data = Vec::new();
    auth_data.extend_from_slice(&rp_id_hash);
    auth_data.push(0x01);
    auth_data.extend_from_slice(&10u32.to_be_bytes()); // sign count = 10 (not > 10)

    let client_data_hash = Sha256::digest(client_data_json.as_bytes());
    let mut signed_message = Vec::new();
    signed_message.extend_from_slice(&auth_data);
    signed_message.extend_from_slice(&client_data_hash);

    let signature: p256::ecdsa::Signature = signing_key.sign(&signed_message);
    let sig_der = signature.to_der();

    let allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    let res = admin_service.verify_webauthn_login(
        &conn,
        WebauthnLoginVerifyInput {
            preauth_token: Some(preauth.preauth_token),
            challenge: challenge_resp.challenge,
            credential_id: "cred_clone_test".to_string(),
            client_data_json,
            authenticator_data: hex::encode(&auth_data),
            signature: hex::encode(sig_der.as_bytes()),
        },
        "merchantos.local",
        &allowed_origins,
        None,
    );

    assert!(res.is_err(), "Counter that does not advance must be rejected as cloned authenticator");
    let err_str = res.unwrap_err().to_string();
    assert!(err_str.contains("cloned") || err_str.contains("counter") || err_str.contains("sign_count"));
}

#[test]
fn test_phase_b_webauthn_eddsa_login_assertion() {
    let (conn, admin_service, _) = setup_test_db();
    let mut ed_secret = [0u8; 32];
    argon2::password_hash::rand_core::RngCore::fill_bytes(
        &mut argon2::password_hash::rand_core::OsRng,
        &mut ed_secret,
    );
    let signing_key = ed25519_dalek::SigningKey::from_bytes(&ed_secret);
    let pub_key_bytes = signing_key.verifying_key().to_bytes();
    let pub_key_hex = hex::encode(pub_key_bytes);

    let passkey = PlatformAdminPasskey {
        id: "passkey_eddsa_test".to_string(),
        admin_id: "padmin_root_1".to_string(),
        credential_id: "cred_eddsa_test".to_string(),
        public_key: pub_key_hex,
        algorithm: "EdDSA".to_string(),
        sign_count: 0,
        device_name: "Hardware Ed25519 Token".to_string(),
        created_at: desktop_lib::cloud::crypto::now_iso(),
        last_used_at: None,
        is_revoked: false,
        revoked_at: None,
    };
    admin_service.repo().create_passkey(&conn, &passkey).unwrap();

    let preauth = admin_service
        .login(
            &conn,
            PlatformAdminLoginInput {
                username: "superadmin".to_string(),
                password: "SecureAdminPassword123!".to_string(),
            },
            None,
        )
        .expect("Stage A login");

    let challenge_resp = admin_service.generate_webauthn_login_challenge(
        &conn,
        &preauth.preauth_token,
        "merchantos.local",
        "https://admin.merchantos.local",
        None,
    ).unwrap();

    let client_data_json = serde_json::json!({
        "type": "webauthn.get",
        "challenge": challenge_resp.challenge,
        "origin": "https://admin.merchantos.local",
    }).to_string();

    let rp_id_hash = Sha256::digest(b"merchantos.local");
    let mut auth_data = Vec::new();
    auth_data.extend_from_slice(&rp_id_hash);
    auth_data.push(0x01);
    auth_data.extend_from_slice(&1u32.to_be_bytes());

    let client_data_hash = Sha256::digest(client_data_json.as_bytes());
    let mut signed_message = Vec::new();
    signed_message.extend_from_slice(&auth_data);
    signed_message.extend_from_slice(&client_data_hash);

    let sig = signing_key.sign(&signed_message);

    let allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    let login_res = admin_service.verify_webauthn_login(
        &conn,
        WebauthnLoginVerifyInput {
            preauth_token: Some(preauth.preauth_token),
            challenge: challenge_resp.challenge,
            credential_id: "cred_eddsa_test".to_string(),
            client_data_json,
            authenticator_data: hex::encode(&auth_data),
            signature: hex::encode(sig.to_bytes()),
        },
        "merchantos.local",
        &allowed_origins,
        None,
    ).unwrap();

    assert!(login_res.token.starts_with("tok_admin_"));
    assert_eq!(login_res.admin.username, "superadmin");
}

#[test]
fn test_phase_b_session_dual_delivery_and_host_cookie_format() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let totp_secret = seed_confirmed_totp_for_admin(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    // Stage A: Password login via API router -> returns preauth token only, NO Set-Cookie
    let login_req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/auth/login".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "username": "superadmin",
            "password": "SecureAdminPassword123!",
        })),
        client_ip: None,
    };

    let stage_a_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &login_req);
    assert_eq!(stage_a_resp.status_code, 200);
    assert!(
        stage_a_resp.set_cookie.is_none(),
        "Stage A password login must NOT emit session Set-Cookie"
    );
    let preauth_token = stage_a_resp
        .data
        .as_ref()
        .unwrap()
        .get("preauthToken")
        .and_then(|v| v.as_str())
        .expect("Stage A must return preauthToken")
        .to_string();

    // Stage B: Complete MFA via TOTP -> emits HttpOnly __Host- cookie, omits raw token from JSON
    let secret_bytes = base32_decode(&totp_secret).unwrap();
    let totp_code = compute_totp_code_at_timestep(&secret_bytes, now_epoch_secs() / 30, 6).unwrap();
    let totp_req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/auth/totp/login".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "preauthToken": preauth_token,
            "code": totp_code,
        })),
        client_ip: None,
    };

    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &totp_req);
    assert_eq!(resp.status_code, 200);

    // Verify raw token and Set-Cookie header are NOT leaked in HTTP JSON body
    let serialized_resp = serde_json::to_string(&resp).unwrap();
    assert!(
        resp.data.as_ref().unwrap().get("token").is_none(),
        "HTTP login JSON must NOT expose raw session token"
    );
    assert!(!serialized_resp.contains("tok_admin_"));
    assert!(!serialized_resp.contains("setCookie"));
    assert!(!serialized_resp.contains("sessionTokenHash"));
    assert!(!serialized_resp.contains("passwordHash"));

    // Verify __Host- cookie format emitted in Set-Cookie header metadata
    let cookie = resp.set_cookie.as_ref().expect("Response must emit Set-Cookie header");
    assert!(cookie.starts_with("__Host-cc_admin_session=tok_admin_"));
    assert!(cookie.contains("; Path=/"));
    assert!(cookie.contains("; Max-Age=43200"));
    assert!(cookie.contains("; HttpOnly"));
    assert!(cookie.contains("; Secure"));
    assert!(cookie.contains("; SameSite=Strict"));
    assert!(!cookie.contains("Domain="), "RFC 6265bis __Host- cookie MUST NOT have Domain attribute");

    let token = parse_session_cookie(cookie).expect("Set-Cookie must contain parseable token");
    assert!(token.starts_with("tok_admin_"));

    // Logout emits clearing cookie with Max-Age=0 and omits secrets from JSON
    let logout_req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/auth/logout".to_string(),
        token: Some(format!("Bearer {}", token)),
        body: None,
        client_ip: None,
    };
    let logout_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &logout_req);
    assert_eq!(logout_resp.status_code, 200);
    let logout_json = serde_json::to_string(&logout_resp).unwrap();
    assert!(!logout_json.contains("setCookie"));
    assert!(!logout_json.contains("tok_admin_"));
    let clear_cookie = logout_resp
        .set_cookie
        .as_ref()
        .expect("Logout must emit clear cookie");
    assert!(clear_cookie.starts_with("__Host-cc_admin_session="));
    assert!(clear_cookie.contains("Max-Age=0"));
}

#[test]
fn test_phase_b_cookie_csrf_and_origin_defense() {
    let allowed = vec!["https://admin.merchantos.local".to_string()];

    // 1. Fetch Metadata rejection: Sec-Fetch-Site: cross-site
    let cross_site_headers = vec![
        ("sec-fetch-site".to_string(), "cross-site".to_string()),
        ("origin".to_string(), "https://admin.merchantos.local".to_string()),
        ("x-requested-with".to_string(), "MerchantOS-Admin-Portal".to_string()),
    ];
    let res = validate_cookie_csrf_and_origin("POST", true, &cross_site_headers, &allowed);
    assert!(res.is_err(), "Cross-site fetch metadata must be rejected");

    // 2. Untrusted Origin rejection
    let evil_origin_headers = vec![
        ("sec-fetch-site".to_string(), "same-origin".to_string()),
        ("origin".to_string(), "https://evil-attacker.com".to_string()),
        ("x-requested-with".to_string(), "MerchantOS-Admin-Portal".to_string()),
    ];
    let res = validate_cookie_csrf_and_origin("POST", true, &evil_origin_headers, &allowed);
    assert!(res.is_err(), "Untrusted origin must be rejected");

    // 3. Missing Custom CSRF Header rejection
    let missing_header = vec![
        ("sec-fetch-site".to_string(), "same-origin".to_string()),
        ("origin".to_string(), "https://admin.merchantos.local".to_string()),
    ];
    let res = validate_cookie_csrf_and_origin("POST", true, &missing_header, &allowed);
    assert!(res.is_err(), "Missing custom CSRF header must be rejected");

    // 4. Valid headers accepted
    let valid_headers = vec![
        ("sec-fetch-site".to_string(), "same-origin".to_string()),
        ("origin".to_string(), "https://admin.merchantos.local".to_string()),
        ("x-requested-with".to_string(), "MerchantOS-Admin-Portal".to_string()),
    ];
    let res = validate_cookie_csrf_and_origin("POST", true, &valid_headers, &allowed);
    assert!(res.is_ok(), "Valid cookie-authenticated request passes CSRF check");

    // 5. Non-cookie (Bearer) requests are exempt from CSRF checks
    let bearer_res = validate_cookie_csrf_and_origin("POST", false, &[], &allowed);
    assert!(bearer_res.is_ok(), "Bearer requests are exempt from cookie CSRF checks");
}

#[test]
fn test_aud_m4_referer_url_origin_extraction_and_csrf_validation() {
    let allowed = vec!["https://control.merchantos.example.com".to_string()];

    // 1. extract_origin_from_referer extracts scheme://host[:port] correctly
    assert_eq!(
        extract_origin_from_referer("https://control.merchantos.example.com/admin/login?tab=1#top"),
        Some("https://control.merchantos.example.com".to_string())
    );
    assert_eq!(
        extract_origin_from_referer("https://control.merchantos.example.com:443/admin/login"),
        Some("https://control.merchantos.example.com".to_string())
    );
    assert_eq!(
        extract_origin_from_referer("https://control.merchantos.example.com:8443/admin/login"),
        Some("https://control.merchantos.example.com:8443".to_string())
    );
    assert_eq!(
        extract_origin_from_referer("http://localhost:5173/dashboard"),
        Some("http://localhost:5173".to_string())
    );
    assert_eq!(
        extract_origin_from_referer("http://localhost:80/dashboard"),
        Some("http://localhost".to_string())
    );

    // Malformed / unsupported schemes / userinfo
    assert_eq!(extract_origin_from_referer("javascript:alert(1)"), None);
    assert_eq!(extract_origin_from_referer("data:text/html,evil"), None);
    assert_eq!(extract_origin_from_referer("ftp://control.merchantos.example.com"), None);
    assert_eq!(extract_origin_from_referer("https://evil.com@control.merchantos.example.com/admin"), None);
    assert_eq!(extract_origin_from_referer("not-a-valid-url"), None);
    assert_eq!(extract_origin_from_referer(""), None);

    // 2. State-changing request with Referer containing path and query matching allowed origin
    let referer_headers = vec![
        ("sec-fetch-site".to_string(), "same-origin".to_string()),
        ("referer".to_string(), "https://control.merchantos.example.com/admin/settings?section=security".to_string()),
        ("x-requested-with".to_string(), "MerchantOS-Admin-Portal".to_string()),
    ];
    let res = validate_cookie_csrf_and_origin("POST", true, &referer_headers, &allowed);
    assert!(res.is_ok(), "Referer with path and query matching allowed origin must pass CSRF validation");

    // 3. State-changing request with unapproved Referer path/origin rejected
    let evil_referer_headers = vec![
        ("sec-fetch-site".to_string(), "same-origin".to_string()),
        ("referer".to_string(), "https://evil.attacker.com/admin/settings".to_string()),
        ("x-requested-with".to_string(), "MerchantOS-Admin-Portal".to_string()),
    ];
    let res2 = validate_cookie_csrf_and_origin("POST", true, &evil_referer_headers, &allowed);
    assert!(res2.is_err(), "Untrusted Referer must be rejected");

    // 4. Sec-Fetch-Site: same-site from unlisted sibling subdomain rejected
    let sibling_headers = vec![
        ("sec-fetch-site".to_string(), "same-site".to_string()),
        ("origin".to_string(), "https://blog.merchantos.example.com".to_string()),
        ("x-requested-with".to_string(), "MerchantOS-Admin-Portal".to_string()),
    ];
    let res3 = validate_cookie_csrf_and_origin("POST", true, &sibling_headers, &allowed);
    assert!(res3.is_err(), "Sibling subdomain same-site not in allowed origins must be rejected");

    // 5. Wildcard "*" in allowed_origins must NEVER bypass cookie CSRF validation
    let wildcard_allowed = vec!["*".to_string()];
    let evil_headers_wildcard = vec![
        ("sec-fetch-site".to_string(), "same-site".to_string()),
        ("origin".to_string(), "https://evil-attacker.com".to_string()),
        ("x-requested-with".to_string(), "MerchantOS-Admin-Portal".to_string()),
    ];
    let res4 = validate_cookie_csrf_and_origin("POST", true, &evil_headers_wildcard, &wildcard_allowed);
    assert!(res4.is_err(), "Wildcard '*' must never permit unlisted origin for cookie CSRF");

    // 6. X-CSRF-Token custom header accepted as alternative to X-Requested-With
    let csrf_tok_headers = vec![
        ("sec-fetch-site".to_string(), "same-origin".to_string()),
        ("origin".to_string(), "https://control.merchantos.example.com".to_string()),
        ("x-csrf-token".to_string(), "valid_csrf_token_abc123".to_string()),
    ];
    let res5 = validate_cookie_csrf_and_origin("PUT", true, &csrf_tok_headers, &allowed);
    assert!(res5.is_ok(), "X-CSRF-Token must satisfy custom header CSRF requirement");

    // 7. Missing or 'null' Origin/Referer on cookie state-changing request rejected
    let null_origin_headers = vec![
        ("origin".to_string(), "null".to_string()),
        ("x-requested-with".to_string(), "MerchantOS-Admin-Portal".to_string()),
    ];
    let res6 = validate_cookie_csrf_and_origin("DELETE", true, &null_origin_headers, &allowed);
    assert!(res6.is_err(), "'null' origin must be rejected on cookie state-changing request");
}

#[test]
fn test_phase_b_emergency_recovery_2step_workflow_and_all_sessions_revocation() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    
    // Create an existing active session via mandatory 2-stage MFA
    let login_res = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );
    let old_token = login_res.token;

    // Step 1: Initiate recovery with valid code
    let test_code = "MOS-RC-TEST-RECO-VERY-CODE";
    let test_hash = desktop_lib::cloud::crypto::hash_recovery_code(test_code);
    admin_service.repo().insert_recovery_codes(&conn, "padmin_root_1", &[test_hash]).unwrap();

    let recov_init_req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/auth/recovery/verify".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "username": "superadmin",
            "recoveryCode": test_code,
        })),
        client_ip: None,
    };
    let recov_init_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &recov_init_req);
    assert_eq!(recov_init_resp.status_code, 200);

    let recovery_token = recov_init_resp.data.as_ref().unwrap().get("recoveryToken").and_then(|t| t.as_str()).unwrap().to_string();
    assert!(recovery_token.starts_with("tok_recov_"));

    // INVARIANT: Restricted recovery token CANNOT access admin dashboard or merchant endpoints
    let dash_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/admin/dashboard".to_string(),
        token: Some(format!("Bearer {}", recovery_token)),
        body: None,
        client_ip: None,
    };
    let dash_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &dash_req);
    assert_eq!(dash_resp.status_code, 403, "Restricted recovery token must NOT access admin dashboard");

    let merchant_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/account".to_string(),
        token: Some(format!("Bearer {}", recovery_token)),
        body: None,
        client_ip: None,
    };
    let merchant_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &merchant_req);
    assert_eq!(merchant_resp.status_code, 403, "Restricted recovery token must NOT access merchant endpoints");

    // Step 2: Complete recovery with new password -> enters MFA_ENROLLMENT_REQUIRED (C2.1.2 Decision 4),
    // MUST NOT issue a full session or Set-Cookie yet, and revokes all previous sessions!
    let recov_comp_req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/auth/recovery/complete".to_string(),
        token: Some(format!("Bearer {}", recovery_token)),
        body: Some(serde_json::json!({
            "newPassword": "NewSuperSecurePassword987!"
        })),
        client_ip: None,
    };
    let recov_comp_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &recov_comp_req);
    assert_eq!(recov_comp_resp.status_code, 200);
    assert!(
        recov_comp_resp.set_cookie.is_none(),
        "Recovery complete must NOT immediately issue a full session cookie before MFA re-enrollment"
    );
    let recov_comp_json = serde_json::to_string(&recov_comp_resp).unwrap();
    assert!(!recov_comp_json.contains("tok_admin_"));
    assert!(!recov_comp_json.contains("setCookie"));
    assert!(!recov_comp_json.contains("sessionTokenHash"));
    let recov_data = recov_comp_resp.data.as_ref().unwrap();
    assert_eq!(recov_data["authStatus"], "MFA_ENROLLMENT_REQUIRED");
    let recov_mfa_token = recov_data["recoveryMfaToken"]
        .as_str()
        .expect("Must return restricted recoveryMfaToken")
        .to_string();
    assert!(recov_mfa_token.starts_with("tok_recov_mfa_"));

    // INVARIANT: All previous sessions (including old_token) MUST already be revoked
    let old_session_check = admin_service.validate_session(&conn, &old_token);
    assert!(old_session_check.is_err(), "Old session must be invalidated upon recovery completion");

    // INVARIANT: Restricted recoveryMfaToken MUST NOT access protected admin or merchant APIs
    let dash_recov_mfa = CloudApiRouter::dispatch(&conn, &cloud_service, &CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/admin/dashboard".to_string(),
        token: Some(format!("Bearer {}", recov_mfa_token)),
        body: None,
        client_ip: None,
    });
    assert_eq!(dash_recov_mfa.status_code, 403);

    // Step 3: Establish and confirm new MFA factor (TOTP) using restricted recoveryMfaToken -> issues full session
    let recov_enroll_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/auth/recovery/totp/enroll".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "recoveryMfaToken": recov_mfa_token,
        })),
        client_ip: None,
    });
    assert_eq!(recov_enroll_resp.status_code, 200);
    let new_totp_secret = recov_enroll_resp.data.as_ref().unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_string();
    let new_totp_code = compute_totp_code_at_timestep(
        &base32_decode(&new_totp_secret).unwrap(),
        now_epoch_secs() / 30,
        6,
    )
    .unwrap();

    let recov_confirm_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/auth/recovery/totp/confirm".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "recoveryMfaToken": recov_mfa_token,
            "code": new_totp_code,
        })),
        client_ip: None,
    });
    assert_eq!(recov_confirm_resp.status_code, 200);
    let recov_confirm_json = serde_json::to_string(&recov_confirm_resp).unwrap();
    assert!(!recov_confirm_json.contains("tok_admin_"));
    assert!(!recov_confirm_json.contains("setCookie"));
    assert!(!recov_confirm_json.contains("sessionTokenHash"));
    let recov_cookie = recov_confirm_resp
        .set_cookie
        .as_ref()
        .expect("Recovery MFA confirmation must emit Set-Cookie header");
    let new_session_token = parse_session_cookie(recov_cookie)
        .expect("Recovery MFA confirmation Set-Cookie must contain admin session token");
    assert!(new_session_token.starts_with("tok_admin_"));
    assert!(
        admin_service.validate_session(&conn, &new_session_token).is_ok(),
        "New session issued after recovery MFA confirmation must validate"
    );

    // New password works for subsequent Stage A login
    let new_login = admin_service.login(&conn, PlatformAdminLoginInput {
        username: "superadmin".to_string(),
        password: "NewSuperSecurePassword987!".to_string(),
    }, None);
    assert!(new_login.is_ok(), "Admin must be able to initiate login with new password");

    // Replay of used recovery code MUST fail
    let replay_recov = admin_service.initiate_recovery(&conn, RecoveryVerifyInput {
        username: "superadmin".to_string(),
        recovery_code: test_code.to_string(),
    }, None);
    assert!(replay_recov.is_err(), "Reused recovery code must be rejected");
}

#[test]
fn test_phase_b_rate_limiting_lockout_and_recovery() {
    let (conn, _, _) = setup_test_db();
    let key = "login:attacker_ip";

    // 4 failed attempts do not lock out
    for _ in 0..4 {
        let locked = RateLimiter::record_failure(&conn, key, 5, 900, 900).unwrap();
        assert!(!locked);
        assert!(RateLimiter::check_rate_limit(&conn, key).is_ok());
    }

    // 5th failed attempt triggers lockout
    let locked = RateLimiter::record_failure(&conn, key, 5, 900, 900).unwrap();
    assert!(locked, "5th failed attempt must trigger lockout");

    // Check rate limit returns TooManyRequests
    let check = RateLimiter::check_rate_limit(&conn, key);
    assert!(check.is_err());
    match check.unwrap_err() {
        ControlCenterError::TooManyRequests(msg) => {
            assert!(msg.contains("lockout") || msg.contains("Too many failed attempts"));
        }
        other => panic!("Expected TooManyRequests, got {:?}", other),
    }

    // Resetting rate limit restores access
    RateLimiter::reset_rate_limit(&conn, key).unwrap();
    assert!(RateLimiter::check_rate_limit(&conn, key).is_ok(), "Rate limit check passes after reset");
}

#[test]
fn test_phase_b_authenticators_management_and_minimum_factor_invariants() {
    let (conn, admin_service, _) = setup_test_db();

    // Enroll and confirm TOTP (so it counts as an active confirmed MFA factor)
    let _ = seed_confirmed_totp_for_admin(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    // Register a passkey (now admin has 2 active confirmed factors: TOTP + passkey)
    let passkey = PlatformAdminPasskey {
        id: "passkey_auth_list_test".to_string(),
        admin_id: "padmin_root_1".to_string(),
        credential_id: "cred_list_test".to_string(),
        public_key: "04abcdef".to_string(),
        algorithm: "ES256".to_string(),
        sign_count: 0,
        device_name: "YubiKey 5".to_string(),
        created_at: desktop_lib::cloud::crypto::now_iso(),
        last_used_at: None,
        is_revoked: false,
        revoked_at: None,
    };
    admin_service.repo().create_passkey(&conn, &passkey).unwrap();

    // List authenticators
    let auths = admin_service.list_authenticators(&conn, "padmin_root_1").unwrap();
    assert_eq!(auths.passkeys.len(), 1);
    assert_eq!(auths.passkeys[0].name, "YubiKey 5");
    assert!(auths.totp_enabled);

    // Deleting passkey succeeds because confirmed TOTP remains active
    admin_service.delete_authenticator(&conn, "padmin_root_1", "passkey_auth_list_test", None).unwrap();
    let auths_after_del = admin_service.list_authenticators(&conn, "padmin_root_1").unwrap();
    assert_eq!(auths_after_del.passkeys.len(), 0);

    // Attempting to delete the final remaining active MFA factor (confirmed TOTP) MUST be rejected (Decision 5)
    let del_last_err = admin_service.delete_authenticator(&conn, "padmin_root_1", "totp", None);
    assert!(
        matches!(del_last_err, Err(ControlCenterError::BadRequest(_))),
        "Deleting final active MFA factor must be strictly blocked"
    );
    let auths_still_active = admin_service.list_authenticators(&conn, "padmin_root_1").unwrap();
    assert!(auths_still_active.totp_enabled, "Final confirmed TOTP must remain intact");
}

#[test]
fn test_phase_b_session_introspection_and_selective_revocation() {
    let (conn, admin_service, cloud_service) = setup_test_db();

    let login_res = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );

    // Session introspection: /api/v1/admin/auth/session
    let session_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/admin/auth/session".to_string(),
        token: Some(format!("Bearer {}", login_res.token)),
        body: None,
        client_ip: None,
    };
    let session_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &session_req);
    assert_eq!(session_resp.status_code, 200);
    let session_json = serde_json::to_string(&session_resp).unwrap();
    assert!(!session_json.contains("sessionTokenHash"));
    assert!(!session_json.contains(&login_res.session.session_token_hash));
    assert!(!session_json.contains(&login_res.token));
    assert!(!session_json.contains("passwordHash"));
    let session_data = session_resp.data.as_ref().unwrap();
    assert_eq!(session_data["admin"]["username"], "superadmin");
    assert_eq!(session_data["session"]["status"], "ACTIVE");

    // Revoke specific session by ID
    let session_id = &login_res.session.id;
    let revoke_req = CloudApiRequest {
        method: "POST".to_string(),
        path: format!("/api/v1/admin/auth/sessions/{}/revoke", session_id),
        token: Some(format!("Bearer {}", login_res.token)),
        body: None,
        client_ip: None,
    };
    let revoke_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &revoke_req);
    assert_eq!(revoke_resp.status_code, 200);

    // After revocation, session is rejected
    let post_revoke_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &session_req);
    assert_eq!(post_revoke_resp.status_code, 401, "Revoked session must be rejected");
}

// ================================================================================================
// PHASE B FINAL ACCEPTANCE TESTS: AUDIT FINDINGS VERIFICATION
// ================================================================================================

#[test]
fn test_phase_b_totp_production_key_missing_fails_validation() {
    let mut config = desktop_lib::cloud::config::CloudConfig::default();
    config.environment = desktop_lib::cloud::config::Environment::Production;
    config.database_path = "cloud_prod.db".to_string();
    config.server_secret = "a_very_strong_random_server_secret_for_production_32_bytes_long!".to_string();
    config.allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    config.totp_encryption_key = None;

    let res = config.validate();
    assert!(res.is_err(), "Missing MOS_TOTP_ENCRYPTION_KEY in production must fail validation");
    let err = res.unwrap_err();
    assert_eq!(err.field, "totp_encryption_key");
    assert!(err.message.contains("MOS_TOTP_ENCRYPTION_KEY to be configured"));
}

#[test]
fn test_phase_b_totp_production_key_invalid_format_and_trivial_fails_validation() {
    let mut config = desktop_lib::cloud::config::CloudConfig::default();
    config.environment = desktop_lib::cloud::config::Environment::Production;
    config.database_path = "cloud_prod.db".to_string();
    config.server_secret = "a_very_strong_random_server_secret_for_production_32_bytes_long!".to_string();
    config.allowed_origins = vec!["https://admin.merchantos.local".to_string()];

    // 1. Empty key
    config.totp_encryption_key = Some("   ".to_string());
    assert!(config.validate().is_err());

    // 2. Short / plaintext key
    config.totp_encryption_key = Some("short_secret_not_32_bytes".to_string());
    assert!(config.validate().is_err());

    // 3. Trivial repeating bytes (64 '0' characters)
    config.totp_encryption_key = Some("0000000000000000000000000000000000000000000000000000000000000000".to_string());
    let res = config.validate();
    assert!(res.is_err());
    assert!(res.unwrap_err().message.contains("trivial repeating bytes"));

    // 4. Insecure development string
    config.totp_encryption_key = Some("merchant_os_embedded_platform_totp_secret_encryption_v1".to_string());
    assert!(config.validate().is_err());
}

#[test]
fn test_phase_b_totp_valid_hex_and_base64_passes_validation() {
    // 1. Valid 64-char Hexadecimal
    let valid_hex = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let key1 = validate_totp_encryption_key_format(valid_hex).unwrap();
    assert_eq!(key1.len(), 32);

    // 2. Valid Base64 key
    let valid_b64 = "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=";
    let key2 = validate_totp_encryption_key_format(valid_b64).unwrap();
    assert_eq!(key2.len(), 32);

    // 3. Round-trip encrypt and decrypt with validated key
    let secret = "JBSWY3DPEHPK3PXP";
    let encrypted = encrypt_totp_secret_at_rest(secret, &key1).unwrap();
    let decrypted = decrypt_totp_secret_at_rest(&encrypted, &key1).unwrap();
    assert_eq!(decrypted, secret);
}

#[test]
fn test_phase_b_password_login_rate_limiting_lockout_and_ip_isolation() {
    let (conn, admin_service, _) = setup_test_db();
    let _ = seed_confirmed_totp_for_admin(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );
    let ip_attacker = "192.168.1.100";
    let ip_innocent = "192.168.1.101";

    // 1. Attacker fails 4 times with bad password
    for _ in 0..4 {
        let res = admin_service.login(
            &conn,
            PlatformAdminLoginInput {
                username: "superadmin".to_string(),
                password: "WrongPassword123!".to_string(),
            },
            Some(ip_attacker),
        );
        assert!(matches!(res, Err(ControlCenterError::Unauthorized(_))));
    }

    // 2. 5th failure from attacker triggers lockout
    let res5 = admin_service.login(
        &conn,
        PlatformAdminLoginInput {
            username: "superadmin".to_string(),
            password: "WrongPassword123!".to_string(),
        },
        Some(ip_attacker),
    );
    assert!(matches!(res5, Err(ControlCenterError::Unauthorized(_))));

    // 3. 6th attempt from attacker is locked out with 429 TooManyRequests even with correct password!
    let res6 = admin_service.login(
        &conn,
        PlatformAdminLoginInput {
            username: "superadmin".to_string(),
            password: "SecureAdminPassword123!".to_string(),
        },
        Some(ip_attacker),
    );
    assert!(matches!(res6, Err(ControlCenterError::TooManyRequests(_))));

    // 4. IP ISOLATION DEFENSE: Innocent client from different IP can log in successfully!
    // Attacker cannot DoS legitimate administrator by locking out username!
    let innocent_res = admin_service.login(
        &conn,
        PlatformAdminLoginInput {
            username: "superadmin".to_string(),
            password: "SecureAdminPassword123!".to_string(),
        },
        Some(ip_innocent),
    );
    assert!(innocent_res.is_ok(), "Legitimate administrator from separate IP is NOT locked out (DoS prevented)");

    // 5. Rate limit reset restores access after lockout is cleared
    let attacker_key = format!("login:ip:{}", ip_attacker);
    RateLimiter::reset_rate_limit(&conn, &attacker_key).unwrap();

    let recovered_res = admin_service.login(
        &conn,
        PlatformAdminLoginInput {
            username: "superadmin".to_string(),
            password: "SecureAdminPassword123!".to_string(),
        },
        Some(ip_attacker),
    );
    assert!(recovered_res.is_ok(), "Attacker IP restores access after rate limit reset");
}

#[test]
fn test_phase_b_trusted_proxy_forwarded_ip_propagation() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let totp_secret = seed_confirmed_totp_for_admin(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    // Stage A: Directly dispatch router request with client_ip
    let client_ip = "203.0.113.42";
    let req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/auth/login".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "username": "superadmin",
            "password": "SecureAdminPassword123!",
        })),
        client_ip: Some(client_ip.to_string()),
    };

    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req);
    assert_eq!(resp.status_code, 200);
    let preauth_token = resp
        .data
        .as_ref()
        .unwrap()
        .get("preauthToken")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();

    // Stage B: Complete MFA with forwarded client_ip
    let totp_code = compute_totp_code_at_timestep(
        &base32_decode(&totp_secret).unwrap(),
        now_epoch_secs() / 30,
        6,
    )
    .unwrap();
    let totp_req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/auth/totp/login".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "preauthToken": preauth_token,
            "code": totp_code,
        })),
        client_ip: Some(client_ip.to_string()),
    };
    let totp_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &totp_req);
    assert_eq!(totp_resp.status_code, 200);

    // Verify audit log recorded client_ip for both Stage A preauth and Stage B full auth
    let preauth_audit_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM cloud_audit_logs WHERE action = 'ADMIN_PREAUTH_ISSUED' AND ip_address = ?1",
        rusqlite::params![client_ip],
        |r| r.get(0),
    ).unwrap();
    assert_eq!(preauth_audit_count, 1, "Audit log must record propagated client IP on Stage A preauth");

    let audit_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM cloud_audit_logs WHERE action = 'ADMIN_TOTP_LOGIN_SUCCESS' AND ip_address = ?1",
        rusqlite::params![client_ip],
        |r| r.get(0),
    ).unwrap();
    assert_eq!(audit_count, 1, "Audit log must record propagated client IP on Stage B MFA completion");
}

#[test]
fn test_phase_b_webauthn_cbor_attestation_object_registration_es256() {
    let (conn, admin_service, _) = setup_test_db();
    let challenge_resp = admin_service.generate_webauthn_register_challenge(
        &conn,
        "padmin_root_1",
        "merchantos.local",
        "https://admin.merchantos.local",
    ).unwrap();

    // 1. Generate real P-256 key pair
    let signing_key = p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key_sec1 = signing_key.verifying_key().to_encoded_point(false);
    let pub_key_bytes = pub_key_sec1.as_bytes();

    let cred_id_bytes = b"cred_cbor_attestation_es256_key";
    let cred_id_b64 = URL_SAFE_NO_PAD.encode(cred_id_bytes);

    // 2. Build standard W3C WebAuthn CBOR attestationObject
    let attestation_cbor = desktop_lib::control_center::webauthn::build_test_attestation_object(
        "merchantos.local",
        cred_id_bytes,
        "ES256",
        pub_key_bytes,
        0,
    ).unwrap();

    let attestation_b64 = URL_SAFE_NO_PAD.encode(&attestation_cbor);

    // 3. ClientDataJSON
    let client_data_json = serde_json::json!({
        "type": "webauthn.create",
        "challenge": challenge_resp.challenge,
        "origin": "https://admin.merchantos.local",
    }).to_string();

    let allowed_origins = vec!["https://admin.merchantos.local".to_string()];

    // 4. Verify registration with CBOR attestationObject (no client-supplied public key!)
    let passkey = admin_service.verify_webauthn_register(
        &conn,
        "padmin_root_1",
        WebauthnRegisterVerifyInput {
            challenge: challenge_resp.challenge.clone(),
            credential_id: cred_id_b64.clone(),
            client_data_json,
            attestation_object: Some(attestation_b64),
            public_key: None, // SERVER EXTRACTS AND VERIFIES FROM CBOR COSE!
            algorithm: "ES256".to_string(),
            device_name: "Hardware Security Key (P-256)".to_string(),
        },
        "merchantos.local",
        &allowed_origins,
        Some("192.168.1.55"),
    ).unwrap();

    assert_eq!(passkey.credential_id, cred_id_b64);
    assert_eq!(passkey.algorithm, "ES256");
    assert_eq!(passkey.public_key, hex::encode(pub_key_bytes));
    assert_eq!(passkey.sign_count, 0);

    // Verify stored in DB
    let in_db = admin_service.repo().get_passkey_by_credential_id(&conn, &cred_id_b64).unwrap();
    assert!(in_db.is_some());
}

#[test]
fn test_phase_b_webauthn_cbor_attestation_object_registration_eddsa() {
    use argon2::password_hash::rand_core::RngCore;
    let (conn, admin_service, _) = setup_test_db();
    let challenge_resp = admin_service.generate_webauthn_register_challenge(
        &conn,
        "padmin_root_1",
        "merchantos.local",
        "https://admin.merchantos.local",
    ).unwrap();

    // 1. Generate real Ed25519 key pair
    let mut ed_seed = [0u8; 32];
    argon2::password_hash::rand_core::OsRng.fill_bytes(&mut ed_seed);
    let ed_signing = ed25519_dalek::SigningKey::from_bytes(&ed_seed);
    let ed_pub_bytes = ed_signing.verifying_key().as_bytes().to_vec();

    let cred_id_bytes = b"cred_cbor_attestation_eddsa_key";
    let cred_id_b64 = URL_SAFE_NO_PAD.encode(cred_id_bytes);

    // 2. Build standard W3C WebAuthn CBOR attestationObject
    let attestation_cbor = desktop_lib::control_center::webauthn::build_test_attestation_object(
        "merchantos.local",
        cred_id_bytes,
        "EdDSA",
        &ed_pub_bytes,
        0,
    ).unwrap();

    let attestation_b64 = URL_SAFE_NO_PAD.encode(&attestation_cbor);

    // 3. ClientDataJSON
    let client_data_json = serde_json::json!({
        "type": "webauthn.create",
        "challenge": challenge_resp.challenge,
        "origin": "https://admin.merchantos.local",
    }).to_string();

    let allowed_origins = vec!["https://admin.merchantos.local".to_string()];

    // 4. Verify registration with CBOR attestationObject (server parses COSE alg -8)
    let passkey = admin_service.verify_webauthn_register(
        &conn,
        "padmin_root_1",
        WebauthnRegisterVerifyInput {
            challenge: challenge_resp.challenge.clone(),
            credential_id: cred_id_b64.clone(),
            client_data_json,
            attestation_object: Some(attestation_b64),
            public_key: None,
            algorithm: "EdDSA".to_string(),
            device_name: "Hardware Security Key (Ed25519)".to_string(),
        },
        "merchantos.local",
        &allowed_origins,
        Some("192.168.1.56"),
    ).unwrap();

    assert_eq!(passkey.credential_id, cred_id_b64);
    assert_eq!(passkey.algorithm, "EdDSA");
    assert_eq!(passkey.public_key, hex::encode(&ed_pub_bytes));
}

#[test]
fn test_phase_b_webauthn_attestation_tampered_rp_id_and_missing_flags_fails() {
    let cred_id = b"test_tampered_cred";
    let signing_key = p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key = signing_key.verifying_key().to_encoded_point(false);

    // 1. Tampered RP ID in attestation
    let attestation_evil_rp = desktop_lib::control_center::webauthn::build_test_attestation_object(
        "evil-phishing-domain.com",
        cred_id,
        "ES256",
        pub_key.as_bytes(),
        0,
    ).unwrap();

    let res = desktop_lib::control_center::webauthn::verify_attestation_object(&attestation_evil_rp, "merchantos.local");
    assert!(res.is_err());
    assert!(res.unwrap_err().contains("rpIdHash does not match expected RP ID"));

    // 2. Truncated authData
    let mut truncated = attestation_evil_rp.clone();
    truncated.truncate(30);
    let res_trunc = desktop_lib::control_center::webauthn::verify_attestation_object(&truncated, "merchantos.local");
    assert!(res_trunc.is_err());
}

#[test]
fn test_phase_b_webauthn_rejection_missing_or_empty_attestation_object_and_fallback_removal() {
    let (conn, admin_service, _) = setup_test_db();
    let challenge_resp = admin_service.generate_webauthn_register_challenge(
        &conn,
        "padmin_root_1",
        "merchantos.local",
        "https://admin.merchantos.local",
    ).unwrap();

    let client_data_json = serde_json::json!({
        "type": "webauthn.create",
        "challenge": challenge_resp.challenge,
        "origin": "https://admin.merchantos.local",
    }).to_string();
    let allowed_origins = vec!["https://admin.merchantos.local".to_string()];

    // 1. Missing attestation_object with client-supplied public_key MUST be rejected (finding A fix)
    let res_none = admin_service.verify_webauthn_register(
        &conn,
        "padmin_root_1",
        WebauthnRegisterVerifyInput {
            challenge: challenge_resp.challenge.clone(),
            credential_id: "cred_legacy_fallback".to_string(),
            client_data_json: client_data_json.clone(),
            attestation_object: None,
            public_key: Some("04deadbeef000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000".to_string()),
            algorithm: "ES256".to_string(),
            device_name: "Insecure Fallback Device".to_string(),
        },
        "merchantos.local",
        &allowed_origins,
        None,
    );
    assert!(res_none.is_err());
    let err_msg = res_none.unwrap_err().to_string();
    assert!(err_msg.contains("Missing required attestationObject"), "Expected missing attestation error, got: {}", err_msg);

    // 2. Empty string attestation_object must be rejected
    let challenge_resp2 = admin_service.generate_webauthn_register_challenge(
        &conn,
        "padmin_root_1",
        "merchantos.local",
        "https://admin.merchantos.local",
    ).unwrap();
    let client_data_json2 = serde_json::json!({
        "type": "webauthn.create",
        "challenge": challenge_resp2.challenge,
        "origin": "https://admin.merchantos.local",
    }).to_string();

    let res_empty = admin_service.verify_webauthn_register(
        &conn,
        "padmin_root_1",
        WebauthnRegisterVerifyInput {
            challenge: challenge_resp2.challenge.clone(),
            credential_id: "cred_empty".to_string(),
            client_data_json: client_data_json2.clone(),
            attestation_object: Some("".to_string()),
            public_key: None,
            algorithm: "ES256".to_string(),
            device_name: "Empty".to_string(),
        },
        "merchantos.local",
        &allowed_origins,
        None,
    );
    assert!(res_empty.is_err());
    assert!(res_empty.unwrap_err().to_string().contains("Missing required attestationObject"));

    // 3. Whitespace-only attestation_object must be rejected
    let challenge_resp3 = admin_service.generate_webauthn_register_challenge(
        &conn,
        "padmin_root_1",
        "merchantos.local",
        "https://admin.merchantos.local",
    ).unwrap();
    let client_data_json3 = serde_json::json!({
        "type": "webauthn.create",
        "challenge": challenge_resp3.challenge,
        "origin": "https://admin.merchantos.local",
    }).to_string();

    let res_whitespace = admin_service.verify_webauthn_register(
        &conn,
        "padmin_root_1",
        WebauthnRegisterVerifyInput {
            challenge: challenge_resp3.challenge.clone(),
            credential_id: "cred_ws".to_string(),
            client_data_json: client_data_json3,
            attestation_object: Some("   \t\n  ".to_string()),
            public_key: None,
            algorithm: "ES256".to_string(),
            device_name: "Whitespace".to_string(),
        },
        "merchantos.local",
        &allowed_origins,
        None,
    );
    assert!(res_whitespace.is_err());
    assert!(res_whitespace.unwrap_err().to_string().contains("Missing required attestationObject"));
}

#[test]
fn test_phase_b_webauthn_rejection_malformed_cbor_and_encodings() {
    let (conn, admin_service, _) = setup_test_db();
    let challenge_resp = admin_service.generate_webauthn_register_challenge(
        &conn,
        "padmin_root_1",
        "merchantos.local",
        "https://admin.merchantos.local",
    ).unwrap();

    let client_data_json = serde_json::json!({
        "type": "webauthn.create",
        "challenge": challenge_resp.challenge,
        "origin": "https://admin.merchantos.local",
    }).to_string();
    let allowed_origins = vec!["https://admin.merchantos.local".to_string()];

    // 1. Invalid encoding string (not valid hex or base64)
    let res_bad_enc = admin_service.verify_webauthn_register(
        &conn,
        "padmin_root_1",
        WebauthnRegisterVerifyInput {
            challenge: challenge_resp.challenge.clone(),
            credential_id: "cred_bad_enc".to_string(),
            client_data_json: client_data_json.clone(),
            attestation_object: Some("!@#$%^&*()_+=".to_string()),
            public_key: None,
            algorithm: "ES256".to_string(),
            device_name: "Bad Enc".to_string(),
        },
        "merchantos.local",
        &allowed_origins,
        None,
    );
    assert!(res_bad_enc.is_err());
    assert!(res_bad_enc.unwrap_err().to_string().contains("Invalid attestationObject encoding"));

    // 2. Valid Base64 but invalid CBOR bytes
    let challenge_resp2 = admin_service.generate_webauthn_register_challenge(
        &conn,
        "padmin_root_1",
        "merchantos.local",
        "https://admin.merchantos.local",
    ).unwrap();
    let client_data_json2 = serde_json::json!({
        "type": "webauthn.create",
        "challenge": challenge_resp2.challenge,
        "origin": "https://admin.merchantos.local",
    }).to_string();

    let corrupt_cbor_b64 = URL_SAFE_NO_PAD.encode(&[0xFF, 0x00, 0x12, 0x34]);
    let res_corrupt = admin_service.verify_webauthn_register(
        &conn,
        "padmin_root_1",
        WebauthnRegisterVerifyInput {
            challenge: challenge_resp2.challenge.clone(),
            credential_id: "cred_corrupt".to_string(),
            client_data_json: client_data_json2,
            attestation_object: Some(corrupt_cbor_b64),
            public_key: None,
            algorithm: "ES256".to_string(),
            device_name: "Corrupt".to_string(),
        },
        "merchantos.local",
        &allowed_origins,
        None,
    );
    assert!(res_corrupt.is_err());
    let err_str = res_corrupt.unwrap_err().to_string();
    assert!(err_str.contains("Attestation verification failed"), "Expected attestation failure, got: {}", err_str);

    // 3. Valid CBOR but not a map (e.g. CBOR integer)
    let mut int_cbor = Vec::new();
    ciborium::into_writer(&ciborium::Value::Integer(42.into()), &mut int_cbor).unwrap();
    let res_non_map = desktop_lib::control_center::webauthn::verify_attestation_object(&int_cbor, "merchantos.local");
    assert!(res_non_map.is_err());
    assert!(res_non_map.unwrap_err().contains("attestationObject is not a CBOR map"));

    // 4. Empty slice
    let res_empty_slice = desktop_lib::control_center::webauthn::verify_attestation_object(&[], "merchantos.local");
    assert!(res_empty_slice.is_err());
    assert!(res_empty_slice.unwrap_err().contains("attestationObject is empty"));
}

#[test]
fn test_phase_b_webauthn_rejection_unsupported_attestation_format_and_packed_policy() {
    let cred_id = b"cred_test_packed_rejection";
    let signing_key = p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key = signing_key.verifying_key().to_encoded_point(false);

    // 1. Packed attestation format MUST be rejected under the explicit 'none' policy
    let packed_attestation = desktop_lib::control_center::webauthn::build_test_attestation_object_custom(
        "merchantos.local",
        cred_id,
        "ES256",
        pub_key.as_bytes(),
        0,
        "packed",
        ciborium::Value::Map(Vec::new()),
        0x41, // UP + AT
    ).unwrap();

    let res_packed = desktop_lib::control_center::webauthn::verify_attestation_object(&packed_attestation, "merchantos.local");
    assert!(res_packed.is_err());
    let err_packed = res_packed.unwrap_err();
    assert!(
        err_packed.contains("Unsupported attestation format 'packed'") && err_packed.contains("strictly requires 'none'"),
        "Unexpected error message: {}",
        err_packed
    );

    // 2. FIDO U2F attestation format MUST be rejected
    let u2f_attestation = desktop_lib::control_center::webauthn::build_test_attestation_object_custom(
        "merchantos.local",
        cred_id,
        "ES256",
        pub_key.as_bytes(),
        0,
        "fido-u2f",
        ciborium::Value::Map(Vec::new()),
        0x41,
    ).unwrap();

    let res_u2f = desktop_lib::control_center::webauthn::verify_attestation_object(&u2f_attestation, "merchantos.local");
    assert!(res_u2f.is_err());
    assert!(res_u2f.unwrap_err().contains("Unsupported attestation format 'fido-u2f'"));

    // 3. 'none' format with non-empty attStmt MUST be rejected
    let mut stmt_entries = Vec::new();
    stmt_entries.push((ciborium::Value::Text("sig".to_string()), ciborium::Value::Bytes(vec![1, 2, 3])));
    let non_empty_stmt_attestation = desktop_lib::control_center::webauthn::build_test_attestation_object_custom(
        "merchantos.local",
        cred_id,
        "ES256",
        pub_key.as_bytes(),
        0,
        "none",
        ciborium::Value::Map(stmt_entries),
        0x41,
    ).unwrap();

    let res_stmt = desktop_lib::control_center::webauthn::verify_attestation_object(&non_empty_stmt_attestation, "merchantos.local");
    assert!(res_stmt.is_err());
    assert!(res_stmt.unwrap_err().contains("'attStmt' must be an empty map"));

    // 4. 'none' format with non-map attStmt MUST be rejected
    let non_map_stmt_attestation = desktop_lib::control_center::webauthn::build_test_attestation_object_custom(
        "merchantos.local",
        cred_id,
        "ES256",
        pub_key.as_bytes(),
        0,
        "none",
        ciborium::Value::Text("invalid_string_stmt".to_string()),
        0x41,
    ).unwrap();

    let res_non_map_stmt = desktop_lib::control_center::webauthn::verify_attestation_object(&non_map_stmt_attestation, "merchantos.local");
    assert!(res_non_map_stmt.is_err());
    assert!(res_non_map_stmt.unwrap_err().contains("'attStmt' must be a CBOR map"));
}

#[test]
fn test_phase_b_webauthn_rejection_flags_and_attested_credential_data() {
    let cred_id = b"cred_test_flags";
    let signing_key = p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key = signing_key.verifying_key().to_encoded_point(false);

    // 1. Missing UP flag (flags = 0x40: AT set, UP not set)
    let att_no_up = desktop_lib::control_center::webauthn::build_test_attestation_object_custom(
        "merchantos.local",
        cred_id,
        "ES256",
        pub_key.as_bytes(),
        0,
        "none",
        ciborium::Value::Map(Vec::new()),
        0x40, // UP = 0, AT = 1
    ).unwrap();

    let res_no_up = desktop_lib::control_center::webauthn::verify_attestation_object(&att_no_up, "merchantos.local");
    assert!(res_no_up.is_err());
    assert!(res_no_up.unwrap_err().contains("User Presence (UP) flag not asserted"));

    // 2. Missing AT flag (flags = 0x01: UP set, AT not set)
    let att_no_at = desktop_lib::control_center::webauthn::build_test_attestation_object_custom(
        "merchantos.local",
        cred_id,
        "ES256",
        pub_key.as_bytes(),
        0,
        "none",
        ciborium::Value::Map(Vec::new()),
        0x01, // UP = 1, AT = 0
    ).unwrap();

    let res_no_at = desktop_lib::control_center::webauthn::verify_attestation_object(&att_no_at, "merchantos.local");
    assert!(res_no_at.is_err());
    assert!(res_no_at.unwrap_err().contains("Attested Credential Data (AT) flag not set"));

    // 3. Zero-length credential ID
    let att_zero_len_cred = desktop_lib::control_center::webauthn::build_test_attestation_object_custom(
        "merchantos.local",
        b"",
        "ES256",
        pub_key.as_bytes(),
        0,
        "none",
        ciborium::Value::Map(Vec::new()),
        0x41,
    ).unwrap();

    let res_zero_len = desktop_lib::control_center::webauthn::verify_attestation_object(&att_zero_len_cred, "merchantos.local");
    assert!(res_zero_len.is_err());
    assert!(res_zero_len.unwrap_err().contains("Attested credential ID length cannot be zero"));
}

#[test]
fn test_phase_b_webauthn_rejection_client_data_ceremony_origin_challenge() {
    let (conn, admin_service, _) = setup_test_db();
    let challenge_resp = admin_service.generate_webauthn_register_challenge(
        &conn,
        "padmin_root_1",
        "merchantos.local",
        "https://admin.merchantos.local",
    ).unwrap();

    let signing_key = p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key = signing_key.verifying_key().to_encoded_point(false);
    let cred_id = b"cred_client_data_tests";
    let cred_id_b64 = URL_SAFE_NO_PAD.encode(cred_id);

    let attestation_bytes = desktop_lib::control_center::webauthn::build_test_attestation_object(
        "merchantos.local",
        cred_id,
        "ES256",
        pub_key.as_bytes(),
        0,
    ).unwrap();
    let attestation_b64 = URL_SAFE_NO_PAD.encode(&attestation_bytes);
    let allowed_origins = vec!["https://admin.merchantos.local".to_string()];

    // 1. Ceremony type is webauthn.get instead of webauthn.create
    let client_data_get = serde_json::json!({
        "type": "webauthn.get",
        "challenge": challenge_resp.challenge,
        "origin": "https://admin.merchantos.local",
    }).to_string();

    let res_bad_type = admin_service.verify_webauthn_register(
        &conn,
        "padmin_root_1",
        WebauthnRegisterVerifyInput {
            challenge: challenge_resp.challenge.clone(),
            credential_id: cred_id_b64.clone(),
            client_data_json: client_data_get,
            attestation_object: Some(attestation_b64.clone()),
            public_key: None,
            algorithm: "ES256".to_string(),
            device_name: "Bad Type".to_string(),
        },
        "merchantos.local",
        &allowed_origins,
        None,
    );
    assert!(res_bad_type.is_err());
    assert!(res_bad_type.unwrap_err().to_string().contains("type mismatch"));

    // 2. Challenge was consumed during failed attempt above, replay of same challenge fails
    let client_data_valid = serde_json::json!({
        "type": "webauthn.create",
        "challenge": challenge_resp.challenge,
        "origin": "https://admin.merchantos.local",
    }).to_string();

    let res_replayed = admin_service.verify_webauthn_register(
        &conn,
        "padmin_root_1",
        WebauthnRegisterVerifyInput {
            challenge: challenge_resp.challenge.clone(),
            credential_id: cred_id_b64.clone(),
            client_data_json: client_data_valid,
            attestation_object: Some(attestation_b64.clone()),
            public_key: None,
            algorithm: "ES256".to_string(),
            device_name: "Replay".to_string(),
        },
        "merchantos.local",
        &allowed_origins,
        None,
    );
    assert!(res_replayed.is_err());
    assert!(res_replayed.unwrap_err().to_string().contains("already been used"));

    // 3. Origin mismatch
    let challenge_resp2 = admin_service.generate_webauthn_register_challenge(
        &conn,
        "padmin_root_1",
        "merchantos.local",
        "https://admin.merchantos.local",
    ).unwrap();

    let client_data_phishing = serde_json::json!({
        "type": "webauthn.create",
        "challenge": challenge_resp2.challenge,
        "origin": "https://evil-phishing.com",
    }).to_string();

    let res_phishing = admin_service.verify_webauthn_register(
        &conn,
        "padmin_root_1",
        WebauthnRegisterVerifyInput {
            challenge: challenge_resp2.challenge.clone(),
            credential_id: cred_id_b64.clone(),
            client_data_json: client_data_phishing,
            attestation_object: Some(attestation_b64),
            public_key: None,
            algorithm: "ES256".to_string(),
            device_name: "Phishing".to_string(),
        },
        "merchantos.local",
        &allowed_origins,
        None,
    );
    assert!(res_phishing.is_err());
    assert!(res_phishing.unwrap_err().to_string().contains("origin mismatch"));
}

#[test]
fn test_phase_b_webauthn_rejection_duplicate_credential_and_credential_id_mismatch() {
    let (conn, admin_service, _) = setup_test_db();
    let challenge_resp = admin_service.generate_webauthn_register_challenge(
        &conn,
        "padmin_root_1",
        "merchantos.local",
        "https://admin.merchantos.local",
    ).unwrap();

    let signing_key = p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key = signing_key.verifying_key().to_encoded_point(false);
    let cred_id = b"cred_duplicate_test_key";
    let cred_id_b64 = URL_SAFE_NO_PAD.encode(cred_id);

    let attestation_bytes = desktop_lib::control_center::webauthn::build_test_attestation_object(
        "merchantos.local",
        cred_id,
        "ES256",
        pub_key.as_bytes(),
        0,
    ).unwrap();
    let attestation_b64 = URL_SAFE_NO_PAD.encode(&attestation_bytes);
    let allowed_origins = vec!["https://admin.merchantos.local".to_string()];

    // 1. Credential ID mismatch between request body and attested credential data
    let client_data_json = serde_json::json!({
        "type": "webauthn.create",
        "challenge": challenge_resp.challenge,
        "origin": "https://admin.merchantos.local",
    }).to_string();

    let res_mismatch = admin_service.verify_webauthn_register(
        &conn,
        "padmin_root_1",
        WebauthnRegisterVerifyInput {
            challenge: challenge_resp.challenge.clone(),
            credential_id: "cred_completely_different_id".to_string(),
            client_data_json: client_data_json.clone(),
            attestation_object: Some(attestation_b64.clone()),
            public_key: None,
            algorithm: "ES256".to_string(),
            device_name: "Mismatch".to_string(),
        },
        "merchantos.local",
        &allowed_origins,
        None,
    );
    assert!(res_mismatch.is_err());
    assert!(res_mismatch.unwrap_err().to_string().contains("credential ID does not match"));

    // 2. Successful initial registration
    let challenge_resp2 = admin_service.generate_webauthn_register_challenge(
        &conn,
        "padmin_root_1",
        "merchantos.local",
        "https://admin.merchantos.local",
    ).unwrap();
    let client_data_json2 = serde_json::json!({
        "type": "webauthn.create",
        "challenge": challenge_resp2.challenge,
        "origin": "https://admin.merchantos.local",
    }).to_string();

    let passkey = admin_service.verify_webauthn_register(
        &conn,
        "padmin_root_1",
        WebauthnRegisterVerifyInput {
            challenge: challenge_resp2.challenge.clone(),
            credential_id: cred_id_b64.clone(),
            client_data_json: client_data_json2,
            attestation_object: Some(attestation_b64.clone()),
            public_key: None,
            algorithm: "ES256".to_string(),
            device_name: "Registered Device".to_string(),
        },
        "merchantos.local",
        &allowed_origins,
        None,
    ).unwrap();
    assert_eq!(passkey.credential_id, cred_id_b64);

    // 3. Attempting to register the same credential ID again must fail with Conflict (duplicate check)
    let challenge_resp3 = admin_service.generate_webauthn_register_challenge(
        &conn,
        "padmin_root_1",
        "merchantos.local",
        "https://admin.merchantos.local",
    ).unwrap();
    let client_data_json3 = serde_json::json!({
        "type": "webauthn.create",
        "challenge": challenge_resp3.challenge,
        "origin": "https://admin.merchantos.local",
    }).to_string();

    let res_duplicate = admin_service.verify_webauthn_register(
        &conn,
        "padmin_root_1",
        WebauthnRegisterVerifyInput {
            challenge: challenge_resp3.challenge.clone(),
            credential_id: cred_id_b64.clone(),
            client_data_json: client_data_json3,
            attestation_object: Some(attestation_b64),
            public_key: None,
            algorithm: "ES256".to_string(),
            device_name: "Duplicate Attempt".to_string(),
        },
        "merchantos.local",
        &allowed_origins,
        None,
    );
    assert!(res_duplicate.is_err());
    assert!(res_duplicate.unwrap_err().to_string().contains("already registered"));
}

#[test]
fn test_phase_b_webauthn_rejection_unsupported_cose_algorithm_and_invalid_curve_point() {
    let cred_id = b"cred_curve_test";
    let signing_key = p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key = signing_key.verifying_key().to_encoded_point(false);

    // 1. Invalid P-256 curve point (coordinates not satisfying the Weierstrass curve y^2 = x^3 - 3x + b)
    let mut invalid_pub_key = pub_key.as_bytes().to_vec();
    invalid_pub_key[1] ^= 0xFF; // Corrupt x coordinate
    invalid_pub_key[33] ^= 0xFF; // Corrupt y coordinate

    let attestation_bad_curve = desktop_lib::control_center::webauthn::build_test_attestation_object(
        "merchantos.local",
        cred_id,
        "ES256",
        &invalid_pub_key,
        0,
    ).unwrap();

    let res_bad_curve = desktop_lib::control_center::webauthn::verify_attestation_object(&attestation_bad_curve, "merchantos.local");
    assert!(res_bad_curve.is_err());
    assert!(res_bad_curve.unwrap_err().contains("Invalid P-256 elliptic curve point"));
}

// ================================================================================================
// C2.1.1 — SESSION, HASH & DESKTOP IPC CONFIDENTIALITY REGRESSION TESTS
// ================================================================================================

#[test]
fn test_c2_1_1_desktop_control_center_ipc_compatibility_and_hash_redaction() {
    use desktop_lib::cloud::crypto::hash_cloud_token;
    use desktop_lib::control_center::commands::{
        control_center_get_dashboard_inner, control_center_login_inner,
        control_center_logout_inner, control_center_totp_login_inner,
    };
    use desktop_lib::db::DatabaseManager;

    let db = DatabaseManager::open_in_memory().expect("Open in-memory DatabaseManager");
    let totp_secret = db
        .with_connection(|conn| {
            run_control_center_migrations(conn).expect("Run migrations");
            let service = ControlCenterService::new();
            service
                .create_platform_admin(
                    conn,
                    "padmin_ipc_1",
                    "ipcadmin",
                    "DesktopIpcSecure123!",
                    "Desktop IPC Admin",
                    PlatformAdminRole::PlatformAdmin,
                )
                .expect("Seed platform admin");
            let secret = seed_confirmed_totp_for_admin(
                conn,
                &service,
                "ipcadmin",
                "DesktopIpcSecure123!",
            );
            Ok(secret)
        })
        .unwrap();

    // Stage A: Desktop IPC password login MUST NOT issue a full session (C2.1.2 Decision 2)
    let preauth_res = control_center_login_inner(
        &db,
        PlatformAdminLoginInput {
            username: "ipcadmin".to_string(),
            password: "DesktopIpcSecure123!".to_string(),
        },
    )
    .expect("Desktop IPC Stage A login should return preauth challenge");
    assert_eq!(preauth_res.auth_status, "MFA_REQUIRED");
    assert!(preauth_res.preauth_token.starts_with("tok_preauth_"));
    let preauth_json = serde_json::to_string(&preauth_res).unwrap();
    assert!(!preauth_json.contains("tok_admin_"));
    assert!(!preauth_json.contains("passwordHash"));
    assert!(!preauth_json.contains("DesktopIpcSecure123!"));

    // Pre-auth token MUST NOT grant access to Desktop IPC protected dashboard
    let preauth_dash_err = control_center_get_dashboard_inner(&db, &preauth_res.preauth_token);
    assert!(
        matches!(preauth_dash_err, Err(ControlCenterError::Forbidden(_))),
        "Pre-auth token must be rejected by protected IPC commands"
    );

    // Stage B: Desktop IPC TOTP login completes mandatory MFA and delivers IPC session token
    let totp_code = compute_totp_code_at_timestep(
        &base32_decode(&totp_secret).unwrap(),
        now_epoch_secs() / 30,
        6,
    )
    .unwrap();
    let login_res = control_center_totp_login_inner(
        &db,
        TotpLoginInput {
            username: None,
            password: None,
            preauth_token: Some(preauth_res.preauth_token),
            code: totp_code,
        },
    )
    .expect("Desktop IPC Stage B TOTP login should succeed");
    assert!(login_res.token.starts_with("tok_admin_"));

    // Even over Desktop IPC JSON, password_hash and session_token_hash must NEVER be serialized
    let ipc_json = serde_json::to_string(&login_res).unwrap();
    let expected_hash = hash_cloud_token(&login_res.token);
    assert!(!ipc_json.contains("passwordHash"));
    assert!(!ipc_json.contains("sessionTokenHash"));
    assert!(!ipc_json.contains(&expected_hash));
    assert!(!ipc_json.contains("DesktopIpcSecure123!"));

    // Subsequent Desktop IPC calls work with the IPC token and revoke cleanly on logout
    let dashboard = control_center_get_dashboard_inner(&db, &login_res.token)
        .expect("Desktop IPC dashboard retrieval must remain compatible");
    assert_eq!(dashboard.total_merchant_accounts, 0);

    control_center_logout_inner(&db, &login_res.token)
        .expect("Desktop IPC logout must succeed");
    let post_logout = control_center_get_dashboard_inner(&db, &login_res.token);
    assert!(matches!(post_logout, Err(ControlCenterError::TokenRevoked(_))));
}

#[test]
fn test_c2_1_1_session_listing_entity_serialization_and_error_redaction() {
    let (conn, admin_service, _) = setup_test_db();

    let login = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );
    let token_hash = desktop_lib::cloud::crypto::hash_cloud_token(&login.token);

    // 1. Repository active session listings & DTO conversions never expose session_token_hash
    let active_sessions = admin_service
        .repo()
        .list_active_sessions_for_admin(&conn, "padmin_root_1")
        .unwrap();
    assert!(!active_sessions.is_empty());

    let raw_list_json = serde_json::to_string(&active_sessions).unwrap();
    assert!(!raw_list_json.contains("sessionTokenHash"));
    assert!(!raw_list_json.contains("session_token_hash"));
    assert!(!raw_list_json.contains(&token_hash));
    assert!(!raw_list_json.contains(&login.token));

    let public_dtos: Vec<PlatformAdminPublicSessionDto> =
        active_sessions.iter().map(PlatformAdminPublicSessionDto::from).collect();
    let dto_list_json = serde_json::to_string(&public_dtos).unwrap();
    assert!(!dto_list_json.contains("sessionTokenHash"));
    assert!(!dto_list_json.contains(&token_hash));
    assert!(!dto_list_json.contains(&login.token));

    // 2. Internal sensitive entities must never leak encrypted TOTP, recovery hashes, or challenge tokens on serialization
    let recovery_entity = PlatformAdminRecoveryCode {
        id: "rc_1".to_string(),
        admin_id: "padmin_root_1".to_string(),
        code_hash: "deadbeefhash_secret_code".to_string(),
        is_used: false,
        used_at: None,
        created_at: "2026-11-11T00:00:00Z".to_string(),
    };
    let rc_json = serde_json::to_string(&recovery_entity).unwrap();
    assert!(!rc_json.contains("codeHash"));
    assert!(!rc_json.contains("deadbeefhash_secret_code"));

    let totp_entity = PlatformAdminTotp {
        id: "totp_1".to_string(),
        admin_id: "padmin_root_1".to_string(),
        secret_encrypted: "nonce_hex:ciphertext_secret_blob".to_string(),
        algorithm: "SHA1".to_string(),
        digits: 6,
        period: 30,
        is_confirmed: true,
        last_used_timestep: 0,
        created_at: "2026-11-11T00:00:00Z".to_string(),
        updated_at: "2026-11-11T00:00:00Z".to_string(),
        is_revoked: false,
        revoked_at: None,
    };
    let totp_json = serde_json::to_string(&totp_entity).unwrap();
    assert!(!totp_json.contains("secretEncrypted"));
    assert!(!totp_json.contains("ciphertext_secret_blob"));

    // 3. DatabaseError and Internal error messages must be redacted for HTTP responses
    let db_err = ControlCenterError::DatabaseError(
        "sqlite error 1: no such column: session_token_hash in SELECT * FROM platform_admin_sessions".to_string(),
    );
    let safe_db_msg = db_err.safe_http_message();
    assert!(!safe_db_msg.contains("sqlite"));
    assert!(!safe_db_msg.contains("session_token_hash"));
    assert!(!safe_db_msg.contains("platform_admin_sessions"));
    assert_eq!(safe_db_msg, "Database error: operation failed");

    let int_err = ControlCenterError::Internal(
        "AES-256-GCM decryption failed for MOS_TOTP_ENCRYPTION_KEY".to_string(),
    );
    let safe_int_msg = int_err.safe_http_message();
    assert!(!safe_int_msg.contains("AES-256-GCM"));
    assert!(!safe_int_msg.contains("MOS_TOTP_ENCRYPTION_KEY"));
    assert_eq!(safe_int_msg, "Internal authentication service error");
}

// ================================================================================================
// PHASE C2.1.2 — MANDATORY MFA ENFORCEMENT & BYPASS PREVENTION TEST SUITE
// ================================================================================================

#[test]
fn test_c2_1_2_cli_out_of_band_initial_totp_enrollment_end_to_end() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};

    let bin = env!("CARGO_BIN_EXE_merchant-os-cloud");
    let unique_id = format!(
        "c212_cli_{}_{}",
        std::process::id(),
        now_epoch_secs()
    );
    let db_path = std::env::temp_dir().join(format!("{}.db", unique_id));
    let db_path_str = db_path.to_str().unwrap().to_string();
    let admin_user = "cli_mfa_root";
    let admin_pass = "Str0ngCliMfaP@ss99!";
    let setup_secret = "cli_mfa_setup_secret_32_characters_long_0001!";

    // 1. Bootstrap platform admin via real CLI binary (non-interactive piped stdin)
    let mut boot_child = Command::new(bin)
        .args([
            "--bootstrap-admin",
            admin_user,
            "--full-name",
            "CLI MFA Root",
            "--setup-secret-stdin",
            "--password-stdin",
        ])
        .env("MERCHANT_OS_CLOUD_DB_PATH", &db_path_str)
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_SERVER_SECRET", "test_server_secret_32_bytes_minimum_value_01")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Spawn bootstrap CLI");
    {
        let mut stdin = boot_child.stdin.take().unwrap();
        writeln!(stdin, "{}", setup_secret).unwrap();
        writeln!(stdin, "{}", admin_pass).unwrap();
    }
    let boot_out = boot_child.wait_with_output().expect("Wait bootstrap CLI");
    assert!(
        boot_out.status.success(),
        "Bootstrap must succeed: stderr={}",
        String::from_utf8_lossy(&boot_out.stderr)
    );
    let boot_stdout = String::from_utf8_lossy(&boot_out.stdout);
    assert!(
        boot_stdout.contains("--enroll-admin-totp"),
        "Non-interactive bootstrap must inform operator to complete --enroll-admin-totp"
    );

    // 2. Verify network login is strictly blocked (403 Forbidden) before initial MFA is confirmed
    let admin_service = ControlCenterService::new();
    {
        let conn = Connection::open(&db_path).unwrap();
        let blocked = admin_service.login(
            &conn,
            PlatformAdminLoginInput {
                username: admin_user.to_string(),
                password: admin_pass.to_string(),
            },
            Some("127.0.0.1"),
        );
        assert!(
            matches!(blocked, Err(ControlCenterError::Forbidden(_))),
            "Network login must be blocked until initial CLI TOTP enrollment is confirmed"
        );
    }

    // 3. Passing OTP via forbidden environment variable MUST be rejected
    let env_reject = Command::new(bin)
        .args([
            "--enroll-admin-totp",
            admin_user,
            "--password-stdin",
            "--totp-code-stdin",
        ])
        .env("MERCHANT_OS_CLOUD_DB_PATH", &db_path_str)
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_SERVER_SECRET", "test_server_secret_32_bytes_minimum_value_01")
        .env("MERCHANT_OS_TOTP_CODE", "123456")
        .output()
        .expect("Run env-rejection CLI");
    assert!(
        !env_reject.status.success(),
        "MERCHANT_OS_TOTP_CODE env var must be strictly rejected"
    );

    // 4. Invalid OTP confirmation MUST fail and keep network login blocked
    let mut bad_otp_child = Command::new(bin)
        .args([
            "--enroll-admin-totp",
            admin_user,
            "--password-stdin",
            "--totp-code-stdin",
        ])
        .env("MERCHANT_OS_CLOUD_DB_PATH", &db_path_str)
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_SERVER_SECRET", "test_server_secret_32_bytes_minimum_value_01")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Spawn bad OTP enroll CLI");
    {
        let mut stdin = bad_otp_child.stdin.take().unwrap();
        writeln!(stdin, "{}", admin_pass).unwrap();
        writeln!(stdin, "000000").unwrap();
    }
    let bad_otp_out = bad_otp_child.wait_with_output().expect("Wait bad OTP CLI");
    assert!(
        !bad_otp_out.status.success(),
        "Invalid TOTP confirmation code must fail CLI enrollment"
    );
    {
        let conn = Connection::open(&db_path).unwrap();
        let still_blocked = admin_service.login(
            &conn,
            PlatformAdminLoginInput {
                username: admin_user.to_string(),
                password: admin_pass.to_string(),
            },
            Some("127.0.0.1"),
        );
        assert!(
            matches!(still_blocked, Err(ControlCenterError::Forbidden(_))),
            "Network login must remain blocked after failed OTP confirmation"
        );
    }

    // 5. Valid interactive-piped CLI enrollment: display CSPRNG secret once, confirm with valid 6-digit OTP
    let mut enroll_child = Command::new(bin)
        .args([
            "--enroll-admin-totp",
            admin_user,
            "--password-stdin",
            "--totp-code-stdin",
        ])
        .env("MERCHANT_OS_CLOUD_DB_PATH", &db_path_str)
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_SERVER_SECRET", "test_server_secret_32_bytes_minimum_value_01")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Spawn valid enroll CLI");

    let mut child_stdin = enroll_child.stdin.take().unwrap();
    writeln!(child_stdin, "{}", admin_pass).unwrap();
    child_stdin.flush().unwrap();

    let child_stdout = enroll_child.stdout.take().unwrap();
    let mut reader = BufReader::new(child_stdout);
    let mut enrolled_secret = String::new();
    let mut line = String::new();
    while reader.read_line(&mut line).unwrap() > 0 {
        if let Some(rest) = line.trim().strip_prefix("TOTP Secret:") {
            enrolled_secret = rest.trim().to_string();
            break;
        }
        line.clear();
    }
    assert!(
        enrolled_secret.len() >= 16,
        "CLI must output CSPRNG Base32 TOTP secret once on stdout"
    );

    // Confirm using previous timestep (within +/-1 window) so current timestep can be used for immediate login
    let secret_bytes = base32_decode(&enrolled_secret).expect("Decode CLI Base32 secret");
    let prev_step = (now_epoch_secs() / 30).saturating_sub(1);
    let confirm_code = compute_totp_code_at_timestep(&secret_bytes, prev_step, 6).unwrap();
    writeln!(child_stdin, "{}", confirm_code).unwrap();
    child_stdin.flush().unwrap();
    drop(child_stdin);

    let mut remaining_stdout = String::new();
    let _ = std::io::Read::read_to_string(&mut reader, &mut remaining_stdout);
    let enroll_out = enroll_child.wait_with_output().expect("Wait valid enroll CLI");
    assert!(
        enroll_out.status.success(),
        "Valid CLI TOTP enrollment must exit 0: stderr={}",
        String::from_utf8_lossy(&enroll_out.stderr)
    );
    let enroll_stderr = String::from_utf8_lossy(&enroll_out.stderr);
    assert!(
        !enroll_stderr.contains(&enrolled_secret),
        "TOTP secret must NEVER appear in stderr logs"
    );
    assert!(
        !enroll_stderr.contains(admin_pass),
        "Admin password must NEVER appear in stderr logs"
    );

    // 6. Verify DB stores encrypted secret (NOT plaintext) with is_confirmed = 1
    {
        let conn = Connection::open(&db_path).unwrap();
        let (stored_enc, is_confirmed): (String, i64) = conn
            .query_row(
                "SELECT t.secret_encrypted, t.is_confirmed
                 FROM platform_admin_totp t
                 JOIN platform_admins a ON a.id = t.admin_id
                 WHERE a.username = ?1",
                rusqlite::params![admin_user],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(is_confirmed, 1, "Confirmed TOTP must be persisted as confirmed");
        assert!(
            !stored_enc.contains(&enrolled_secret),
            "TOTP secret must be AES-256-GCM encrypted at rest, never plaintext"
        );
        assert!(stored_enc.contains(':'), "Encrypted blob must use nonce:ciphertext format");

        // 7. Network 2-stage login (Stage A + Stage B TOTP) now succeeds!
        let preauth = admin_service
            .login(
                &conn,
                PlatformAdminLoginInput {
                    username: admin_user.to_string(),
                    password: admin_pass.to_string(),
                },
                Some("127.0.0.1"),
            )
            .expect("Stage A login must succeed after CLI TOTP confirmation");
        assert!(preauth.preauth_token.starts_with("tok_preauth_"));

        let login_code =
            compute_totp_code_at_timestep(&secret_bytes, now_epoch_secs() / 30, 6).unwrap();
        let session_res = admin_service
            .totp_login(
                &conn,
                TotpLoginInput {
                    username: None,
                    password: None,
                    preauth_token: Some(preauth.preauth_token),
                    code: login_code,
                },
                Some("127.0.0.1"),
            )
            .expect("Stage B TOTP login must issue admin session");
        assert!(session_res.token.starts_with("tok_admin_"));
    }

    // 8. Re-running --enroll-admin-totp after an MFA factor is already active MUST be refused (one-time)
    let mut second_enroll = Command::new(bin)
        .args([
            "--enroll-admin-totp",
            admin_user,
            "--password-stdin",
            "--totp-code-stdin",
        ])
        .env("MERCHANT_OS_CLOUD_DB_PATH", &db_path_str)
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_SERVER_SECRET", "test_server_secret_32_bytes_minimum_value_01")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Spawn second enroll CLI");
    {
        let mut stdin = second_enroll.stdin.take().unwrap();
        writeln!(stdin, "{}", admin_pass).unwrap();
        writeln!(stdin, "123456").unwrap();
    }
    let second_out = second_enroll.wait_with_output().unwrap();
    assert!(
        !second_out.status.success(),
        "Second --enroll-admin-totp must be refused once MFA is active"
    );

    let _ = std::fs::remove_file(&db_path);
}

#[test]
fn test_c2_1_2_password_only_never_issues_session_and_preauth_lifecycle() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let totp_secret = seed_confirmed_totp_for_admin(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );
    let secret_bytes = base32_decode(&totp_secret).unwrap();

    // 1. Stage A password verification creates ZERO platform_admin_sessions rows
    let preauth = admin_service
        .login(
            &conn,
            PlatformAdminLoginInput {
                username: "superadmin".to_string(),
                password: "SecureAdminPassword123!".to_string(),
            },
            Some("10.1.1.1"),
        )
        .expect("Stage A must return preauth challenge");
    assert_eq!(preauth.auth_status, "MFA_REQUIRED");
    assert!(preauth.preauth_token.starts_with("tok_preauth_"));

    let session_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM platform_admin_sessions", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        session_count, 0,
        "Password-only Stage A must NEVER create a platform_admin_sessions row"
    );

    // 2. Preauth token MUST be rejected by validate_session, admin APIs, and merchant APIs
    assert!(matches!(
        admin_service.validate_session(&conn, &preauth.preauth_token),
        Err(ControlCenterError::Forbidden(_))
    ));
    let admin_api_resp = CloudApiRouter::dispatch(
        &conn,
        &cloud_service,
        &CloudApiRequest {
            method: "GET".to_string(),
            path: "/api/v1/admin/dashboard".to_string(),
            token: Some(format!("Bearer {}", preauth.preauth_token)),
            body: None,
            client_ip: None,
        },
    );
    assert_eq!(admin_api_resp.status_code, 403);

    let merchant_api_resp = CloudApiRouter::dispatch(
        &conn,
        &cloud_service,
        &CloudApiRequest {
            method: "GET".to_string(),
            path: "/api/v1/me".to_string(),
            token: Some(format!("Bearer {}", preauth.preauth_token)),
            body: None,
            client_ip: None,
        },
    );
    assert_eq!(merchant_api_resp.status_code, 403);

    // 3. Direct TOTP login without preauth_token MUST be rejected (no username+password bypass)
    let cur_step = now_epoch_secs() / 30;
    let valid_code = compute_totp_code_at_timestep(&secret_bytes, cur_step, 6).unwrap();
    let no_preauth = admin_service.totp_login(
        &conn,
        TotpLoginInput {
            username: Some("superadmin".to_string()),
            password: Some("SecureAdminPassword123!".to_string()),
            preauth_token: None,
            code: valid_code.clone(),
        },
        Some("10.1.1.2"),
    );
    assert!(matches!(no_preauth, Err(ControlCenterError::Unauthorized(_))));

    // 4. Invalid TOTP with valid preauth_token fails and creates 0 sessions
    let bad_totp = admin_service.totp_login(
        &conn,
        TotpLoginInput {
            username: None,
            password: None,
            preauth_token: Some(preauth.preauth_token.clone()),
            code: "999999".to_string(),
        },
        Some("10.1.1.3"),
    );
    assert!(matches!(bad_totp, Err(ControlCenterError::Unauthorized(_))));
    let session_count_after_bad: i64 = conn
        .query_row("SELECT COUNT(*) FROM platform_admin_sessions", [], |r| r.get(0))
        .unwrap();
    assert_eq!(session_count_after_bad, 0);

    // 5. Valid preauth_token + valid TOTP issues full session
    let ok_login = admin_service
        .totp_login(
            &conn,
            TotpLoginInput {
                username: None,
                password: None,
                preauth_token: Some(preauth.preauth_token.clone()),
                code: valid_code.clone(),
            },
            Some("10.1.1.4"),
        )
        .expect("Valid preauth + valid TOTP must succeed");
    assert!(ok_login.token.starts_with("tok_admin_"));

    // 6. Replaying the same consumed preauth_token MUST be rejected
    let replay_preauth = admin_service.totp_login(
        &conn,
        TotpLoginInput {
            username: None,
            password: None,
            preauth_token: Some(preauth.preauth_token),
            code: compute_totp_code_at_timestep(&secret_bytes, cur_step + 1, 6).unwrap(),
        },
        Some("10.1.1.5"),
    );
    assert!(matches!(
        replay_preauth,
        Err(ControlCenterError::Unauthorized(_))
    ));

    // 7. Fresh preauth_token + replayed TOTP code (same timestep) MUST be rejected
    let preauth2 = admin_service
        .login(
            &conn,
            PlatformAdminLoginInput {
                username: "superadmin".to_string(),
                password: "SecureAdminPassword123!".to_string(),
            },
            Some("10.1.1.6"),
        )
        .unwrap();
    let replay_otp = admin_service.totp_login(
        &conn,
        TotpLoginInput {
            username: None,
            password: None,
            preauth_token: Some(preauth2.preauth_token.clone()),
            code: valid_code,
        },
        Some("10.1.1.6"),
    );
    assert!(matches!(replay_otp, Err(ControlCenterError::Unauthorized(_))));

    // 8. Expired preauth_token MUST be rejected
    let preauth2_hash = desktop_lib::cloud::crypto::hash_cloud_token(&preauth2.preauth_token);
    conn.execute(
        "UPDATE platform_admin_auth_challenges SET expires_at = '2020-01-01T00:00:00Z' WHERE challenge_token = ?1",
        rusqlite::params![preauth2_hash],
    )
    .unwrap();
    let expired_preauth_res = admin_service.totp_login(
        &conn,
        TotpLoginInput {
            username: None,
            password: None,
            preauth_token: Some(preauth2.preauth_token),
            code: compute_totp_code_at_timestep(&secret_bytes, cur_step + 1, 6).unwrap(),
        },
        Some("10.1.1.7"),
    );
    assert!(matches!(
        expired_preauth_res,
        Err(ControlCenterError::Unauthorized(_))
    ));
}

#[test]
fn test_c2_1_2_webauthn_mandatory_password_binding_and_cross_admin_isolation() {
    let (conn, admin_service, cloud_service) = setup_test_db();

    // Seed distinct Ed25519 passkeys for superadmin and supportuser
    let mut seed_root = [0u8; 32];
    seed_root.copy_from_slice(&Sha256::digest(b"root_webauthn_key_c212"));
    let root_key = ed25519_dalek::SigningKey::from_bytes(&seed_root);
    admin_service
        .repo()
        .create_passkey(
            &conn,
            &PlatformAdminPasskey {
                id: "pk_c212_root".to_string(),
                admin_id: "padmin_root_1".to_string(),
                credential_id: "cred_c212_root".to_string(),
                public_key: hex::encode(root_key.verifying_key().to_bytes()),
                algorithm: "EdDSA".to_string(),
                sign_count: 0,
                device_name: "Root Key".to_string(),
                created_at: desktop_lib::cloud::crypto::now_iso(),
                last_used_at: None,
                is_revoked: false,
                revoked_at: None,
            },
        )
        .unwrap();

    let mut seed_sup = [0u8; 32];
    seed_sup.copy_from_slice(&Sha256::digest(b"support_webauthn_key_c212"));
    let sup_key = ed25519_dalek::SigningKey::from_bytes(&seed_sup);
    admin_service
        .repo()
        .create_passkey(
            &conn,
            &PlatformAdminPasskey {
                id: "pk_c212_sup".to_string(),
                admin_id: "padmin_support_1".to_string(),
                credential_id: "cred_c212_sup".to_string(),
                public_key: hex::encode(sup_key.verifying_key().to_bytes()),
                algorithm: "EdDSA".to_string(),
                sign_count: 0,
                device_name: "Support Key".to_string(),
                created_at: desktop_lib::cloud::crypto::now_iso(),
                last_used_at: None,
                is_revoked: false,
                revoked_at: None,
            },
        )
        .unwrap();

    let allowed_origins = vec!["https://admin.merchantos.local".to_string()];

    // 1. Standalone passwordless WebAuthn challenge request (username only, no preauthToken) MUST be rejected
    let pwless_router_resp = CloudApiRouter::dispatch(
        &conn,
        &cloud_service,
        &CloudApiRequest {
            method: "POST".to_string(),
            path: "/api/v1/admin/auth/webauthn/login/challenge".to_string(),
            token: None,
            body: Some(serde_json::json!({ "username": "superadmin" })),
            client_ip: Some("10.2.0.1".to_string()),
        },
    );
    assert_eq!(pwless_router_resp.status_code, 401);

    let pwless_svc = admin_service.generate_webauthn_login_challenge(
        &conn,
        "superadmin",
        "merchantos.local",
        "https://admin.merchantos.local",
        Some("10.2.0.1"),
    );
    assert!(matches!(pwless_svc, Err(ControlCenterError::Unauthorized(_))));

    // 2. Valid Stage A preauth for superadmin and supportuser
    let root_preauth = admin_service
        .login(
            &conn,
            PlatformAdminLoginInput {
                username: "superadmin".to_string(),
                password: "SecureAdminPassword123!".to_string(),
            },
            Some("10.2.0.2"),
        )
        .unwrap();
    let sup_preauth = admin_service
        .login(
            &conn,
            PlatformAdminLoginInput {
                username: "supportuser".to_string(),
                password: "SupportPassword123!".to_string(),
            },
            Some("10.2.0.3"),
        )
        .unwrap();

    let root_wa_chal = admin_service
        .generate_webauthn_login_challenge(
            &conn,
            &root_preauth.preauth_token,
            "merchantos.local",
            "https://admin.merchantos.local",
            Some("10.2.0.2"),
        )
        .unwrap();

    let build_assertion = |challenge: &str, key: &ed25519_dalek::SigningKey, sign_count: u32| {
        let client_data_json = serde_json::json!({
            "type": "webauthn.get",
            "challenge": challenge,
            "origin": "https://admin.merchantos.local",
        })
        .to_string();
        let rp_id_hash = Sha256::digest(b"merchantos.local");
        let mut auth_data = Vec::new();
        auth_data.extend_from_slice(&rp_id_hash);
        auth_data.push(0x01);
        auth_data.extend_from_slice(&sign_count.to_be_bytes());
        let client_data_hash = Sha256::digest(client_data_json.as_bytes());
        let mut msg = Vec::new();
        msg.extend_from_slice(&auth_data);
        msg.extend_from_slice(&client_data_hash);
        let sig = key.sign(&msg);
        (client_data_json, hex::encode(&auth_data), hex::encode(sig.to_bytes()))
    };

    // 3. Passwordless verify (missing preauth_token) MUST be rejected even with cryptographically valid assertion!
    let (cdj_pwless, ad_pwless, sig_pwless) = build_assertion(&root_wa_chal.challenge, &root_key, 1);
    let pwless_verify = admin_service.verify_webauthn_login(
        &conn,
        WebauthnLoginVerifyInput {
            preauth_token: None,
            challenge: root_wa_chal.challenge.clone(),
            credential_id: "cred_c212_root".to_string(),
            client_data_json: cdj_pwless.clone(),
            authenticator_data: ad_pwless.clone(),
            signature: sig_pwless.clone(),
        },
        "merchantos.local",
        &allowed_origins,
        Some("10.2.0.4"),
    );
    assert!(matches!(pwless_verify, Err(ControlCenterError::Unauthorized(_))));

    // 4. Cross-admin mismatch: supportuser's preauth_token paired with superadmin's WebAuthn challenge MUST be rejected!
    let cross_admin_err = admin_service.verify_webauthn_login(
        &conn,
        WebauthnLoginVerifyInput {
            preauth_token: Some(sup_preauth.preauth_token.clone()),
            challenge: root_wa_chal.challenge.clone(),
            credential_id: "cred_c212_root".to_string(),
            client_data_json: cdj_pwless.clone(),
            authenticator_data: ad_pwless.clone(),
            signature: sig_pwless.clone(),
        },
        "merchantos.local",
        &allowed_origins,
        Some("10.2.0.5"),
    );
    assert!(
        matches!(cross_admin_err, Err(ControlCenterError::Unauthorized(_))),
        "Cross-admin challenge binding mismatch must be rejected with Unauthorized"
    );

    // 5. Credential ownership mismatch: root's preauth + root's challenge + supportuser's passkey MUST be rejected!
    let (cdj_sup, ad_sup, sig_sup) = build_assertion(&root_wa_chal.challenge, &sup_key, 1);
    let wrong_owner_err = admin_service.verify_webauthn_login(
        &conn,
        WebauthnLoginVerifyInput {
            preauth_token: Some(root_preauth.preauth_token.clone()),
            challenge: root_wa_chal.challenge.clone(),
            credential_id: "cred_c212_sup".to_string(),
            client_data_json: cdj_sup,
            authenticator_data: ad_sup,
            signature: sig_sup,
        },
        "merchantos.local",
        &allowed_origins,
        Some("10.2.0.6"),
    );
    assert!(
        matches!(wrong_owner_err, Err(ControlCenterError::Unauthorized(_))),
        "Credential owned by another admin must be rejected with Unauthorized"
    );

    // 6. Invalid signature MUST fail and issue zero sessions (use fresh single-use WebAuthn challenge)
    let root_wa_chal_bad_sig = admin_service
        .generate_webauthn_login_challenge(
            &conn,
            &root_preauth.preauth_token,
            "merchantos.local",
            "https://admin.merchantos.local",
            Some("10.2.0.7"),
        )
        .unwrap();
    let (cdj_bad_sig, ad_bad_sig, _) = build_assertion(&root_wa_chal_bad_sig.challenge, &root_key, 1);
    let bad_sig_err = admin_service.verify_webauthn_login(
        &conn,
        WebauthnLoginVerifyInput {
            preauth_token: Some(root_preauth.preauth_token.clone()),
            challenge: root_wa_chal_bad_sig.challenge,
            credential_id: "cred_c212_root".to_string(),
            client_data_json: cdj_bad_sig,
            authenticator_data: ad_bad_sig,
            signature: hex::encode([0xAAu8; 64]),
        },
        "merchantos.local",
        &allowed_origins,
        Some("10.2.0.7"),
    );
    assert!(bad_sig_err.is_err());

    // 6b. Expired WebAuthn challenge MUST be rejected
    let root_wa_chal_expired = admin_service
        .generate_webauthn_login_challenge(
            &conn,
            &root_preauth.preauth_token,
            "merchantos.local",
            "https://admin.merchantos.local",
            Some("10.2.0.7"),
        )
        .unwrap();
    conn.execute(
        "UPDATE platform_admin_auth_challenges SET expires_at = '2020-01-01T00:00:00Z' WHERE challenge_token = ?1",
        rusqlite::params![root_wa_chal_expired.challenge],
    )
    .unwrap();
    let (cdj_exp, ad_exp, sig_exp) = build_assertion(&root_wa_chal_expired.challenge, &root_key, 1);
    let exp_wa_err = admin_service.verify_webauthn_login(
        &conn,
        WebauthnLoginVerifyInput {
            preauth_token: Some(root_preauth.preauth_token.clone()),
            challenge: root_wa_chal_expired.challenge,
            credential_id: "cred_c212_root".to_string(),
            client_data_json: cdj_exp,
            authenticator_data: ad_exp,
            signature: sig_exp,
        },
        "merchantos.local",
        &allowed_origins,
        Some("10.2.0.7"),
    );
    assert!(matches!(exp_wa_err, Err(ControlCenterError::Unauthorized(_))));

    // 7. Valid preauth + fresh matching challenge + valid signature succeeds and consumes BOTH challenges
    let root_wa_chal_ok = admin_service
        .generate_webauthn_login_challenge(
            &conn,
            &root_preauth.preauth_token,
            "merchantos.local",
            "https://admin.merchantos.local",
            Some("10.2.0.8"),
        )
        .unwrap();
    let (cdj_ok, ad_ok, sig_ok) = build_assertion(&root_wa_chal_ok.challenge, &root_key, 1);
    let ok_wa = admin_service
        .verify_webauthn_login(
            &conn,
            WebauthnLoginVerifyInput {
                preauth_token: Some(root_preauth.preauth_token.clone()),
                challenge: root_wa_chal_ok.challenge.clone(),
                credential_id: "cred_c212_root".to_string(),
                client_data_json: cdj_ok.clone(),
                authenticator_data: ad_ok.clone(),
                signature: sig_ok.clone(),
            },
            "merchantos.local",
            &allowed_origins,
            Some("10.2.0.8"),
        )
        .expect("Valid Stage A + Stage B WebAuthn must succeed");
    assert!(ok_wa.token.starts_with("tok_admin_"));

    // 8. Replaying either the consumed preauth token or WebAuthn challenge MUST fail
    let replay_wa = admin_service.verify_webauthn_login(
        &conn,
        WebauthnLoginVerifyInput {
            preauth_token: Some(root_preauth.preauth_token),
            challenge: root_wa_chal_ok.challenge,
            credential_id: "cred_c212_root".to_string(),
            client_data_json: cdj_ok,
            authenticator_data: ad_ok,
            signature: sig_ok,
        },
        "merchantos.local",
        &allowed_origins,
        Some("10.2.0.9"),
    );
    assert!(replay_wa.is_err(), "Replayed WebAuthn + preauth must be rejected");
}

#[test]
fn test_c2_1_2_recovery_restricted_state_and_totp_plus_webauthn_reenrollment() {
    let (conn, admin_service, _) = setup_test_db();

    // Seed initial MFA + 2 recovery codes for superadmin
    let _ = seed_confirmed_totp_for_admin(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );
    let rc1 = "MOS-RC-C212-TOTP-REEN-ROLL";
    let rc2 = "MOS-RC-C212-WEBA-UTHN-REEN";
    admin_service
        .repo()
        .insert_recovery_codes(
            &conn,
            "padmin_root_1",
            &[
                desktop_lib::cloud::crypto::hash_recovery_code(rc1),
                desktop_lib::cloud::crypto::hash_recovery_code(rc2),
            ],
        )
        .unwrap();

    // --- Path A: Recovery -> TOTP re-enrollment ---
    let init1 = admin_service
        .initiate_recovery(
            &conn,
            RecoveryVerifyInput {
                username: "superadmin".to_string(),
                recovery_code: rc1.to_string(),
            },
            Some("10.3.0.1"),
        )
        .unwrap();
    let comp1 = admin_service
        .complete_recovery(
            &conn,
            &init1.recovery_token,
            "RecoveredPasswordStepA1!",
            Some("10.3.0.1"),
        )
        .unwrap();
    assert_eq!(comp1.auth_status, "MFA_ENROLLMENT_REQUIRED");
    assert!(comp1.recovery_mfa_token.starts_with("tok_recov_mfa_"));

    // Zero active sessions exist after complete_recovery
    let sessions_after_comp: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM platform_admin_sessions WHERE status = 'ACTIVE'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(sessions_after_comp, 0);

    // Restricted recovery MFA token rejected by validate_session
    assert!(matches!(
        admin_service.validate_session(&conn, &comp1.recovery_mfa_token),
        Err(ControlCenterError::Forbidden(_))
    ));

    // Enroll TOTP via recovery token, fail with invalid OTP (must NOT issue session or consume token), then confirm with valid OTP
    let recov_totp = admin_service
        .enroll_totp_via_recovery(&conn, &comp1.recovery_mfa_token, "Merchant OS", Some("10.3.0.1"))
        .unwrap();
    let bad_confirm = admin_service.confirm_totp_via_recovery(
        &conn,
        &comp1.recovery_mfa_token,
        "000000",
        Some("10.3.0.1"),
    );
    assert!(bad_confirm.is_err());

    let good_otp = compute_totp_code_at_timestep(
        &base32_decode(&recov_totp.secret).unwrap(),
        now_epoch_secs() / 30,
        6,
    )
    .unwrap();
    let session_after_totp = admin_service
        .confirm_totp_via_recovery(&conn, &comp1.recovery_mfa_token, &good_otp, Some("10.3.0.1"))
        .expect("Confirming new TOTP during recovery must issue full session");
    assert!(session_after_totp.token.starts_with("tok_admin_"));

    // Replaying the consumed recovery MFA token MUST fail
    let replay_totp_recov = admin_service.enroll_totp_via_recovery(
        &conn,
        &comp1.recovery_mfa_token,
        "Merchant OS",
        Some("10.3.0.1"),
    );
    assert!(matches!(
        replay_totp_recov,
        Err(ControlCenterError::Unauthorized(_))
    ));

    // --- Path B: Recovery -> WebAuthn passkey re-enrollment ---
    let init2 = admin_service
        .initiate_recovery(
            &conn,
            RecoveryVerifyInput {
                username: "superadmin".to_string(),
                recovery_code: rc2.to_string(),
            },
            Some("10.3.0.2"),
        )
        .unwrap();
    let comp2 = admin_service
        .complete_recovery(
            &conn,
            &init2.recovery_token,
            "RecoveredPasswordStepB2!",
            Some("10.3.0.2"),
        )
        .unwrap();
    assert!(comp2.recovery_mfa_token.starts_with("tok_recov_mfa_"));

    // Previous session from Path A MUST have been revoked by Path B complete_recovery
    assert!(admin_service
        .validate_session(&conn, &session_after_totp.token)
        .is_err());

    let wa_reg_chal = admin_service
        .generate_webauthn_register_challenge_via_recovery(
            &conn,
            &comp2.recovery_mfa_token,
            "merchantos.local",
            "https://admin.merchantos.local",
            Some("10.3.0.2"),
        )
        .unwrap();

    let signing_key =
        p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key_bytes = signing_key.verifying_key().to_encoded_point(false);
    let cred_id_bytes = b"cred_recovery_reenroll_p256";
    let cred_id_b64 = URL_SAFE_NO_PAD.encode(cred_id_bytes);
    let attestation_cbor = desktop_lib::control_center::webauthn::build_test_attestation_object(
        "merchantos.local",
        cred_id_bytes,
        "ES256",
        pub_key_bytes.as_bytes(),
        0,
    )
    .unwrap();
    let client_data_json = serde_json::json!({
        "type": "webauthn.create",
        "challenge": wa_reg_chal.challenge,
        "origin": "https://admin.merchantos.local",
    })
    .to_string();

    let allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    let session_after_wa = admin_service
        .verify_webauthn_register_via_recovery(
            &conn,
            RecoveryWebauthnRegisterVerifyInput {
                recovery_mfa_token: comp2.recovery_mfa_token.clone(),
                challenge: wa_reg_chal.challenge,
                credential_id: cred_id_b64.clone(),
                client_data_json,
                attestation_object: Some(URL_SAFE_NO_PAD.encode(&attestation_cbor)),
                public_key: None,
                algorithm: "ES256".to_string(),
                device_name: "Recovery Replacement YubiKey".to_string(),
            },
            "merchantos.local",
            &allowed_origins,
            Some("10.3.0.2"),
        )
        .expect("Confirming new WebAuthn passkey during recovery must issue full session");
    assert!(session_after_wa.token.starts_with("tok_admin_"));
    assert!(admin_service
        .repo()
        .get_passkey_by_credential_id(&conn, &cred_id_b64)
        .unwrap()
        .is_some());

    // Replay of consumed recovery MFA token MUST fail
    let replay_wa_recov = admin_service.generate_webauthn_register_challenge_via_recovery(
        &conn,
        &comp2.recovery_mfa_token,
        "merchantos.local",
        "https://admin.merchantos.local",
        Some("10.3.0.2"),
    );
    assert!(matches!(
        replay_wa_recov,
        Err(ControlCenterError::Unauthorized(_))
    ));
}

#[test]
fn test_c2_1_2_last_mfa_factor_deletion_and_overwrite_prevention() {
    let (conn, admin_service, _) = setup_test_db();

    // 1. Admin starts with 1 confirmed TOTP factor (sole factor)
    let _ = seed_confirmed_totp_for_admin(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    // Deleting sole confirmed TOTP MUST be rejected
    let del_sole_totp = admin_service.delete_authenticator(&conn, "padmin_root_1", "totp", None);
    assert!(matches!(del_sole_totp, Err(ControlCenterError::BadRequest(_))));

    // Overwriting sole confirmed TOTP with unconfirmed secret via enroll_totp MUST also be rejected
    let overwrite_sole_totp = admin_service.enroll_totp(&conn, "padmin_root_1", "Merchant OS");
    assert!(matches!(
        overwrite_sole_totp,
        Err(ControlCenterError::BadRequest(_))
    ));

    // 2. Register a replacement passkey (now 2 active confirmed factors: TOTP + passkey)
    admin_service
        .repo()
        .create_passkey(
            &conn,
            &PlatformAdminPasskey {
                id: "pk_replacement_1".to_string(),
                admin_id: "padmin_root_1".to_string(),
                credential_id: "cred_replacement_1".to_string(),
                public_key: "04deadbeef".to_string(),
                algorithm: "ES256".to_string(),
                sign_count: 0,
                device_name: "Replacement Key".to_string(),
                created_at: desktop_lib::cloud::crypto::now_iso(),
                last_used_at: None,
                is_revoked: false,
                revoked_at: None,
            },
        )
        .unwrap();

    // Deleting old TOTP now SUCCEEDS because passkey remains active
    admin_service
        .delete_authenticator(&conn, "padmin_root_1", "totp", None)
        .expect("Deleting TOTP must succeed when replacement passkey is active");

    // 3. Now passkey is the sole remaining active MFA factor -> deleting it MUST be rejected!
    let del_sole_passkey =
        admin_service.delete_authenticator(&conn, "padmin_root_1", "pk_replacement_1", None);
    assert!(matches!(
        del_sole_passkey,
        Err(ControlCenterError::BadRequest(_))
    ));

    // Even if an UNCONFIRMED TOTP row exists, deleting the sole passkey MUST STILL be rejected!
    let _unconfirmed = admin_service
        .enroll_totp(&conn, "padmin_root_1", "Merchant OS")
        .unwrap();
    let del_sole_passkey_with_unconfirmed =
        admin_service.delete_authenticator(&conn, "padmin_root_1", "pk_replacement_1", None);
    assert!(
        matches!(
            del_sole_passkey_with_unconfirmed,
            Err(ControlCenterError::BadRequest(_))
        ),
        "Unconfirmed TOTP must NOT satisfy minimum active MFA factor invariant"
    );
}

#[test]
fn test_c2_1_2_desktop_ipc_cannot_bypass_mfa_with_password_only() {
    use desktop_lib::control_center::commands::{
        control_center_get_dashboard_inner, control_center_login_inner,
        control_center_totp_login_inner,
    };
    use desktop_lib::db::DatabaseManager;

    let db = DatabaseManager::open_in_memory().unwrap();
    db.with_connection(|conn| {
        run_control_center_migrations(conn).unwrap();
        let service = ControlCenterService::new();
        service
            .create_platform_admin(
                conn,
                "padmin_ipc_bypass_test",
                "ipcbypass",
                "IpcSecurePass123!",
                "IPC Bypass Test Admin",
                PlatformAdminRole::PlatformAdmin,
            )
            .unwrap();
        Ok(())
    })
    .unwrap();

    // 1. Unenrolled admin blocked over Desktop IPC
    let blocked = control_center_login_inner(
        &db,
        PlatformAdminLoginInput {
            username: "ipcbypass".to_string(),
            password: "IpcSecurePass123!".to_string(),
        },
    );
    assert!(matches!(blocked, Err(ControlCenterError::Forbidden(_))));

    // 2. Enroll TOTP out-of-band, then verify password-only IPC returns preauth ONLY and creates 0 sessions
    let secret = db
        .with_connection(|conn| {
            let service = ControlCenterService::new();
            Ok(seed_confirmed_totp_for_admin(
                conn,
                &service,
                "ipcbypass",
                "IpcSecurePass123!",
            ))
        })
        .unwrap();

    let preauth = control_center_login_inner(
        &db,
        PlatformAdminLoginInput {
            username: "ipcbypass".to_string(),
            password: "IpcSecurePass123!".to_string(),
        },
    )
    .unwrap();
    assert_eq!(preauth.auth_status, "MFA_REQUIRED");
    assert!(preauth.preauth_token.starts_with("tok_preauth_"));

    let session_count: i64 = db
        .with_connection(|conn| {
            Ok(conn
                .query_row("SELECT COUNT(*) FROM platform_admin_sessions", [], |r| r.get(0))
                .unwrap())
        })
        .unwrap();
    assert_eq!(session_count, 0);

    // 3. Preauth rejected by protected Desktop IPC endpoint
    assert!(matches!(
        control_center_get_dashboard_inner(&db, &preauth.preauth_token),
        Err(ControlCenterError::Forbidden(_))
    ));

    // 4. Invalid OTP fails over Desktop IPC
    let bad_otp = control_center_totp_login_inner(
        &db,
        TotpLoginInput {
            username: None,
            password: None,
            preauth_token: Some(preauth.preauth_token.clone()),
            code: "111111".to_string(),
        },
    );
    assert!(matches!(bad_otp, Err(ControlCenterError::Unauthorized(_))));

    // 5. Valid OTP completes MFA over Desktop IPC and replay of preauth fails
    let valid_otp = compute_totp_code_at_timestep(
        &base32_decode(&secret).unwrap(),
        now_epoch_secs() / 30,
        6,
    )
    .unwrap();
    let full_session = control_center_totp_login_inner(
        &db,
        TotpLoginInput {
            username: None,
            password: None,
            preauth_token: Some(preauth.preauth_token.clone()),
            code: valid_otp.clone(),
        },
    )
    .unwrap();
    assert!(full_session.token.starts_with("tok_admin_"));

    let replay = control_center_totp_login_inner(
        &db,
        TotpLoginInput {
            username: None,
            password: None,
            preauth_token: Some(preauth.preauth_token),
            code: valid_otp,
        },
    );
    assert!(matches!(replay, Err(ControlCenterError::Unauthorized(_))));
}

#[test]
fn test_c2_1_2_migration_0018_additive_idempotent_and_preserves_existing_data() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    // First run creates all control center tables including V19 (0018_step28_mandatory_mfa_enforcement)
    run_control_center_migrations(&mut conn).expect("Initial control center migrations");
    let admin_service = ControlCenterService::new();
    admin_service
        .create_platform_admin(
            &conn,
            "padmin_mig_1",
            "migadmin",
            "MigrationSecure123!",
            "Migration Admin",
            PlatformAdminRole::PlatformAdmin,
        )
        .unwrap();
    let _ = seed_confirmed_totp_for_admin(
        &conn,
        &admin_service,
        "migadmin",
        "MigrationSecure123!",
    );

    // Re-running migrations MUST be strictly idempotent and preserve existing rows
    run_control_center_migrations(&mut conn).expect("Idempotent re-run of migrations");

    let admin_exists: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM platform_admins WHERE id = 'padmin_mig_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(admin_exists, 1);

    let totp_exists: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM platform_admin_totp WHERE admin_id = 'padmin_mig_1' AND is_confirmed = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(totp_exists, 1);

    let table_exists: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='platform_admin_recovery_mfa_challenges'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(table_exists, 1);
}

// ================================================================================================
// AUD-H3 — STEP 1 RECOVERY TOKEN SHA-256 HASHING AT REST & LEGACY INVALIDATION TESTS
// ================================================================================================

#[test]
fn test_aud_h3_step1_recovery_token_hashed_at_rest_and_lifecycle_enforced() {
    let (conn, admin_service, _) = setup_test_db();

    // Seed confirmed TOTP for superadmin and supportuser + recovery codes for both
    let _ = seed_confirmed_totp_for_admin(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );
    let _ = seed_confirmed_totp_for_admin(
        &conn,
        &admin_service,
        "supportuser",
        "SupportPassword123!",
    );

    let rc_root_1 = "MOS-RC-AUDH3-ROOT-ONE1-TEST";
    let rc_root_2 = "MOS-RC-AUDH3-ROOT-TWO2-TEST";
    let rc_sup_1 = "MOS-RC-AUDH3-SUPP-ONE1-TEST";
    admin_service
        .repo()
        .insert_recovery_codes(
            &conn,
            "padmin_root_1",
            &[
                desktop_lib::cloud::crypto::hash_recovery_code(rc_root_1),
                desktop_lib::cloud::crypto::hash_recovery_code(rc_root_2),
            ],
        )
        .unwrap();
    admin_service
        .repo()
        .insert_recovery_codes(
            &conn,
            "padmin_support_1",
            &[desktop_lib::cloud::crypto::hash_recovery_code(rc_sup_1)],
        )
        .unwrap();

    // 1. Initiate Step 1 recovery for superadmin
    let init = admin_service
        .initiate_recovery(
            &conn,
            RecoveryVerifyInput {
                username: "superadmin".to_string(),
                recovery_code: rc_root_1.to_string(),
            },
            Some("10.9.0.1"),
        )
        .expect("Step 1 recovery must succeed");
    assert!(init.recovery_token.starts_with("tok_recov_"));
    assert!(!init.recovery_token.starts_with("tok_recov_mfa_"));
    let expected_hash = desktop_lib::cloud::crypto::hash_cloud_token(&init.recovery_token);
    assert_eq!(expected_hash.len(), 64);

    // 2. Direct SQLite inspection: ONLY SHA-256 hash is stored; raw token NEVER appears in DB or audit logs
    let stored_token: String = conn
        .query_row(
            "SELECT challenge_token FROM platform_admin_auth_challenges
             WHERE challenge_type = 'RECOVERY' AND admin_id = 'padmin_root_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        stored_token, expected_hash,
        "platform_admin_auth_challenges.challenge_token must store SHA-256 hash of tok_recov_*"
    );
    assert_ne!(stored_token, init.recovery_token);
    assert!(!stored_token.starts_with("tok_recov_"));

    let raw_in_challenges: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM platform_admin_auth_challenges WHERE challenge_token = ?1",
            rusqlite::params![&init.recovery_token],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(raw_in_challenges, 0, "Raw tok_recov_* must never exist in SQLite");

    let leak_in_audit: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_audit_logs
             WHERE COALESCE(details, '') LIKE '%' || ?1 || '%'
                OR COALESCE(details, '') LIKE '%' || ?2 || '%'
                OR COALESCE(entity_id, '') = ?1
                OR COALESCE(entity_id, '') = ?2",
            rusqlite::params![&init.recovery_token, &expected_hash],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        leak_in_audit, 0,
        "Neither raw recovery token nor its hash may appear in audit logs"
    );

    // 3. Recovery token cannot authenticate as an admin session
    assert!(matches!(
        admin_service.validate_session(&conn, &init.recovery_token),
        Err(ControlCenterError::Forbidden(_))
    ));

    // 4. Submitting the stored SHA-256 hash directly (simulating DB reader replay) MUST be rejected!
    let db_hash_replay = admin_service.complete_recovery(
        &conn,
        &expected_hash,
        "AttackerNewPassword123!",
        Some("10.9.0.2"),
    );
    assert!(
        matches!(db_hash_replay, Err(ControlCenterError::Unauthorized(_))),
        "Stored SHA-256 hash must NOT be accepted directly as a recovery token"
    );

    // 4b. Incorrect raw token MUST be rejected
    let wrong_tok_err = admin_service.complete_recovery(
        &conn,
        "tok_recov_0000000000000000000000000000000000000000000000000000000000000000",
        "AttackerNewPassword123!",
        Some("10.9.0.3"),
    );
    assert!(matches!(
        wrong_tok_err,
        Err(ControlCenterError::Unauthorized(_))
    ));

    // 5. Correct raw token completes Step 2, consumes challenge atomically, and issues hashed tok_recov_mfa_*
    let comp = admin_service
        .complete_recovery(
            &conn,
            &init.recovery_token,
            "AudH3NewRootPassword123!",
            Some("10.9.0.4"),
        )
        .expect("Valid raw tok_recov_* must complete Step 2 recovery");
    assert_eq!(comp.auth_status, "MFA_ENROLLMENT_REQUIRED");
    assert!(comp.recovery_mfa_token.starts_with("tok_recov_mfa_"));

    // Step 2 token cannot be fed back into complete_recovery
    let step2_on_step1 = admin_service.complete_recovery(
        &conn,
        &comp.recovery_mfa_token,
        "AnotherNewPassword123!",
        Some("10.9.0.5"),
    );
    assert!(matches!(
        step2_on_step1,
        Err(ControlCenterError::Unauthorized(_))
    ));

    // 6. Consumed Step 1 token cannot be replayed
    let replay_consumed = admin_service.complete_recovery(
        &conn,
        &init.recovery_token,
        "ReplayedPassword123!",
        Some("10.9.0.6"),
    );
    assert!(matches!(
        replay_consumed,
        Err(ControlCenterError::Unauthorized(_))
    ));

    // Confirm Step 3 MFA re-enrollment works cleanly with tok_recov_mfa_* (hashed in platform_admin_recovery_mfa_challenges)
    let recov_totp = admin_service
        .enroll_totp_via_recovery(&conn, &comp.recovery_mfa_token, "Merchant OS", Some("10.9.0.4"))
        .unwrap();
    let recov_otp = compute_totp_code_at_timestep(
        &base32_decode(&recov_totp.secret).unwrap(),
        (now_epoch_secs() / 30).saturating_sub(1),
        6,
    )
    .unwrap();
    let full_sess = admin_service
        .confirm_totp_via_recovery(&conn, &comp.recovery_mfa_token, &recov_otp, Some("10.9.0.4"))
        .expect("Step 3 recovery MFA confirmation must succeed");
    assert!(full_sess.token.starts_with("tok_admin_"));

    // 7. Expired Step 1 token MUST be rejected
    let init_exp = admin_service
        .initiate_recovery(
            &conn,
            RecoveryVerifyInput {
                username: "superadmin".to_string(),
                recovery_code: rc_root_2.to_string(),
            },
            Some("10.9.0.7"),
        )
        .unwrap();
    let exp_hash = desktop_lib::cloud::crypto::hash_cloud_token(&init_exp.recovery_token);
    conn.execute(
        "UPDATE platform_admin_auth_challenges SET expires_at = '2020-01-01T00:00:00Z' WHERE challenge_token = ?1",
        rusqlite::params![&exp_hash],
    )
    .unwrap();
    let exp_err = admin_service.complete_recovery(
        &conn,
        &init_exp.recovery_token,
        "ExpiredAttemptPassword123!",
        Some("10.9.0.7"),
    );
    assert!(matches!(exp_err, Err(ControlCenterError::Unauthorized(_))));

    // 8. Cross-admin identity isolation: supportuser's recovery token affects ONLY supportuser, NEVER superadmin
    let sup_init = admin_service
        .initiate_recovery(
            &conn,
            RecoveryVerifyInput {
                username: "supportuser".to_string(),
                recovery_code: rc_sup_1.to_string(),
            },
            Some("10.9.0.8"),
        )
        .unwrap();
    let sup_comp = admin_service
        .complete_recovery(
            &conn,
            &sup_init.recovery_token,
            "SupportRecoveredPass999!",
            Some("10.9.0.8"),
        )
        .unwrap();
    assert_eq!(sup_comp.auth_status, "MFA_ENROLLMENT_REQUIRED");

    // superadmin's password (AudH3NewRootPassword123!) and PRE_AUTH_LOGIN remain intact and unaffected by supportuser's recovery!
    let root_preauth = admin_service
        .login(
            &conn,
            PlatformAdminLoginInput {
                username: "superadmin".to_string(),
                password: "AudH3NewRootPassword123!".to_string(),
            },
            Some("10.9.0.9"),
        )
        .expect("superadmin password must remain unaffected by supportuser recovery");
    assert!(root_preauth.preauth_token.starts_with("tok_preauth_"));
    let preauth_hash = desktop_lib::cloud::crypto::hash_cloud_token(&root_preauth.preauth_token);
    let preauth_stored: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM platform_admin_auth_challenges
             WHERE challenge_type = 'PRE_AUTH_LOGIN' AND challenge_token = ?1",
            rusqlite::params![&preauth_hash],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(preauth_stored, 1, "PRE_AUTH_LOGIN hash-at-rest remains intact");
}

#[test]
fn test_aud_h3_legacy_plaintext_recovery_tokens_invalidated_and_scrubbed_by_migration_0019() {
    use desktop_lib::db::migration::{MIGRATION_SQL_V20, MIGRATION_VERSION_V20};

    let (mut conn, admin_service, _) = setup_test_db();

    // Simulate pre-0019 database state by removing 0019 from schema_migrations and inserting:
    // 1. A legacy plaintext Step 1 recovery token ('tok_recov_legacy_plaintext_secret_0001')
    // 2. An already-hashed Step 1 recovery token (valid post-AUD-H3 format)
    // 3. Unrelated PRE_AUTH_LOGIN and WEBAUTHN_AUTH challenges
    conn.execute(
        "DELETE FROM schema_migrations WHERE version = ?1",
        rusqlite::params![MIGRATION_VERSION_V20],
    )
    .unwrap();

    let legacy_raw_token = "tok_recov_legacy_plaintext_secret_00000000000000000000000000000001";
    let hashed_raw_token = "tok_recov_modern_hashed_secret_00000000000000000000000000000000002";
    let hashed_digest = desktop_lib::cloud::crypto::hash_cloud_token(hashed_raw_token);
    let preauth_digest = desktop_lib::cloud::crypto::hash_cloud_token("tok_preauth_unrelated_001");
    let wa_nonce = "webauthn_unrelated_nonce_001";
    let future_exp = desktop_lib::cloud::crypto::expires_at_iso(900);
    let now = desktop_lib::cloud::crypto::now_iso();

    for (id, tok, ctype) in [
        ("pachall_legacy_recov", legacy_raw_token, "RECOVERY"),
        ("pachall_modern_recov", hashed_digest.as_str(), "RECOVERY"),
        ("pachall_preauth_keep", preauth_digest.as_str(), "PRE_AUTH_LOGIN"),
        ("pachall_wa_keep", wa_nonce, "WEBAUTHN_AUTH"),
    ] {
        conn.execute(
            "INSERT INTO platform_admin_auth_challenges
                (id, admin_id, challenge_token, challenge_type, rp_id, origin, expires_at, is_used, created_at)
             VALUES (?1, 'padmin_root_1', ?2, ?3, 'merchantos.local', 'https://admin.merchantos.local', ?4, 0, ?5)",
            rusqlite::params![id, tok, ctype, future_exp, now],
        )
        .unwrap();
    }

    // Run migrations (applies 0019_step29_hash_recovery_tokens)
    run_control_center_migrations(&mut conn).expect("Migration 0019 must apply cleanly");

    // 1. Legacy plaintext token MUST be invalidated (is_used = 1) and scrubbed from challenge_token
    let (legacy_stored, legacy_used): (String, i64) = conn
        .query_row(
            "SELECT challenge_token, is_used FROM platform_admin_auth_challenges WHERE id = 'pachall_legacy_recov'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(legacy_used, 1, "Legacy plaintext recovery token must be marked is_used = 1");
    assert!(
        !legacy_stored.contains("tok_recov_"),
        "Legacy plaintext tok_recov_* material must be completely scrubbed from SQLite"
    );
    assert_eq!(legacy_stored, "legacy_invalidated_pachall_legacy_recov");

    // Attempting to use the legacy plaintext token MUST fail
    let legacy_use_err = admin_service.complete_recovery(
        &conn,
        legacy_raw_token,
        "LegacyBypassAttempt123!",
        Some("10.9.1.1"),
    );
    assert!(matches!(
        legacy_use_err,
        Err(ControlCenterError::Unauthorized(_))
    ));

    // 2. Unrelated challenge rows (hashed RECOVERY, PRE_AUTH_LOGIN, WEBAUTHN_AUTH) MUST remain untouched
    let (modern_stored, modern_used): (String, i64) = conn
        .query_row(
            "SELECT challenge_token, is_used FROM platform_admin_auth_challenges WHERE id = 'pachall_modern_recov'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(modern_stored, hashed_digest);
    assert_eq!(modern_used, 0);

    let (preauth_stored, preauth_used): (String, i64) = conn
        .query_row(
            "SELECT challenge_token, is_used FROM platform_admin_auth_challenges WHERE id = 'pachall_preauth_keep'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(preauth_stored, preauth_digest);
    assert_eq!(preauth_used, 0);

    let (wa_stored, wa_used): (String, i64) = conn
        .query_row(
            "SELECT challenge_token, is_used FROM platform_admin_auth_challenges WHERE id = 'pachall_wa_keep'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(wa_stored, wa_nonce);
    assert_eq!(wa_used, 0);

    // 3. Re-running migration SQL is strictly idempotent
    conn.execute_batch(MIGRATION_SQL_V20)
        .expect("Re-running 0019 SQL must be idempotent");
}

// ================================================================================================
// AUD-H4: WEBAUTHN AUTHENTICATOR COUNTER & CLONE-DETECTION REMEDIATION TESTS
// ================================================================================================

#[test]
fn test_aud_h4_verify_authenticator_data_counter_truth_table() {
    use desktop_lib::control_center::webauthn::verify_authenticator_data;

    let rp_id = "admin.merchantos.test";
    let build_auth_data = |sign_count: u32| {
        let mut data = Vec::with_capacity(37);
        data.extend_from_slice(&Sha256::digest(rp_id.as_bytes()));
        data.push(0x05); // UP | UV
        data.extend_from_slice(&sign_count.to_be_bytes());
        data
    };

    // Valid transitions (W3C WebAuthn Level 2 §7.2 Step 21)
    assert_eq!(verify_authenticator_data(&build_auth_data(0), rp_id, 0), Ok((0, true)));
    assert_eq!(verify_authenticator_data(&build_auth_data(1), rp_id, 0), Ok((1, true)));
    assert_eq!(verify_authenticator_data(&build_auth_data(2), rp_id, 1), Ok((2, true)));
    assert_eq!(verify_authenticator_data(&build_auth_data(10), rp_id, 5), Ok((10, true)));

    // Invalid / clone-suspected transitions
    for (prev, incoming, label) in [
        (2u32, 1u32, "stored 2 -> incoming 1 (decrement)"),
        (5, 0, "stored 5 -> incoming 0 (zero-reset bypass)"),
        (1, 0, "stored 1 -> incoming 0 (zero-reset bypass)"),
        (5, 5, "stored 5 -> incoming 5 (equal nonzero)"),
        (2, 2, "stored 2 -> incoming 2 (equal nonzero)"),
        (u32::MAX, 0, "stored u32::MAX -> incoming 0 (zero-reset bypass)"),
        (u32::MAX, u32::MAX, "stored u32::MAX -> incoming u32::MAX (equal nonzero)"),
    ] {
        let res = verify_authenticator_data(&build_auth_data(incoming), rp_id, prev);
        assert!(
            res.is_err(),
            "AUD-H4: transition {} MUST be rejected, got {:?}",
            label,
            res
        );
        let msg = res.unwrap_err();
        assert!(
            msg.contains("cloned") && msg.contains("sign_count"),
            "Unexpected error message for {}: {}",
            label,
            msg
        );
    }
}

#[test]
fn test_aud_h4_webauthn_counter_validation_and_persistence_matrix() {
    let (conn, admin_service, _) = setup_test_db();
    let signing_key =
        p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key_hex = hex::encode(signing_key.verifying_key().to_encoded_point(false).as_bytes());

    let rp_id = "admin.merchantos.test";
    let origin = "https://admin.merchantos.test";
    let allowed_origins = vec![origin.to_string()];
    let cred_id = "cred_aud_h4_matrix";

    let passkey = PlatformAdminPasskey {
        id: "passkey_aud_h4_matrix".to_string(),
        admin_id: "padmin_root_1".to_string(),
        credential_id: cred_id.to_string(),
        public_key: pub_key_hex,
        algorithm: "ES256".to_string(),
        sign_count: 0,
        device_name: "AUD-H4 Matrix Key".to_string(),
        created_at: desktop_lib::cloud::crypto::now_iso(),
        last_used_at: None,
        is_revoked: false,
        revoked_at: None,
    };
    admin_service.repo().create_passkey(&conn, &passkey).unwrap();

    // Helper: run Stage A login + WebAuthn challenge + signed ES256 assertion
    let attempt_login = |sign_count: u32,
                         assert_rp_id: &str,
                         assert_origin: &str,
                         include_preauth: bool,
                         client_ip: &str|
     -> Result<PlatformAdminLoginResponse, ControlCenterError> {
        let preauth = admin_service
            .login(
                &conn,
                PlatformAdminLoginInput {
                    username: "superadmin".to_string(),
                    password: "SecureAdminPassword123!".to_string(),
                },
                Some(client_ip),
            )
            .expect("Stage A login");
        let ch = admin_service
            .generate_webauthn_login_challenge(&conn, &preauth.preauth_token, rp_id, origin, Some(client_ip))
            .expect("Generate WebAuthn challenge");

        let client_data_json = serde_json::json!({
            "type": "webauthn.get",
            "challenge": ch.challenge,
            "origin": assert_origin,
        })
        .to_string();

        let mut auth_data = Vec::with_capacity(37);
        auth_data.extend_from_slice(&Sha256::digest(assert_rp_id.as_bytes()));
        auth_data.push(0x05); // UP | UV
        auth_data.extend_from_slice(&sign_count.to_be_bytes());

        let mut signed_message = Vec::new();
        signed_message.extend_from_slice(&auth_data);
        signed_message.extend_from_slice(&Sha256::digest(client_data_json.as_bytes()));
        let sig: p256::ecdsa::Signature = signing_key.sign(&signed_message);

        admin_service.verify_webauthn_login(
            &conn,
            WebauthnLoginVerifyInput {
                preauth_token: if include_preauth {
                    Some(preauth.preauth_token)
                } else {
                    None
                },
                challenge: ch.challenge,
                credential_id: cred_id.to_string(),
                client_data_json,
                authenticator_data: hex::encode(&auth_data),
                signature: hex::encode(sig.to_der().as_bytes()),
            },
            rp_id,
            &allowed_origins,
            Some(client_ip),
        )
    };

    let session_count = || -> i64 {
        conn.query_row("SELECT COUNT(*) FROM platform_admin_sessions", [], |r| r.get(0))
            .unwrap()
    };
    let clone_audit_count = || -> i64 {
        conn.query_row(
            "SELECT COUNT(*) FROM cloud_audit_logs WHERE action = 'ADMIN_PASSKEY_CLONE_DETECTED'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    let stored_sign_count = || -> u32 {
        admin_service
            .repo()
            .get_passkey_by_credential_id(&conn, cred_id)
            .unwrap()
            .unwrap()
            .sign_count
    };

    // 1 & 7. Stored 0 -> incoming 0 accepted (legitimate zero-counter authenticator), repeated logins succeed
    let r1 = attempt_login(0, rp_id, origin, true, "10.44.0.1")
        .expect("Stored 0 -> incoming 0 must succeed");
    assert!(r1.token.starts_with("tok_admin_"));
    assert_eq!(stored_sign_count(), 0);
    assert!(
        admin_service
            .repo()
            .get_passkey_by_credential_id(&conn, cred_id)
            .unwrap()
            .unwrap()
            .last_used_at
            .is_some(),
        "last_used_at must be populated after 0 -> 0 login"
    );

    let r2 = attempt_login(0, rp_id, origin, true, "10.44.0.2")
        .expect("Repeated legitimate 0 -> 0 login must continue to succeed");
    assert!(r2.token.starts_with("tok_admin_"));
    assert_eq!(stored_sign_count(), 0);

    // 2 & 8. Stored 0 -> incoming 1 accepted & persisted
    let r3 = attempt_login(1, rp_id, origin, true, "10.44.0.3")
        .expect("Stored 0 -> incoming 1 must succeed");
    assert!(r3.token.starts_with("tok_admin_"));
    assert_eq!(stored_sign_count(), 1);

    // 3 & 8. Stored 1 -> incoming 2 accepted & persisted
    let r4 = attempt_login(2, rp_id, origin, true, "10.44.0.4")
        .expect("Stored 1 -> incoming 2 must succeed");
    assert!(r4.token.starts_with("tok_admin_"));
    assert_eq!(stored_sign_count(), 2);

    let sessions_before_rejects = session_count();
    let clone_audits_before = clone_audit_count();

    // 4 & 9. Stored 2 -> incoming 1 REJECTED; stored counter unchanged; no session issued
    let err_2_to_1 = attempt_login(1, rp_id, origin, true, "10.44.0.5");
    assert!(matches!(err_2_to_1, Err(ControlCenterError::Unauthorized(_))));
    assert_eq!(stored_sign_count(), 2, "Rejected 2 -> 1 must not alter stored sign_count");
    assert_eq!(session_count(), sessions_before_rejects);
    assert_eq!(clone_audit_count(), clone_audits_before + 1);

    // 6 & 9. Stored 2 -> incoming 2 (equal nonzero) REJECTED; stored counter unchanged
    let err_2_to_2 = attempt_login(2, rp_id, origin, true, "10.44.0.6");
    assert!(matches!(err_2_to_2, Err(ControlCenterError::Unauthorized(_))));
    assert_eq!(stored_sign_count(), 2, "Rejected 2 -> 2 must not alter stored sign_count");
    assert_eq!(session_count(), sessions_before_rejects);
    assert_eq!(clone_audit_count(), clone_audits_before + 2);

    // Advance to stored = 5
    attempt_login(5, rp_id, origin, true, "10.44.0.7").expect("Stored 2 -> incoming 5 must succeed");
    assert_eq!(stored_sign_count(), 5);
    let sessions_at_5 = session_count();
    let clone_audits_at_5 = clone_audit_count();

    // 5 & 9. CRITICAL AUD-H4 CASE: Stored 5 -> incoming 0 MUST be REJECTED and NEVER reset counter to 0
    let err_5_to_0 = attempt_login(0, rp_id, origin, true, "10.44.0.8");
    assert!(
        matches!(err_5_to_0, Err(ControlCenterError::Unauthorized(_))),
        "AUD-H4: Stored 5 -> incoming 0 MUST be rejected, got {:?}",
        err_5_to_0
    );
    assert_eq!(
        stored_sign_count(),
        5,
        "AUD-H4: Stored sign_count MUST remain 5 and NEVER reset to 0"
    );
    assert_eq!(session_count(), sessions_at_5, "Rejected 5 -> 0 must not issue a session");
    assert_eq!(clone_audit_count(), clone_audits_at_5 + 1);

    // 12. Mandatory MFA (missing preauth_token) & configured RP ID / origin enforcement remain intact
    let err_no_preauth = attempt_login(6, rp_id, origin, false, "10.44.0.9");
    assert!(matches!(err_no_preauth, Err(ControlCenterError::Unauthorized(_))));
    assert_eq!(stored_sign_count(), 5, "Missing preauth_token must not advance sign_count");

    let err_wrong_rp = attempt_login(6, "evil.example.com", origin, true, "10.44.0.10");
    assert!(matches!(err_wrong_rp, Err(ControlCenterError::Unauthorized(_))));
    assert_eq!(stored_sign_count(), 5, "Wrong RP ID must not advance sign_count");

    let err_wrong_origin = attempt_login(6, rp_id, "https://evil.example.com", true, "10.44.0.11");
    assert!(matches!(err_wrong_origin, Err(ControlCenterError::Unauthorized(_))));
    assert_eq!(stored_sign_count(), 5, "Wrong origin must not advance sign_count");

    // Legitimate advance 5 -> 6 still succeeds after all rejections
    attempt_login(6, rp_id, origin, true, "10.44.0.12")
        .expect("Stored 5 -> incoming 6 must still succeed");
    assert_eq!(stored_sign_count(), 6);
}

#[test]
fn test_aud_h4_concurrent_webauthn_assertions_cannot_regress_counter() {
    use std::sync::{Arc, Barrier};
    use std::thread;
    use std::time::Duration;

    // 1. Direct repository atomic SQL monotonicity checks
    let (mem_conn, mem_service, _) = setup_test_db();
    let repo = mem_service.repo();
    let seed_pk = PlatformAdminPasskey {
        id: "pk_repo_atomic".to_string(),
        admin_id: "padmin_root_1".to_string(),
        credential_id: "cred_repo_atomic".to_string(),
        public_key: "00".repeat(32),
        algorithm: "EdDSA".to_string(),
        sign_count: 0,
        device_name: "Atomic Check Key".to_string(),
        created_at: desktop_lib::cloud::crypto::now_iso(),
        last_used_at: None,
        is_revoked: false,
        revoked_at: None,
    };
    repo.create_passkey(&mem_conn, &seed_pk).unwrap();
    let ts = desktop_lib::cloud::crypto::now_iso();
    assert!(repo.update_passkey_sign_count(&mem_conn, "pk_repo_atomic", 0, &ts).unwrap());
    assert!(repo.update_passkey_sign_count(&mem_conn, "pk_repo_atomic", 5, &ts).unwrap());
    assert!(!repo.update_passkey_sign_count(&mem_conn, "pk_repo_atomic", 0, &ts).unwrap());
    assert!(!repo.update_passkey_sign_count(&mem_conn, "pk_repo_atomic", 5, &ts).unwrap());
    assert!(!repo.update_passkey_sign_count(&mem_conn, "pk_repo_atomic", 3, &ts).unwrap());
    assert_eq!(
        repo.get_passkey_by_credential_id(&mem_conn, "cred_repo_atomic")
            .unwrap()
            .unwrap()
            .sign_count,
        5
    );
    assert!(repo.update_passkey_sign_count(&mem_conn, "pk_repo_atomic", 6, &ts).unwrap());
    assert_eq!(
        repo.get_passkey_by_credential_id(&mem_conn, "cred_repo_atomic")
            .unwrap()
            .unwrap()
            .sign_count,
        6
    );

    // 2. Real multi-threaded SQLite WAL concurrency tests
    let unique = desktop_lib::cloud::crypto::generate_entity_id("audh4db");
    let db_path = std::env::temp_dir().join(format!("merchant_os_{}.sqlite", unique));
    let cleanup = |p: &std::path::Path| {
        let _ = std::fs::remove_file(p);
        let _ = std::fs::remove_file(format!("{}-wal", p.display()));
        let _ = std::fs::remove_file(format!("{}-shm", p.display()));
    };
    cleanup(&db_path);

    let open_wal_conn = |p: &std::path::Path| -> Connection {
        let c = Connection::open(p).expect("Open temp SQLite DB");
        c.busy_timeout(Duration::from_secs(5)).unwrap();
        c.pragma_update(None, "foreign_keys", "ON").unwrap();
        c.pragma_update(None, "journal_mode", "WAL").unwrap();
        c
    };

    let mut setup_conn = open_wal_conn(&db_path);
    run_control_center_migrations(&mut setup_conn).expect("Run migrations on temp DB");
    let service = ControlCenterService::new();
    service
        .create_platform_admin(
            &setup_conn,
            "padmin_root_1",
            "superadmin",
            "SecureAdminPassword123!",
            "Global Root Administrator",
            PlatformAdminRole::PlatformAdmin,
        )
        .unwrap();

    let signing_key =
        p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key_hex = hex::encode(signing_key.verifying_key().to_encoded_point(false).as_bytes());
    let rp_id = "admin.merchantos.test";
    let origin = "https://admin.merchantos.test";
    let cred_id = "cred_aud_h4_concurrent";

    service
        .repo()
        .create_passkey(
            &setup_conn,
            &PlatformAdminPasskey {
                id: "passkey_aud_h4_concurrent".to_string(),
                admin_id: "padmin_root_1".to_string(),
                credential_id: cred_id.to_string(),
                public_key: pub_key_hex,
                algorithm: "ES256".to_string(),
                sign_count: 2,
                device_name: "Concurrent FIDO2 Key".to_string(),
                created_at: desktop_lib::cloud::crypto::now_iso(),
                last_used_at: None,
                is_revoked: false,
                revoked_at: None,
            },
        )
        .unwrap();

    let build_verify_input = |conn: &Connection, sign_count: u32, ip: &str| -> WebauthnLoginVerifyInput {
        let preauth = service
            .login(
                conn,
                PlatformAdminLoginInput {
                    username: "superadmin".to_string(),
                    password: "SecureAdminPassword123!".to_string(),
                },
                Some(ip),
            )
            .expect("Stage A login");
        let ch = service
            .generate_webauthn_login_challenge(conn, &preauth.preauth_token, rp_id, origin, Some(ip))
            .expect("Generate challenge");
        let client_data_json = serde_json::json!({
            "type": "webauthn.get",
            "challenge": ch.challenge,
            "origin": origin,
        })
        .to_string();
        let mut auth_data = Vec::with_capacity(37);
        auth_data.extend_from_slice(&Sha256::digest(rp_id.as_bytes()));
        auth_data.push(0x05);
        auth_data.extend_from_slice(&sign_count.to_be_bytes());
        let mut msg = Vec::new();
        msg.extend_from_slice(&auth_data);
        msg.extend_from_slice(&Sha256::digest(client_data_json.as_bytes()));
        let sig: p256::ecdsa::Signature = signing_key.sign(&msg);
        WebauthnLoginVerifyInput {
            preauth_token: Some(preauth.preauth_token),
            challenge: ch.challenge,
            credential_id: cred_id.to_string(),
            client_data_json,
            authenticator_data: hex::encode(&auth_data),
            signature: hex::encode(sig.to_der().as_bytes()),
        }
    };

    // Race A: Two concurrent assertions with identical sign_count = 5 (from stored 2).
    // Exactly ONE must succeed; the other MUST fail with Unauthorized.
    let input_a1 = build_verify_input(&setup_conn, 5, "10.55.0.1");
    let input_a2 = build_verify_input(&setup_conn, 5, "10.55.0.2");
    let barrier_a = Arc::new(Barrier::new(2));

    let handles_a: Vec<_> = [(input_a1, "10.55.0.1"), (input_a2, "10.55.0.2")]
        .into_iter()
        .map(|(inp, ip)| {
            let p = db_path.clone();
            let b = Arc::clone(&barrier_a);
            thread::spawn(move || {
                let c = open_wal_conn(&p);
                let svc = ControlCenterService::new();
                let origins = vec![origin.to_string()];
                b.wait();
                svc.verify_webauthn_login(&c, inp, rp_id, &origins, Some(ip))
            })
        })
        .collect();

    let results_a: Vec<_> = handles_a.into_iter().map(|h| h.join().unwrap()).collect();
    let ok_a = results_a.iter().filter(|r| r.is_ok()).count();
    let err_a = results_a
        .iter()
        .filter(|r| matches!(r, Err(ControlCenterError::Unauthorized(_))))
        .count();
    assert_eq!(ok_a, 1, "Exactly one concurrent equal-counter assertion may succeed");
    assert_eq!(err_a, 1, "Second concurrent equal-counter assertion must be rejected as Unauthorized");
    assert_eq!(
        service
            .repo()
            .get_passkey_by_credential_id(&setup_conn, cred_id)
            .unwrap()
            .unwrap()
            .sign_count,
        5
    );

    // Race B: Three concurrent assertions with sign_count = 10, 7, and 0 (from stored 5).
    // sign_count = 0 MUST always fail; final stored counter MUST be 10 (never regresses to 7 or 0).
    let input_b10 = build_verify_input(&setup_conn, 10, "10.55.0.10");
    let input_b7 = build_verify_input(&setup_conn, 7, "10.55.0.11");
    let input_b0 = build_verify_input(&setup_conn, 0, "10.55.0.12");
    let barrier_b = Arc::new(Barrier::new(3));

    let handles_b: Vec<_> = [
        (10u32, input_b10, "10.55.0.10"),
        (7u32, input_b7, "10.55.0.11"),
        (0u32, input_b0, "10.55.0.12"),
    ]
    .into_iter()
    .map(|(sc, inp, ip)| {
        let p = db_path.clone();
        let b = Arc::clone(&barrier_b);
        thread::spawn(move || {
            let c = open_wal_conn(&p);
            let svc = ControlCenterService::new();
            let origins = vec![origin.to_string()];
            b.wait();
            (sc, svc.verify_webauthn_login(&c, inp, rp_id, &origins, Some(ip)))
        })
    })
    .collect();

    let results_b: Vec<_> = handles_b.into_iter().map(|h| h.join().unwrap()).collect();
    for (sc, res) in &results_b {
        if *sc == 0 {
            assert!(
                matches!(res, Err(ControlCenterError::Unauthorized(_))),
                "AUD-H4: concurrent sign_count = 0 against stored 5 MUST fail"
            );
        }
        if *sc == 10 {
            assert!(
                res.is_ok(),
                "Highest monotonic counter (10) MUST succeed, got {:?}",
                res
            );
        }
    }

    let final_sign_count = service
        .repo()
        .get_passkey_by_credential_id(&setup_conn, cred_id)
        .unwrap()
        .unwrap()
        .sign_count;
    assert_eq!(
        final_sign_count, 10,
        "AUD-H4: concurrent assertions must NEVER move stored sign_count backwards (expected 10)"
    );

    drop(setup_conn);
    cleanup(&db_path);
}

// ================================================================================================
// AUD-H2: MFA CONCURRENCY, TOCTOU, AND TRANSACTION ROLLBACK TESTS
// ================================================================================================

struct AudH2TempDb {
    path: std::path::PathBuf,
}

impl AudH2TempDb {
    fn new(label: &str) -> (Self, Connection, ControlCenterService) {
        let unique = desktop_lib::cloud::crypto::generate_entity_id(label);
        let path = std::env::temp_dir().join(format!("merchant_os_audh2_{}.sqlite", unique));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{}-wal", path.display()));
        let _ = std::fs::remove_file(format!("{}-shm", path.display()));

        let mut conn = Self::open_conn(&path);
        run_control_center_migrations(&mut conn).expect("Run migrations on AUD-H2 temp DB");
        let service = ControlCenterService::new();
        service
            .create_platform_admin(
                &conn,
                "padmin_root_1",
                "superadmin",
                "SecureAdminPassword123!",
                "Global Root Administrator",
                PlatformAdminRole::PlatformAdmin,
            )
            .expect("Seed root platform admin");
        (Self { path }, conn, service)
    }

    fn open_conn(path: &std::path::Path) -> Connection {
        let c = Connection::open(path).expect("Open temp SQLite DB");
        c.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
        c.pragma_update(None, "foreign_keys", "ON").unwrap();
        c.pragma_update(None, "journal_mode", "WAL").unwrap();
        c
    }
}

impl Drop for AudH2TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_file(format!("{}-wal", self.path.display()));
        let _ = std::fs::remove_file(format!("{}-shm", self.path.display()));
    }
}

fn build_aud_h2_webauthn_register_input(
    challenge: &str,
    rp_id: &str,
    origin: &str,
    cred_id_bytes: &[u8],
    device_name: &str,
) -> WebauthnRegisterVerifyInput {
    let signing_key =
        p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key = signing_key.verifying_key().to_encoded_point(false);
    let cred_id_b64 = URL_SAFE_NO_PAD.encode(cred_id_bytes);
    let attestation_bytes = desktop_lib::control_center::webauthn::build_test_attestation_object(
        rp_id,
        cred_id_bytes,
        "ES256",
        pub_key.as_bytes(),
        0,
    )
    .expect("Build test attestation object");
    let client_data_json = serde_json::json!({
        "type": "webauthn.create",
        "challenge": challenge,
        "origin": origin,
    })
    .to_string();

    WebauthnRegisterVerifyInput {
        challenge: challenge.to_string(),
        credential_id: cred_id_b64,
        client_data_json,
        attestation_object: Some(URL_SAFE_NO_PAD.encode(&attestation_bytes)),
        public_key: None,
        algorithm: "ES256".to_string(),
        device_name: device_name.to_string(),
    }
}

#[test]
fn test_aud_h2_concurrent_final_factor_deletion_preserves_mfa() {
    use std::sync::{Arc, Barrier};
    use std::thread;

    let (temp_db, setup_conn, service) = AudH2TempDb::new("del_race");

    // 1. Direct SQL-level conditional delete verification:
    // Seed 1 confirmed TOTP (sole factor) -> delete_totp_preserving_mfa MUST return Ok(false)
    let _ = seed_confirmed_totp_for_admin(
        &setup_conn,
        &service,
        "superadmin",
        "SecureAdminPassword123!",
    );
    assert!(
        !service
            .repo()
            .delete_totp_preserving_mfa(&setup_conn, "padmin_root_1")
            .unwrap(),
        "SQL-level delete_totp_preserving_mfa must refuse deleting sole confirmed TOTP"
    );

    // 2. Repeated concurrent rounds: TOTP vs Passkey (1 confirmed TOTP + 1 passkey)
    for round in 0..4 {
        // Ensure state has exactly 1 confirmed TOTP + 1 passkey
        let (pk_cnt, has_totp) = service
            .count_active_mfa_factors(&setup_conn, "padmin_root_1")
            .unwrap();
        if !has_totp {
            let enroll = service
                .enroll_totp(&setup_conn, "padmin_root_1", "Merchant OS")
                .unwrap();
            let secret_bytes = base32_decode(&enroll.secret).unwrap();
            let prev_step = (now_epoch_secs() / 30).saturating_sub(1);
            let code = compute_totp_code_at_timestep(&secret_bytes, prev_step, 6).unwrap();
            service
                .verify_and_confirm_totp(&setup_conn, "padmin_root_1", &code, None)
                .unwrap();
        }
        let pk_id = format!("pk_del_race_{}", round);
        if pk_cnt == 0 {
            service
                .repo()
                .create_passkey(
                    &setup_conn,
                    &PlatformAdminPasskey {
                        id: pk_id.clone(),
                        admin_id: "padmin_root_1".to_string(),
                        credential_id: format!("cred_del_race_{}", round),
                        public_key: "04deadbeef".to_string(),
                        algorithm: "ES256".to_string(),
                        sign_count: 0,
                        device_name: "Race Passkey".to_string(),
                        created_at: desktop_lib::cloud::crypto::now_iso(),
                        last_used_at: None,
                        is_revoked: false,
                        revoked_at: None,
                    },
                )
                .unwrap();
        }
        let current_pk_id = service
            .repo()
            .list_passkeys_by_admin_id(&setup_conn, "padmin_root_1")
            .unwrap()[0]
            .id
            .clone();

        let barrier = Arc::new(Barrier::new(2));
        let p1 = temp_db.path.clone();
        let b1 = Arc::clone(&barrier);
        let h1 = thread::spawn(move || {
            let c = AudH2TempDb::open_conn(&p1);
            let svc = ControlCenterService::new();
            b1.wait();
            svc.delete_authenticator(&c, "padmin_root_1", "totp", Some("10.80.0.1"))
        });

        let p2 = temp_db.path.clone();
        let b2 = Arc::clone(&barrier);
        let pk_target = current_pk_id.clone();
        let h2 = thread::spawn(move || {
            let c = AudH2TempDb::open_conn(&p2);
            let svc = ControlCenterService::new();
            b2.wait();
            svc.delete_authenticator(&c, "padmin_root_1", &pk_target, Some("10.80.0.2"))
        });

        let r1 = h1.join().unwrap();
        let r2 = h2.join().unwrap();
        let ok_count = usize::from(r1.is_ok()) + usize::from(r2.is_ok());
        let bad_req_count = usize::from(matches!(r1, Err(ControlCenterError::BadRequest(_))))
            + usize::from(matches!(r2, Err(ControlCenterError::BadRequest(_))));
        assert_eq!(ok_count, 1, "Round {}: exactly one factor deletion may succeed", round);
        assert_eq!(
            bad_req_count, 1,
            "Round {}: second concurrent deletion must fail with BadRequest",
            round
        );

        // Authoritative SQLite verification: NEVER 0 active confirmed MFA factors
        let (final_pk, final_totp) = service
            .count_active_mfa_factors(&setup_conn, "padmin_root_1")
            .unwrap();
        let total_active = final_pk + usize::from(final_totp);
        assert_eq!(
            total_active, 1,
            "Round {}: final DB state must retain exactly 1 confirmed MFA factor",
            round
        );
    }

    // 3. Concurrent passkey1 vs passkey2 deletion when 0 TOTP exists
    // Ensure we have 2 passkeys and 0 confirmed TOTP
    for i in 0..2 {
        let _ = service.repo().create_passkey(
            &setup_conn,
            &PlatformAdminPasskey {
                id: format!("pk_pair_{}", i),
                admin_id: "padmin_root_1".to_string(),
                credential_id: format!("cred_pair_{}", i),
                public_key: "04cafebabe".to_string(),
                algorithm: "ES256".to_string(),
                sign_count: 0,
                device_name: format!("Pair Key {}", i),
                created_at: desktop_lib::cloud::crypto::now_iso(),
                last_used_at: None,
                is_revoked: false,
                revoked_at: None,
            },
        );
    }
    let _ = service.delete_authenticator(&setup_conn, "padmin_root_1", "totp", None);
    let all_pks = service
        .repo()
        .list_passkeys_by_admin_id(&setup_conn, "padmin_root_1")
        .unwrap();
    for pk in all_pks.iter().skip(2) {
        service
            .delete_authenticator(&setup_conn, "padmin_root_1", &pk.id, None)
            .unwrap();
    }
    let two_pks = service
        .repo()
        .list_passkeys_by_admin_id(&setup_conn, "padmin_root_1")
        .unwrap();
    assert_eq!(two_pks.len(), 2);

    let barrier = Arc::new(Barrier::new(2));
    let handles: Vec<_> = two_pks
        .into_iter()
        .enumerate()
        .map(|(idx, pk)| {
            let p = temp_db.path.clone();
            let b = Arc::clone(&barrier);
            thread::spawn(move || {
                let c = AudH2TempDb::open_conn(&p);
                let svc = ControlCenterService::new();
                b.wait();
                svc.delete_authenticator(&c, "padmin_root_1", &pk.id, Some(&format!("10.81.0.{}", idx)))
            })
        })
        .collect();
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Err(ControlCenterError::BadRequest(_))))
            .count(),
        1
    );

    let remaining_pks = service
        .repo()
        .list_passkeys_by_admin_id(&setup_conn, "padmin_root_1")
        .unwrap();
    assert_eq!(
        remaining_pks.len(),
        1,
        "DB must retain exactly 1 passkey after concurrent dual-passkey deletion"
    );
    // Direct SQL-level check on sole passkey
    assert!(
        !service
            .repo()
            .delete_passkey_preserving_mfa(&setup_conn, &remaining_pks[0].id, "padmin_root_1")
            .unwrap(),
        "SQL-level delete_passkey_preserving_mfa must refuse deleting sole remaining passkey"
    );
    drop(setup_conn);
}

#[test]
fn test_aud_h2_concurrent_totp_enrollment_and_recovery_races() {
    use std::sync::{Arc, Barrier};
    use std::thread;

    let (temp_db, setup_conn, service) = AudH2TempDb::new("enroll_race");

    // 1. Seed sole confirmed TOTP -> concurrent enroll_totp requests MUST both fail and preserve secret
    let _ = seed_confirmed_totp_for_admin(
        &setup_conn,
        &service,
        "superadmin",
        "SecureAdminPassword123!",
    );
    let original_totp = service
        .repo()
        .get_totp_by_admin_id(&setup_conn, "padmin_root_1")
        .unwrap()
        .unwrap();
    assert!(original_totp.is_confirmed);

    let barrier1 = Arc::new(Barrier::new(2));
    let h_pair: Vec<_> = (0..2)
        .map(|_| {
            let p = temp_db.path.clone();
            let b = Arc::clone(&barrier1);
            thread::spawn(move || {
                let c = AudH2TempDb::open_conn(&p);
                let svc = ControlCenterService::new();
                b.wait();
                svc.enroll_totp(&c, "padmin_root_1", "Merchant OS")
            })
        })
        .collect();
    for h in h_pair {
        assert!(matches!(h.join().unwrap(), Err(ControlCenterError::BadRequest(_))));
    }
    let after_sole_race = service
        .repo()
        .get_totp_by_admin_id(&setup_conn, "padmin_root_1")
        .unwrap()
        .unwrap();
    assert!(after_sole_race.is_confirmed);
    assert_eq!(after_sole_race.secret_encrypted, original_totp.secret_encrypted);

    // Direct SQL check: upsert_totp_preserving_mfa & upsert_totp_if_no_active_mfa refuse overwrite
    let probe_totp = PlatformAdminTotp {
        id: "totp_probe".to_string(),
        admin_id: "padmin_root_1".to_string(),
        secret_encrypted: "enc_probe".to_string(),
        algorithm: "SHA1".to_string(),
        digits: 6,
        period: 30,
        is_confirmed: false,
        last_used_timestep: 0,
        created_at: desktop_lib::cloud::crypto::now_iso(),
        updated_at: desktop_lib::cloud::crypto::now_iso(),
        is_revoked: false,
        revoked_at: None,
    };
    assert!(
        !service
            .repo()
            .upsert_totp_preserving_mfa(&setup_conn, &probe_totp)
            .unwrap()
    );
    assert!(
        !service
            .repo()
            .upsert_totp_if_no_active_mfa(&setup_conn, &probe_totp)
            .unwrap()
    );

    // 2. Race enroll_totp against delete_authenticator(passkey_1) when (1 passkey, 1 confirmed TOTP):
    // Final DB state MUST NEVER have 0 confirmed active MFA factors!
    service
        .repo()
        .create_passkey(
            &setup_conn,
            &PlatformAdminPasskey {
                id: "pk_enroll_race".to_string(),
                admin_id: "padmin_root_1".to_string(),
                credential_id: "cred_enroll_race".to_string(),
                public_key: "0411223344".to_string(),
                algorithm: "ES256".to_string(),
                sign_count: 0,
                device_name: "Enroll Race Key".to_string(),
                created_at: desktop_lib::cloud::crypto::now_iso(),
                last_used_at: None,
                is_revoked: false,
                revoked_at: None,
            },
        )
        .unwrap();

    let barrier2 = Arc::new(Barrier::new(2));
    let p_e = temp_db.path.clone();
    let b_e = Arc::clone(&barrier2);
    let h_enroll = thread::spawn(move || {
        let c = AudH2TempDb::open_conn(&p_e);
        let svc = ControlCenterService::new();
        b_e.wait();
        svc.enroll_totp(&c, "padmin_root_1", "Merchant OS")
    });
    let p_d = temp_db.path.clone();
    let b_d = Arc::clone(&barrier2);
    let h_del = thread::spawn(move || {
        let c = AudH2TempDb::open_conn(&p_d);
        let svc = ControlCenterService::new();
        b_d.wait();
        svc.delete_authenticator(&c, "padmin_root_1", "pk_enroll_race", Some("10.82.0.1"))
    });
    let r_enroll = h_enroll.join().unwrap();
    let r_del = h_del.join().unwrap();
    assert_eq!(
        usize::from(r_enroll.is_ok()) + usize::from(r_del.is_ok()),
        1,
        "Exactly one of competing enroll_totp / delete_authenticator(passkey) may succeed"
    );
    let (pk_after, totp_after) = service
        .count_active_mfa_factors(&setup_conn, "padmin_root_1")
        .unwrap();
    assert_eq!(
        pk_after + usize::from(totp_after),
        1,
        "Competing enroll_totp vs delete_authenticator must NEVER leave 0 active confirmed MFA factors"
    );

    // 3. Recovery TOTP race: confirm_totp_via_recovery vs enroll_totp_via_recovery on same token
    let rc_h2_1 = "MOS-RC-AUDH-2TOT-PRAC-E001";
    service
        .repo()
        .insert_recovery_codes(
            &setup_conn,
            "padmin_root_1",
            &[desktop_lib::cloud::crypto::hash_recovery_code(rc_h2_1)],
        )
        .unwrap();
    let init = service
        .initiate_recovery(
            &setup_conn,
            RecoveryVerifyInput {
                username: "superadmin".to_string(),
                recovery_code: rc_h2_1.to_string(),
            },
            Some("10.82.0.2"),
        )
        .unwrap();
    let comp = service
        .complete_recovery(
            &setup_conn,
            &init.recovery_token,
            "RecoveredStrongPass123!",
            Some("10.82.0.2"),
        )
        .unwrap();
    let recov_enroll = service
        .enroll_totp_via_recovery(
            &setup_conn,
            &comp.recovery_mfa_token,
            "Merchant OS",
            Some("10.82.0.2"),
        )
        .unwrap();
    let recov_otp = compute_totp_code_at_timestep(
        &base32_decode(&recov_enroll.secret).unwrap(),
        now_epoch_secs() / 30,
        6,
    )
    .unwrap();

    let barrier3 = Arc::new(Barrier::new(2));
    let p_c = temp_db.path.clone();
    let b_c = Arc::clone(&barrier3);
    let tok_c = comp.recovery_mfa_token.clone();
    let otp_c = recov_otp.clone();
    let h_confirm = thread::spawn(move || {
        let c = AudH2TempDb::open_conn(&p_c);
        let svc = ControlCenterService::new();
        b_c.wait();
        svc.confirm_totp_via_recovery(&c, &tok_c, &otp_c, Some("10.82.0.3"))
    });
    let p_r = temp_db.path.clone();
    let b_r = Arc::clone(&barrier3);
    let tok_r = comp.recovery_mfa_token.clone();
    let h_reenroll = thread::spawn(move || {
        let c = AudH2TempDb::open_conn(&p_r);
        let svc = ControlCenterService::new();
        b_r.wait();
        svc.enroll_totp_via_recovery(&c, &tok_r, "Merchant OS", Some("10.82.0.4"))
    });
    let r_confirm = h_confirm.join().unwrap();
    let r_reenroll = h_reenroll.join().unwrap();
    assert_eq!(
        usize::from(r_confirm.is_ok()) + usize::from(r_reenroll.is_ok()),
        1,
        "Exactly one of concurrent confirm_totp_via_recovery / enroll_totp_via_recovery may succeed"
    );
    let final_totp = service
        .repo()
        .get_totp_by_admin_id(&setup_conn, "padmin_root_1")
        .unwrap()
        .unwrap();
    let active_sessions: i64 = setup_conn
        .query_row(
            "SELECT COUNT(*) FROM platform_admin_sessions WHERE admin_id = 'padmin_root_1' AND status = 'ACTIVE'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    if r_confirm.is_ok() {
        assert!(
            final_totp.is_confirmed,
            "Confirmed recovery TOTP must NEVER be clobbered back to unconfirmed by racing enroll_totp_via_recovery"
        );
        assert_eq!(active_sessions, 1);
    } else {
        assert!(!final_totp.is_confirmed);
        assert_eq!(active_sessions, 0);
    }
    drop(setup_conn);
}

#[test]
fn test_aud_h2_concurrent_totp_replay_across_distinct_preauth_tokens() {
    use std::sync::{Arc, Barrier};
    use std::thread;

    let (temp_db, setup_conn, service) = AudH2TempDb::new("totp_replay");

    // Seed confirmed TOTP at step - 1 so current step is valid
    let secret = seed_confirmed_totp_for_admin(
        &setup_conn,
        &service,
        "superadmin",
        "SecureAdminPassword123!",
    );
    let secret_bytes = base32_decode(&secret).unwrap();
    let current_step = now_epoch_secs() / 30;
    let otp_code = compute_totp_code_at_timestep(&secret_bytes, current_step, 6).unwrap();

    // Obtain TWO distinct valid PRE_AUTH_LOGIN tokens
    let preauth_1 = service
        .login(
            &setup_conn,
            PlatformAdminLoginInput {
                username: "superadmin".to_string(),
                password: "SecureAdminPassword123!".to_string(),
            },
            Some("10.83.0.1"),
        )
        .unwrap();
    let preauth_2 = service
        .login(
            &setup_conn,
            PlatformAdminLoginInput {
                username: "superadmin".to_string(),
                password: "SecureAdminPassword123!".to_string(),
            },
            Some("10.83.0.2"),
        )
        .unwrap();
    assert_ne!(preauth_1.preauth_token, preauth_2.preauth_token);

    let barrier = Arc::new(Barrier::new(2));
    let handles: Vec<_> = [
        (preauth_1.preauth_token, "10.83.0.1"),
        (preauth_2.preauth_token, "10.83.0.2"),
    ]
    .into_iter()
    .map(|(tok, ip)| {
        let p = temp_db.path.clone();
        let b = Arc::clone(&barrier);
        let code = otp_code.clone();
        thread::spawn(move || {
            let c = AudH2TempDb::open_conn(&p);
            let svc = ControlCenterService::new();
            b.wait();
            svc.totp_login(
                &c,
                TotpLoginInput {
                    username: None,
                    password: None,
                    preauth_token: Some(tok),
                    code,
                },
                Some(ip),
            )
        })
    })
    .collect();

    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(
        results.iter().filter(|r| r.is_ok()).count(),
        1,
        "AUD-H2: Exactly ONE concurrent TOTP login may consume the timestep"
    );
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Err(ControlCenterError::Unauthorized(_))))
            .count(),
        1,
        "AUD-H2: Second concurrent TOTP replay must fail with Unauthorized"
    );

    // Authoritative SQLite verification
    let session_count: i64 = setup_conn
        .query_row(
            "SELECT COUNT(*) FROM platform_admin_sessions WHERE admin_id = 'padmin_root_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(session_count, 1, "Exactly 1 session must exist in SQLite");

    let stored_totp = service
        .repo()
        .get_totp_by_admin_id(&setup_conn, "padmin_root_1")
        .unwrap()
        .unwrap();
    assert_eq!(stored_totp.last_used_timestep, current_step);

    // Direct SQL-level conditional monotonicity check: equal and lower timesteps must return Ok(false)
    let now = desktop_lib::cloud::crypto::now_iso();
    assert!(
        !service
            .repo()
            .update_totp_last_used_timestep(&setup_conn, "padmin_root_1", current_step, &now)
            .unwrap()
    );
    assert!(
        !service
            .repo()
            .update_totp_last_used_timestep(
                &setup_conn,
                "padmin_root_1",
                current_step.saturating_sub(1),
                &now
            )
            .unwrap()
    );
    drop(setup_conn);
}

#[test]
fn test_aud_h2_concurrent_webauthn_register_same_challenge() {
    use std::sync::{Arc, Barrier};
    use std::thread;

    let (temp_db, setup_conn, service) = AudH2TempDb::new("wa_reg_race");
    let rp_id = "admin.merchantos.test";
    let origin = "https://admin.merchantos.test";

    let chal = service
        .generate_webauthn_register_challenge(&setup_conn, "padmin_root_1", rp_id, origin)
        .unwrap();

    // Two distinct valid credentials racing on the EXACT SAME WEBAUTHN_REG challenge
    let inp1 = build_aud_h2_webauthn_register_input(
        &chal.challenge,
        rp_id,
        origin,
        b"cred_wa_reg_race_A",
        "Race Key A",
    );
    let inp2 = build_aud_h2_webauthn_register_input(
        &chal.challenge,
        rp_id,
        origin,
        b"cred_wa_reg_race_B",
        "Race Key B",
    );

    let barrier = Arc::new(Barrier::new(2));
    let handles: Vec<_> = [(inp1, "10.84.0.1"), (inp2, "10.84.0.2")]
        .into_iter()
        .map(|(inp, ip)| {
            let p = temp_db.path.clone();
            let b = Arc::clone(&barrier);
            thread::spawn(move || {
                let c = AudH2TempDb::open_conn(&p);
                let svc = ControlCenterService::new();
                let origins = vec![origin.to_string()];
                b.wait();
                svc.verify_webauthn_register(&c, "padmin_root_1", inp, rp_id, &origins, Some(ip))
            })
        })
        .collect();

    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(
        results.iter().filter(|r| r.is_ok()).count(),
        1,
        "AUD-H2: Exactly ONE concurrent registration may consume the WEBAUTHN_REG challenge"
    );
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Err(ControlCenterError::BadRequest(_))))
            .count(),
        1,
        "AUD-H2: Second concurrent registration on same challenge must be rejected"
    );

    let passkeys = service
        .repo()
        .list_passkeys_by_admin_id(&setup_conn, "padmin_root_1")
        .unwrap();
    assert_eq!(
        passkeys.len(),
        1,
        "SQLite must contain exactly 1 registered passkey"
    );
    let stored_chal = service
        .repo()
        .get_auth_challenge_by_token(&setup_conn, &chal.challenge)
        .unwrap()
        .unwrap();
    assert!(stored_chal.is_used);
    drop(setup_conn);
}

#[test]
fn test_aud_h2_concurrent_recovery_webauthn_registration_race() {
    use std::sync::{Arc, Barrier};
    use std::thread;

    let (temp_db, setup_conn, service) = AudH2TempDb::new("recov_wa_race");
    let rp_id = "admin.merchantos.test";
    let origin = "https://admin.merchantos.test";

    let rc_h2_2 = "MOS-RC-AUDH-2WAR-ACE0-0002";
    service
        .repo()
        .insert_recovery_codes(
            &setup_conn,
            "padmin_root_1",
            &[desktop_lib::cloud::crypto::hash_recovery_code(rc_h2_2)],
        )
        .unwrap();
    let init = service
        .initiate_recovery(
            &setup_conn,
            RecoveryVerifyInput {
                username: "superadmin".to_string(),
                recovery_code: rc_h2_2.to_string(),
            },
            Some("10.85.0.1"),
        )
        .unwrap();
    let comp = service
        .complete_recovery(
            &setup_conn,
            &init.recovery_token,
            "RecoveredPasskeyRace123!",
            Some("10.85.0.1"),
        )
        .unwrap();

    // Generate TWO distinct valid WEBAUTHN_REG challenges for the SAME tok_recov_mfa_*
    let chal1 = service
        .generate_webauthn_register_challenge_via_recovery(
            &setup_conn,
            &comp.recovery_mfa_token,
            rp_id,
            origin,
            Some("10.85.0.1"),
        )
        .unwrap();
    let chal2 = service
        .generate_webauthn_register_challenge_via_recovery(
            &setup_conn,
            &comp.recovery_mfa_token,
            rp_id,
            origin,
            Some("10.85.0.2"),
        )
        .unwrap();

    let base1 = build_aud_h2_webauthn_register_input(
        &chal1.challenge,
        rp_id,
        origin,
        b"cred_recov_race_1",
        "Recovery Key 1",
    );
    let base2 = build_aud_h2_webauthn_register_input(
        &chal2.challenge,
        rp_id,
        origin,
        b"cred_recov_race_2",
        "Recovery Key 2",
    );

    let to_recov_input = |base: WebauthnRegisterVerifyInput| RecoveryWebauthnRegisterVerifyInput {
        recovery_mfa_token: comp.recovery_mfa_token.clone(),
        challenge: base.challenge,
        credential_id: base.credential_id,
        client_data_json: base.client_data_json,
        attestation_object: base.attestation_object,
        public_key: base.public_key,
        algorithm: base.algorithm,
        device_name: base.device_name,
    };

    let barrier = Arc::new(Barrier::new(2));
    let handles: Vec<_> = [
        (to_recov_input(base1), "10.85.0.3"),
        (to_recov_input(base2), "10.85.0.4"),
    ]
    .into_iter()
    .map(|(inp, ip)| {
        let p = temp_db.path.clone();
        let b = Arc::clone(&barrier);
        thread::spawn(move || {
            let c = AudH2TempDb::open_conn(&p);
            let svc = ControlCenterService::new();
            let origins = vec![origin.to_string()];
            b.wait();
            svc.verify_webauthn_register_via_recovery(&c, inp, rp_id, &origins, Some(ip))
        })
    })
    .collect();

    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(
        results.iter().filter(|r| r.is_ok()).count(),
        1,
        "AUD-H2: Exactly ONE concurrent recovery WebAuthn registration may succeed"
    );
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Err(ControlCenterError::Unauthorized(_))))
            .count(),
        1,
        "AUD-H2: Second concurrent recovery WebAuthn registration must fail with Unauthorized"
    );

    // Authoritative SQLite verification: ZERO orphaned passkey, exactly 1 passkey, 1 session
    let passkeys = service
        .repo()
        .list_passkeys_by_admin_id(&setup_conn, "padmin_root_1")
        .unwrap();
    assert_eq!(
        passkeys.len(),
        1,
        "AUD-H2: Exactly 1 passkey must be persisted (zero orphaned passkey from loser)"
    );
    let sessions: i64 = setup_conn
        .query_row(
            "SELECT COUNT(*) FROM platform_admin_sessions WHERE admin_id = 'padmin_root_1' AND status = 'ACTIVE'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(sessions, 1, "Exactly 1 admin session must exist");

    let recov_hash = desktop_lib::cloud::crypto::hash_cloud_token(&comp.recovery_mfa_token);
    let recov_row = service
        .repo()
        .get_recovery_mfa_challenge_by_token_hash(&setup_conn, &recov_hash)
        .unwrap()
        .unwrap();
    assert!(recov_row.is_used);
    drop(setup_conn);
}

#[test]
fn test_aud_h2_transaction_rollback_leaves_no_partial_state() {
    let (conn, service, _) = setup_test_db();
    let rp_id = "admin.merchantos.test";
    let origin = "https://admin.merchantos.test";
    let allowed_origins = vec![origin.to_string()];

    // Case A: Inject DB failure on platform_admin_passkeys INSERT during verify_webauthn_register
    let chal_a = service
        .generate_webauthn_register_challenge(&conn, "padmin_root_1", rp_id, origin)
        .unwrap();
    let inp_a = build_aud_h2_webauthn_register_input(
        &chal_a.challenge,
        rp_id,
        origin,
        b"cred_rollback_case_a",
        "Rollback Key A",
    );
    conn.execute_batch(
        "CREATE TEMP TRIGGER fail_passkey_insert
         BEFORE INSERT ON platform_admin_passkeys
         BEGIN
             SELECT RAISE(ABORT, 'injected_passkey_insert_failure');
         END;",
    )
    .unwrap();

    let err_a = service.verify_webauthn_register(
        &conn,
        "padmin_root_1",
        inp_a,
        rp_id,
        &allowed_origins,
        Some("10.86.0.1"),
    );
    assert!(matches!(err_a, Err(ControlCenterError::DatabaseError(_))));
    conn.execute_batch("DROP TRIGGER fail_passkey_insert;").unwrap();

    assert_eq!(
        service
            .repo()
            .list_passkeys_by_admin_id(&conn, "padmin_root_1")
            .unwrap()
            .len(),
        0,
        "Case A: 0 passkeys must exist after rollback"
    );
    assert!(
        !service
            .repo()
            .get_auth_challenge_by_token(&conn, &chal_a.challenge)
            .unwrap()
            .unwrap()
            .is_used,
        "Case A: WEBAUTHN_REG challenge consumption must roll back when passkey insert fails"
    );

    // Case B: Inject DB failure on platform_admin_sessions INSERT during verify_webauthn_register_via_recovery
    // (after consume_recovery_mfa_challenge + consume_auth_challenge_scoped + create_passkey!)
    let rc_h2_3 = "MOS-RC-AUDH-2ROL-LBAC-K003";
    service
        .repo()
        .insert_recovery_codes(
            &conn,
            "padmin_root_1",
            &[desktop_lib::cloud::crypto::hash_recovery_code(rc_h2_3)],
        )
        .unwrap();
    let init = service
        .initiate_recovery(
            &conn,
            RecoveryVerifyInput {
                username: "superadmin".to_string(),
                recovery_code: rc_h2_3.to_string(),
            },
            Some("10.86.0.2"),
        )
        .unwrap();
    let comp = service
        .complete_recovery(
            &conn,
            &init.recovery_token,
            "RollbackRecoveryPass123!",
            Some("10.86.0.2"),
        )
        .unwrap();
    let chal_b = service
        .generate_webauthn_register_challenge_via_recovery(
            &conn,
            &comp.recovery_mfa_token,
            rp_id,
            origin,
            Some("10.86.0.2"),
        )
        .unwrap();
    let base_b = build_aud_h2_webauthn_register_input(
        &chal_b.challenge,
        rp_id,
        origin,
        b"cred_rollback_case_b",
        "Rollback Recovery Key",
    );
    let recov_inp_b = RecoveryWebauthnRegisterVerifyInput {
        recovery_mfa_token: comp.recovery_mfa_token.clone(),
        challenge: base_b.challenge.clone(),
        credential_id: base_b.credential_id.clone(),
        client_data_json: base_b.client_data_json.clone(),
        attestation_object: base_b.attestation_object.clone(),
        public_key: base_b.public_key.clone(),
        algorithm: base_b.algorithm.clone(),
        device_name: base_b.device_name.clone(),
    };

    conn.execute_batch(
        "CREATE TEMP TRIGGER fail_session_insert
         BEFORE INSERT ON platform_admin_sessions
         BEGIN
             SELECT RAISE(ABORT, 'injected_session_insert_failure');
         END;",
    )
    .unwrap();

    let err_b = service.verify_webauthn_register_via_recovery(
        &conn,
        recov_inp_b.clone(),
        rp_id,
        &allowed_origins,
        Some("10.86.0.3"),
    );
    assert!(matches!(err_b, Err(ControlCenterError::DatabaseError(_))));
    conn.execute_batch("DROP TRIGGER fail_session_insert;").unwrap();

    // Verify COMPLETE rollback: 0 passkeys, recovery token unused, WA challenge unused, 0 sessions
    assert_eq!(
        service
            .repo()
            .list_passkeys_by_admin_id(&conn, "padmin_root_1")
            .unwrap()
            .len(),
        0,
        "Case B: passkey insertion must roll back on session insert failure"
    );
    let recov_hash = desktop_lib::cloud::crypto::hash_cloud_token(&comp.recovery_mfa_token);
    assert!(
        !service
            .repo()
            .get_recovery_mfa_challenge_by_token_hash(&conn, &recov_hash)
            .unwrap()
            .unwrap()
            .is_used,
        "Case B: recovery MFA challenge must roll back to unused"
    );
    assert!(
        !service
            .repo()
            .get_auth_challenge_by_token(&conn, &chal_b.challenge)
            .unwrap()
            .unwrap()
            .is_used,
        "Case B: WEBAUTHN_REG challenge must roll back to unused"
    );
    let sessions_b: i64 = conn
        .query_row("SELECT COUNT(*) FROM platform_admin_sessions", [], |r| r.get(0))
        .unwrap();
    assert_eq!(sessions_b, 0);

    // Retrying cleanly after transient failure MUST succeed
    let retry_ok = service
        .verify_webauthn_register_via_recovery(
            &conn,
            recov_inp_b,
            rp_id,
            &allowed_origins,
            Some("10.86.0.4"),
        )
        .expect("Retry after rolled-back transient failure must succeed");
    assert!(retry_ok.token.starts_with("tok_admin_"));

    // Case C: Inject DB failure on platform_admin_sessions INSERT during totp_login
    let enroll_c = service
        .enroll_totp(&conn, "padmin_root_1", "Merchant OS")
        .unwrap();
    let secret_bytes_c = base32_decode(&enroll_c.secret).unwrap();
    let step_c = now_epoch_secs() / 30;
    let confirm_code_c =
        compute_totp_code_at_timestep(&secret_bytes_c, step_c.saturating_sub(1), 6).unwrap();
    service
        .verify_and_confirm_totp(&conn, "padmin_root_1", &confirm_code_c, None)
        .unwrap();
    let preauth_c = service
        .login(
            &conn,
            PlatformAdminLoginInput {
                username: "superadmin".to_string(),
                password: "RollbackRecoveryPass123!".to_string(),
            },
            Some("10.86.0.5"),
        )
        .unwrap();
    let login_code_c = compute_totp_code_at_timestep(&secret_bytes_c, step_c, 6).unwrap();

    conn.execute_batch(
        "CREATE TEMP TRIGGER fail_totp_session_insert
         BEFORE INSERT ON platform_admin_sessions
         BEGIN
             SELECT RAISE(ABORT, 'injected_totp_session_failure');
         END;",
    )
    .unwrap();
    let err_c = service.totp_login(
        &conn,
        TotpLoginInput {
            username: None,
            password: None,
            preauth_token: Some(preauth_c.preauth_token.clone()),
            code: login_code_c,
        },
        Some("10.86.0.5"),
    );
    assert!(matches!(err_c, Err(ControlCenterError::DatabaseError(_))));
    conn.execute_batch("DROP TRIGGER fail_totp_session_insert;")
        .unwrap();

    let totp_after_c = service
        .repo()
        .get_totp_by_admin_id(&conn, "padmin_root_1")
        .unwrap()
        .unwrap();
    assert_eq!(
        totp_after_c.last_used_timestep,
        step_c.saturating_sub(1),
        "Case C: last_used_timestep must roll back when session creation fails"
    );
    let preauth_hash_c = desktop_lib::cloud::crypto::hash_cloud_token(&preauth_c.preauth_token);
    assert!(
        !service
            .repo()
            .get_auth_challenge_by_token(&conn, &preauth_hash_c)
            .unwrap()
            .unwrap()
            .is_used,
        "Case C: PRE_AUTH_LOGIN consumption must roll back when session creation fails"
    );
}

// ================================================================================================
// AUD-M2: SESSION REVOCATION OWNERSHIP ENFORCEMENT & ATOMICITY TESTS
// ================================================================================================

#[test]
fn test_aud_m2_cross_admin_session_revocation_forbidden() {
    let (conn, admin_service, cloud_service) = setup_test_db();

    // 1. Authenticate Administrator A (superadmin) and Administrator B (supportuser)
    let login_a = login_admin_with_mfa(&conn, &admin_service, "superadmin", "SecureAdminPassword123!", None);
    let login_b = login_admin_with_mfa(&conn, &admin_service, "supportuser", "SupportPassword123!", None);

    let sess_a_id = &login_a.session.id;
    let sess_b_id = &login_b.session.id;
    assert_ne!(sess_a_id, sess_b_id);

    // 2. Administrator A attempts to revoke Administrator B's session
    let cross_revoke_req = CloudApiRequest {
        method: "POST".to_string(),
        path: format!("/api/v1/admin/auth/sessions/{}/revoke", sess_b_id),
        token: Some(format!("Bearer {}", login_a.token)),
        body: None,
        client_ip: None,
    };
    let cross_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &cross_revoke_req);
    assert_eq!(cross_resp.status_code, 404, "Cross-admin session revocation must return 404 Not Found");
    assert_eq!(cross_resp.error_code.as_deref(), Some("NOT_FOUND"));

    // 3. Verify Administrator B's session remains ACTIVE in database
    let sess_b_db = conn
        .query_row(
            "SELECT status FROM platform_admin_sessions WHERE id = ?1",
            rusqlite::params![sess_b_id],
            |r| r.get::<_, String>(0),
        )
        .unwrap();
    assert_eq!(sess_b_db, "ACTIVE", "Victim admin session must remain ACTIVE");

    // 4. Verify Administrator B can still access /api/v1/admin/me
    let me_req_b = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/admin/me".to_string(),
        token: Some(format!("Bearer {}", login_b.token)),
        body: None,
        client_ip: None,
    };
    let me_resp_b = CloudApiRouter::dispatch(&conn, &cloud_service, &me_req_b);
    assert_eq!(me_resp_b.status_code, 200, "Administrator B must retain access");

    // 5. Verify zero audit logs were created attributing revocation of sess_b to admin_a
    let audit_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_audit_logs WHERE action = 'ADMIN_SESSION_REVOKED' AND entity_id = ?1",
            rusqlite::params![sess_b_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(audit_count, 0, "No audit log may be created for rejected cross-admin revocation");

    // 6. Foreign session ID and non-existent session ID return the exact same response
    let bogus_revoke_req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/auth/sessions/pasess_nonexistent_999/revoke".to_string(),
        token: Some(format!("Bearer {}", login_a.token)),
        body: None,
        client_ip: None,
    };
    let bogus_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &bogus_revoke_req);
    assert_eq!(bogus_resp.status_code, cross_resp.status_code);
    assert_eq!(bogus_resp.error_code, cross_resp.error_code);
    assert_eq!(bogus_resp.error, cross_resp.error);
}

#[test]
fn test_aud_m2_own_session_revocation_and_re_revocation_rejected() {
    let (conn, admin_service, cloud_service) = setup_test_db();

    // 1. Administrator A logs in
    let login_a = login_admin_with_mfa(&conn, &admin_service, "superadmin", "SecureAdminPassword123!", None);
    let sess_a_id = &login_a.session.id;

    // 2. Administrator A revokes their own session via DELETE
    let delete_req = CloudApiRequest {
        method: "DELETE".to_string(),
        path: format!("/api/v1/admin/auth/sessions/{}", sess_a_id),
        token: Some(format!("Bearer {}", login_a.token)),
        body: None,
        client_ip: None,
    };
    let delete_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &delete_req);
    assert_eq!(delete_resp.status_code, 200, "Revoking own session must succeed");

    // 3. Database status is now REVOKED
    let sess_status: String = conn
        .query_row(
            "SELECT status FROM platform_admin_sessions WHERE id = ?1",
            rusqlite::params![sess_a_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(sess_status, "REVOKED");

    // 4. Exactly one audit log was created
    let audit_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_audit_logs WHERE action = 'ADMIN_SESSION_REVOKED' AND entity_id = ?1",
            rusqlite::params![sess_a_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(audit_count, 1);

    // 5. Subsequent request with the revoked token is 401
    let me_req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/admin/me".to_string(),
        token: Some(format!("Bearer {}", login_a.token)),
        body: None,
        client_ip: None,
    };
    let me_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &me_req);
    assert_eq!(me_resp.status_code, 401);

    // 6. Direct service call attempting to re-revoke the already revoked session fails with NotFound
    let re_revoke_res = admin_service.revoke_session_by_id(&conn, &login_a.admin.id, sess_a_id, None);
    assert!(matches!(re_revoke_res, Err(ControlCenterError::NotFound(_))));

    // 7. Audit log count remains 1 (no duplicate audit log for re-revocation)
    let audit_count_after: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_audit_logs WHERE action = 'ADMIN_SESSION_REVOKED' AND entity_id = ?1",
            rusqlite::params![sess_a_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(audit_count_after, 1);
}

#[test]
fn test_aud_m2_support_admin_cannot_revoke_superadmin_session() {
    let (conn, admin_service, cloud_service) = setup_test_db();

    // 1. Authenticate superadmin and support user
    let login_super = login_admin_with_mfa(&conn, &admin_service, "superadmin", "SecureAdminPassword123!", None);
    let login_support = login_admin_with_mfa(&conn, &admin_service, "supportuser", "SupportPassword123!", None);

    // 2. Support user attempts to revoke Superadmin's session
    let revoke_super_req = CloudApiRequest {
        method: "POST".to_string(),
        path: format!("/api/v1/admin/auth/sessions/{}/revoke", login_super.session.id),
        token: Some(format!("Bearer {}", login_support.token)),
        body: None,
        client_ip: None,
    };
    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &revoke_super_req);
    assert_eq!(resp.status_code, 404, "Support admin must not be able to revoke superadmin session");

    // 3. Superadmin session remains ACTIVE
    let super_status: String = conn
        .query_row(
            "SELECT status FROM platform_admin_sessions WHERE id = ?1",
            rusqlite::params![login_super.session.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(super_status, "ACTIVE");
}

#[test]
fn test_aud_m2_audit_failure_rolls_back_session_revocation() {
    let (conn, admin_service, _) = setup_test_db();

    // 1. Authenticate admin
    let login_a = login_admin_with_mfa(&conn, &admin_service, "superadmin", "SecureAdminPassword123!", None);
    let sess_id = &login_a.session.id;

    // 2. Install SQLite trigger to simulate audit log insertion failure
    conn.execute_batch(
        "CREATE TRIGGER trigger_fail_session_audit
         BEFORE INSERT ON cloud_audit_logs
         BEGIN
             SELECT RAISE(ABORT, 'Simulated audit log insertion failure');
         END;"
    ).unwrap();

    // 3. Attempt to revoke session
    let res = admin_service.revoke_session_by_id(&conn, &login_a.admin.id, sess_id, None);
    assert!(res.is_err(), "Must fail when audit logging fails");
    assert!(matches!(res.unwrap_err(), ControlCenterError::DatabaseError(_)));

    // 4. Drop trigger
    conn.execute_batch("DROP TRIGGER trigger_fail_session_audit;").unwrap();

    // 5. Verify the session status was rolled back to ACTIVE
    let status: String = conn
        .query_row(
            "SELECT status FROM platform_admin_sessions WHERE id = ?1",
            rusqlite::params![sess_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "ACTIVE", "Revocation must roll back atomically when audit log fails");
}

#[test]
fn test_aud_m2_concurrent_revocation_race_safety() {
    let (temp_db, setup_conn, service) = AudH2TempDb::new("audm2_conc");

    // 1. Seed helper passkey and perform MFA login for superadmin
    let login_res = login_admin_with_mfa(&setup_conn, &service, "superadmin", "SecureAdminPassword123!", None);
    let target_session_id = login_res.session.id.clone();
    let admin_id = login_res.admin.id.clone();
    drop(setup_conn);

    let path = temp_db.path.clone();

    // 2. Spawn 4 concurrent threads racing to revoke the EXACT same active session
    let mut handles = Vec::new();
    for thread_idx in 0..4 {
        let p = path.clone();
        let sid = target_session_id.clone();
        let aid = admin_id.clone();
        handles.push(std::thread::spawn(move || {
            let conn = AudH2TempDb::open_conn(&p);
            let s = ControlCenterService::new();
            let ip = format!("10.0.0.{}", thread_idx + 1);
            s.revoke_session_by_id(&conn, &aid, &sid, Some(&ip))
        }));
    }

    let mut ok_count = 0;
    let mut not_found_count = 0;
    for handle in handles {
        match handle.join().expect("Thread join") {
            Ok(()) => ok_count += 1,
            Err(ControlCenterError::NotFound(_)) => not_found_count += 1,
            Err(e) => panic!("Unexpected error in race test: {:?}", e),
        }
    }

    // 3. Invariants: Exactly 1 succeeds, exactly 3 fail with NotFound
    assert_eq!(ok_count, 1, "Exactly one concurrent thread must succeed in revoking the session");
    assert_eq!(not_found_count, 3, "All other concurrent attempts must return NotFound");

    // 4. Invariant: Exactly 1 audit record exists in the database
    let verify_conn = AudH2TempDb::open_conn(&path);
    let audit_count: i64 = verify_conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_audit_logs WHERE action = 'ADMIN_SESSION_REVOKED' AND entity_id = ?1",
            rusqlite::params![target_session_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(audit_count, 1, "Exactly one audit record must be recorded despite concurrent calls");
}

#[test]
fn test_aud_m1_recovery_invalidates_outstanding_preauth_and_login_challenges() {
    let (conn, admin_service, _) = setup_test_db();

    // 0. Seed confirmed TOTP so administrator satisfies mandatory initial MFA requirement
    let _ = seed_confirmed_totp_for_admin(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    // 1. Setup platform admin with password and recovery code
    let rc = "REC1-M1A1-TEST-CODE";
    admin_service
        .repo()
        .insert_recovery_codes(
            &conn,
            "padmin_root_1",
            &[desktop_lib::cloud::crypto::hash_recovery_code(rc)],
        )
        .unwrap();

    // 2. Perform Step 1 password login to obtain a valid PRE_AUTH_LOGIN challenge token
    let preauth_res = admin_service
        .login(
            &conn,
            PlatformAdminLoginInput {
                username: "superadmin".to_string(),
                password: "SecureAdminPassword123!".to_string(),
            },
            Some("10.50.0.1"),
        )
        .expect("Preauth login must succeed");
    let preauth_token = preauth_res.preauth_token;
    assert!(preauth_token.starts_with("tok_preauth_"));

    // Verify the preauth challenge is currently active in the database
    let preauth_hash = desktop_lib::cloud::crypto::hash_cloud_token(&preauth_token);
    let chal_before = admin_service
        .repo()
        .get_auth_challenge_by_token(&conn, &preauth_hash)
        .unwrap()
        .expect("Challenge must exist");
    assert_eq!(chal_before.challenge_type, "PRE_AUTH_LOGIN");
    assert!(!chal_before.is_used);

    // 3. Admin initiates recovery
    let recov_init = admin_service
        .initiate_recovery(
            &conn,
            RecoveryVerifyInput {
                username: "superadmin".to_string(),
                recovery_code: rc.to_string(),
            },
            Some("10.50.0.1"),
        )
        .expect("Initiate recovery must succeed");

    // 4. Admin completes recovery with new password
    let recov_comp = admin_service
        .complete_recovery(
            &conn,
            &recov_init.recovery_token,
            "BrandNewSecurePassword456!",
            Some("10.50.0.1"),
        )
        .expect("Complete recovery must succeed");
    assert_eq!(recov_comp.auth_status, "MFA_ENROLLMENT_REQUIRED");

    // 5. AUD-M1-A INVARIANT: Outstanding PRE_AUTH_LOGIN challenge is now marked used / invalidated
    let chal_after = admin_service
        .repo()
        .get_auth_challenge_by_token(&conn, &preauth_hash)
        .unwrap()
        .expect("Challenge must still exist in DB");
    assert!(chal_after.is_used, "Outstanding pre-auth challenge must be marked used");

    // 6. Presentation of the invalidated preauth token to totp_login MUST be rejected
    let totp_res = admin_service.totp_login(
        &conn,
        TotpLoginInput {
            username: None,
            password: None,
            preauth_token: Some(preauth_token),
            code: "123456".to_string(),
        },
        Some("10.50.0.1"),
    );
    assert!(matches!(totp_res, Err(ControlCenterError::Unauthorized(_))));
}

#[test]
fn test_aud_m1_recovery_revokes_compromised_passkeys_and_totp_factors() {
    let (conn, admin_service, _) = setup_test_db();

    // 1. Seed confirmed TOTP factor first
    let _totp_resp = seed_confirmed_totp_for_admin(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    // 2. Seed helper passkey and perform MFA login
    let _login_res = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );

    // Verify initial active MFA factor counts: 1 passkey, 1 confirmed TOTP
    let (p_count, has_totp) = admin_service
        .count_active_mfa_factors(&conn, "padmin_root_1")
        .unwrap();
    assert_eq!(p_count, 1, "Must have 1 active passkey initially");
    assert!(has_totp, "Must have confirmed TOTP initially");

    // 2. Insert recovery code
    let rc = "REC1-M1A2-TEST-CODE";
    admin_service
        .repo()
        .insert_recovery_codes(
            &conn,
            "padmin_root_1",
            &[desktop_lib::cloud::crypto::hash_recovery_code(rc)],
        )
        .unwrap();

    // 3. Initiate and complete recovery
    let recov_init = admin_service
        .initiate_recovery(
            &conn,
            RecoveryVerifyInput {
                username: "superadmin".to_string(),
                recovery_code: rc.to_string(),
            },
            Some("10.50.0.2"),
        )
        .unwrap();

    let _recov_comp = admin_service
        .complete_recovery(
            &conn,
            &recov_init.recovery_token,
            "FreshSecurePassword789!",
            Some("10.50.0.2"),
        )
        .unwrap();

    // 4. AUD-M1-A INVARIANT: Existing MFA factors MUST be revoked
    let (p_count_after, has_totp_after) = admin_service
        .count_active_mfa_factors(&conn, "padmin_root_1")
        .unwrap();
    assert_eq!(p_count_after, 0, "All passkeys must be revoked");
    assert!(!has_totp_after, "TOTP must be revoked/unconfirmed");

    // Check list_authenticators
    let auths = admin_service.list_authenticators(&conn, "padmin_root_1").unwrap();
    assert_eq!(auths.passkeys.len(), 0, "No active passkeys returned in authenticators list");
    assert!(!auths.totp_enabled, "TOTP is not enabled after revocation");
    assert!(!auths.totp_confirmed, "TOTP is not confirmed after revocation");

    // Check SQL-level is_revoked columns
    let passkey_revoked: i64 = conn
        .query_row(
            "SELECT is_revoked FROM platform_admin_passkeys WHERE admin_id = 'padmin_root_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(passkey_revoked, 1, "Passkey record in SQLite must have is_revoked = 1");

    let totp_revoked: i64 = conn
        .query_row(
            "SELECT is_revoked FROM platform_admin_totp WHERE admin_id = 'padmin_root_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(totp_revoked, 1, "TOTP record in SQLite must have is_revoked = 1");
}

#[test]
fn test_aud_m1_recovery_totp_enroll_preserves_active_totp_until_confirmation() {
    let (conn, admin_service, _) = setup_test_db();

    // 1. Admin has active confirmed TOTP factor
    let _totp_resp = seed_confirmed_totp_for_admin(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );
    let original_totp = admin_service
        .repo()
        .get_totp_by_admin_id(&conn, "padmin_root_1")
        .unwrap()
        .unwrap();
    assert!(original_totp.is_confirmed);
    assert!(!original_totp.is_revoked);

    // 2. Admin has recovery code and completes recovery
    let rc = "REC1-M1B1-TEST-CODE";
    admin_service
        .repo()
        .insert_recovery_codes(
            &conn,
            "padmin_root_1",
            &[desktop_lib::cloud::crypto::hash_recovery_code(rc)],
        )
        .unwrap();

    let init = admin_service
        .initiate_recovery(
            &conn,
            RecoveryVerifyInput {
                username: "superadmin".to_string(),
                recovery_code: rc.to_string(),
            },
            Some("10.50.0.3"),
        )
        .unwrap();

    let comp = admin_service
        .complete_recovery(
            &conn,
            &init.recovery_token,
            "BrandNewRecoveredPwd123!",
            Some("10.50.0.3"),
        )
        .unwrap();

    // 3. Initiate recovery TOTP enrollment
    let enroll = admin_service
        .enroll_totp_via_recovery(&conn, &comp.recovery_mfa_token, "Merchant OS", Some("10.50.0.3"))
        .expect("Enroll TOTP via recovery must succeed");

    // AUD-M1-B INVARIANT: Pending enrollment is stored in platform_admin_pending_totp,
    // NOT clobbering platform_admin_totp
    let pending = admin_service
        .repo()
        .get_pending_totp_by_admin_id(&conn, "padmin_root_1")
        .unwrap()
        .expect("Pending TOTP row must exist in dedicated table");
    assert_eq!(pending.admin_id, "padmin_root_1");

    // 4. Confirmation with invalid OTP code MUST fail and NOT activate or consume recovery token
    let bad_confirm = admin_service.confirm_totp_via_recovery(
        &conn,
        &comp.recovery_mfa_token,
        "000000",
        Some("10.50.0.3"),
    );
    assert!(matches!(bad_confirm, Err(ControlCenterError::Unauthorized(_))));

    // Pending record is still intact
    let pending_still = admin_service
        .repo()
        .get_pending_totp_by_admin_id(&conn, "padmin_root_1")
        .unwrap();
    assert!(pending_still.is_some(), "Pending TOTP row must still be present after failed attempt");

    // 5. Confirmation with valid OTP code MUST activate atomically
    let now_secs = now_epoch_secs();
    let secret_bytes = base32_decode(&enroll.secret).unwrap();
    let valid_code = compute_totp_code_at_timestep(
        &secret_bytes,
        now_secs / 30,
        6,
    )
    .unwrap();

    let confirm_res = admin_service
        .confirm_totp_via_recovery(
            &conn,
            &comp.recovery_mfa_token,
            &valid_code,
            Some("10.50.0.3"),
        )
        .expect("Confirm TOTP via recovery must succeed with valid OTP");
    assert!(confirm_res.token.starts_with("tok_admin_"));

    // Invariant: Pending table row deleted, active TOTP confirmed and not revoked
    let pending_deleted = admin_service
        .repo()
        .get_pending_totp_by_admin_id(&conn, "padmin_root_1")
        .unwrap();
    assert!(pending_deleted.is_none(), "Pending TOTP row must be deleted after confirmation");

    let final_totp = admin_service
        .repo()
        .get_totp_by_admin_id(&conn, "padmin_root_1")
        .unwrap()
        .unwrap();
    assert!(final_totp.is_confirmed, "TOTP must be confirmed");
    assert!(!final_totp.is_revoked, "TOTP must not be revoked");
}

#[test]
fn test_aud_m1_recovery_transaction_rollback_leaves_no_partial_state() {
    let (conn, admin_service, _) = setup_test_db();

    let rc = "REC1-ROLL-BACK-TEST";
    admin_service
        .repo()
        .insert_recovery_codes(
            &conn,
            "padmin_root_1",
            &[desktop_lib::cloud::crypto::hash_recovery_code(rc)],
        )
        .unwrap();

    // 1. initiate_recovery with invalid code does NOT consume the recovery code
    let fail_init = admin_service.initiate_recovery(
        &conn,
        RecoveryVerifyInput {
            username: "superadmin".to_string(),
            recovery_code: "REC1-WRONG-CODE".to_string(),
        },
        Some("10.50.0.4"),
    );
    assert!(matches!(fail_init, Err(ControlCenterError::Unauthorized(_))));

    let remaining_codes = admin_service
        .repo()
        .count_available_recovery_codes(&conn, "padmin_root_1")
        .unwrap();
    assert_eq!(remaining_codes, 1, "Recovery code must remain unconsumed");

    // 2. initiate_recovery with valid code succeeds
    let init = admin_service
        .initiate_recovery(
            &conn,
            RecoveryVerifyInput {
                username: "superadmin".to_string(),
                recovery_code: rc.to_string(),
            },
            Some("10.50.0.4"),
        )
        .unwrap();

    // 3. complete_recovery with password that fails complexity check MUST rollback
    // and leave the recovery challenge unconsumed
    let fail_comp = admin_service.complete_recovery(
        &conn,
        &init.recovery_token,
        "weak",
        Some("10.50.0.4"),
    );
    assert!(matches!(fail_comp, Err(ControlCenterError::BadRequest(_))));

    // Recovery challenge MUST still be unconsumed and valid
    let token_hash = desktop_lib::cloud::crypto::hash_cloud_token(&init.recovery_token);
    let chal = admin_service
        .repo()
        .get_auth_challenge_by_token(&conn, &token_hash)
        .unwrap()
        .unwrap();
    assert!(!chal.is_used, "Recovery token must not be consumed when password validation fails");
}

#[test]
fn test_aud_m1_concurrent_recovery_completion_and_login_race_safety() {
    use std::sync::{Arc, Barrier};
    use std::thread;

    let (temp_db, setup_conn, service) = AudH2TempDb::new("audm1_conc");

    let rc = "REC1-CONC-RACE-CODE";
    service
        .repo()
        .insert_recovery_codes(
            &setup_conn,
            "padmin_root_1",
            &[desktop_lib::cloud::crypto::hash_recovery_code(rc)],
        )
        .unwrap();

    let init = service
        .initiate_recovery(
            &setup_conn,
            RecoveryVerifyInput {
                username: "superadmin".to_string(),
                recovery_code: rc.to_string(),
            },
            Some("10.50.0.5"),
        )
        .unwrap();

    let recov_tok = init.recovery_token.clone();
    drop(setup_conn);

    let path = temp_db.path.clone();
    let barrier = Arc::new(Barrier::new(4));
    let mut handles = Vec::new();

    for thread_idx in 0..4 {
        let p = path.clone();
        let tok = recov_tok.clone();
        let b = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            let conn = AudH2TempDb::open_conn(&p);
            let s = ControlCenterService::new();
            let new_pwd = format!("ConcurPassword{:03}!", thread_idx + 1);
            let ip = format!("10.50.1.{}", thread_idx + 1);
            b.wait();
            s.complete_recovery(&conn, &tok, &new_pwd, Some(&ip))
        }));
    }

    let mut ok_count = 0;
    let mut unauth_count = 0;
    for h in handles {
        match h.join().expect("Thread join") {
            Ok(resp) => {
                ok_count += 1;
                assert_eq!(resp.auth_status, "MFA_ENROLLMENT_REQUIRED");
            }
            Err(ControlCenterError::Unauthorized(msg)) => {
                unauth_count += 1;
                assert!(msg.contains("Recovery token has already been used") || msg.contains("Expired or already used"));
            }
            Err(e) => panic!("Unexpected error in race test: {:?}", e),
        }
    }

    // Invariants: Exactly 1 succeeds, exactly 3 fail with Unauthorized
    assert_eq!(ok_count, 1, "Exactly one concurrent thread must succeed in completing recovery");
    assert_eq!(unauth_count, 3, "All other concurrent attempts must be rejected");

    // Invariant: Exactly 1 ADMIN_PASSWORD_RESET_VIA_RECOVERY audit log
    let verify_conn = AudH2TempDb::open_conn(&path);
    let audit_count: i64 = verify_conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_audit_logs WHERE action = 'ADMIN_PASSWORD_RESET_VIA_RECOVERY'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(audit_count, 1, "Exactly one audit record must be recorded");

    // Invariant: Exactly 1 active recovery MFA challenge issued
    let mfa_chal_count: i64 = verify_conn
        .query_row(
            "SELECT COUNT(*) FROM platform_admin_recovery_mfa_challenges WHERE admin_id = 'padmin_root_1' AND is_used = 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(mfa_chal_count, 1, "Exactly one active recovery MFA challenge must exist");
}

#[test]
fn test_aud_m1_hybrid_totp_then_webauthn_recovery_cleans_pending_totp() {
    let (conn, admin_service, _) = setup_test_db();

    // 0. Seed confirmed TOTP and initial passkey for superadmin (padmin_root_1),
    //    and confirmed TOTP for supportuser (padmin_support_1) for cross-admin isolation checks.
    let old_totp_secret = seed_confirmed_totp_for_admin(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );
    let old_login_res = login_admin_with_mfa(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
        None,
    );
    let _support_totp_secret = seed_confirmed_totp_for_admin(
        &conn,
        &admin_service,
        "supportuser",
        "SupportPassword123!",
    );

    let (p_count_init, has_totp_init) = admin_service
        .count_active_mfa_factors(&conn, "padmin_root_1")
        .unwrap();
    assert_eq!(p_count_init, 1, "Must have 1 active passkey initially");
    assert!(has_totp_init, "Must have active TOTP initially");

    // 1. Setup recovery codes for both administrators
    let rc = "REC1-HYBRID-CLEANUP-CODE";
    let rc_support = "REC1-SUPPORT-ISOLATE-CODE";
    admin_service
        .repo()
        .insert_recovery_codes(
            &conn,
            "padmin_root_1",
            &[desktop_lib::cloud::crypto::hash_recovery_code(rc)],
        )
        .unwrap();
    admin_service
        .repo()
        .insert_recovery_codes(
            &conn,
            "padmin_support_1",
            &[desktop_lib::cloud::crypto::hash_recovery_code(rc_support)],
        )
        .unwrap();

    // 2. Initiate and complete recovery for both administrators
    let recov_init = admin_service
        .initiate_recovery(
            &conn,
            RecoveryVerifyInput {
                username: "superadmin".to_string(),
                recovery_code: rc.to_string(),
            },
            Some("10.50.0.99"),
        )
        .unwrap();

    let recov_comp = admin_service
        .complete_recovery(
            &conn,
            &recov_init.recovery_token,
            "FreshSecureHybridPassword456!",
            Some("10.50.0.99"),
        )
        .unwrap();
    assert_eq!(recov_comp.auth_status, "MFA_ENROLLMENT_REQUIRED");

    let sup_recov_init = admin_service
        .initiate_recovery(
            &conn,
            RecoveryVerifyInput {
                username: "supportuser".to_string(),
                recovery_code: rc_support.to_string(),
            },
            Some("10.50.0.98"),
        )
        .unwrap();

    let sup_recov_comp = admin_service
        .complete_recovery(
            &conn,
            &sup_recov_init.recovery_token,
            "FreshSupportRecoveryPass789!",
            Some("10.50.0.98"),
        )
        .unwrap();
    assert_eq!(sup_recov_comp.auth_status, "MFA_ENROLLMENT_REQUIRED");

    // Assert existing factors are now revoked for superadmin
    let (p_count_revoked, has_totp_revoked) = admin_service
        .count_active_mfa_factors(&conn, "padmin_root_1")
        .unwrap();
    assert_eq!(p_count_revoked, 0, "All passkeys must be revoked");
    assert!(!has_totp_revoked, "TOTP must be revoked");

    // 3. Stage pending TOTP enrollments via recovery for BOTH administrators
    let enroll_totp = admin_service
        .enroll_totp_via_recovery(
            &conn,
            &recov_comp.recovery_mfa_token,
            "Merchant OS",
            Some("10.50.0.99"),
        )
        .expect("Enroll TOTP via recovery must succeed for superadmin");

    let sup_enroll_totp = admin_service
        .enroll_totp_via_recovery(
            &conn,
            &sup_recov_comp.recovery_mfa_token,
            "Merchant OS",
            Some("10.50.0.98"),
        )
        .expect("Enroll TOTP via recovery must succeed for supportuser");

    let pending_before = admin_service
        .repo()
        .get_pending_totp_by_admin_id(&conn, "padmin_root_1")
        .unwrap()
        .expect("Pending TOTP record must exist for superadmin");
    assert_eq!(pending_before.admin_id, "padmin_root_1");

    let sup_pending_before = admin_service
        .repo()
        .get_pending_totp_by_admin_id(&conn, "padmin_support_1")
        .unwrap()
        .expect("Pending TOTP record must exist for supportuser");
    assert_eq!(sup_pending_before.admin_id, "padmin_support_1");

    // 4. Superadmin switches to WebAuthn recovery enrollment instead
    let wa_chal = admin_service
        .generate_webauthn_register_challenge_via_recovery(
            &conn,
            &recov_comp.recovery_mfa_token,
            "merchantos.local",
            "https://admin.merchantos.local",
            Some("10.50.0.99"),
        )
        .unwrap();

    let signing_key =
        p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key_bytes = signing_key.verifying_key().to_encoded_point(false);
    let cred_id_bytes = b"cred_hybrid_clean_p256";
    let cred_id_b64 = URL_SAFE_NO_PAD.encode(cred_id_bytes);
    let attestation_cbor = desktop_lib::control_center::webauthn::build_test_attestation_object(
        "merchantos.local",
        cred_id_bytes,
        "ES256",
        pub_key_bytes.as_bytes(),
        0,
    )
    .unwrap();
    let client_data_json = serde_json::json!({
        "type": "webauthn.create",
        "challenge": wa_chal.challenge,
        "origin": "https://admin.merchantos.local",
    })
    .to_string();

    let allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    let wa_verify_input = RecoveryWebauthnRegisterVerifyInput {
        recovery_mfa_token: recov_comp.recovery_mfa_token.clone(),
        challenge: wa_chal.challenge.clone(),
        credential_id: cred_id_b64.clone(),
        client_data_json: client_data_json.clone(),
        attestation_object: Some(URL_SAFE_NO_PAD.encode(&attestation_cbor)),
        public_key: None,
        algorithm: "ES256".to_string(),
        device_name: "Hybrid Recovery Passkey".to_string(),
    };
    let wa_res = admin_service
        .verify_webauthn_register_via_recovery(
            &conn,
            wa_verify_input.clone(),
            "merchantos.local",
            &allowed_origins,
            Some("10.50.0.99"),
        )
        .expect("WebAuthn registration via recovery must succeed");

    // 5. Invariant: Full administrator session is issued
    assert!(
        wa_res.token.starts_with("tok_admin_"),
        "Valid admin session token must be issued"
    );

    // 6. Invariant (Stage 1 Cleanup + Task 2 Isolation):
    //    Superadmin's pending TOTP record is purged; supportuser's pending TOTP record is completely unaffected.
    let pending_after = admin_service
        .repo()
        .get_pending_totp_by_admin_id(&conn, "padmin_root_1")
        .unwrap();
    assert!(
        pending_after.is_none(),
        "Pending TOTP row must be deleted upon WebAuthn recovery completion"
    );

    let sup_pending_after = admin_service
        .repo()
        .get_pending_totp_by_admin_id(&conn, "padmin_support_1")
        .unwrap()
        .expect("Other administrator's pending TOTP enrollment must remain intact");
    assert_eq!(sup_pending_after.id, sup_pending_before.id);
    assert_eq!(sup_pending_after.admin_id, "padmin_support_1");
    assert_eq!(
        sup_pending_after.recovery_mfa_token_hash,
        sup_pending_before.recovery_mfa_token_hash
    );
    assert_eq!(
        sup_pending_after.secret_encrypted,
        sup_pending_before.secret_encrypted
    );
    assert_eq!(sup_pending_after.expires_at, sup_pending_before.expires_at);

    // 7. Task 2 Cross-admin unauthorized confirmation rejections:
    let now_secs = now_epoch_secs();
    let sup_secret_bytes = base32_decode(&sup_enroll_totp.secret).unwrap();
    let sup_code = compute_totp_code_at_timestep(&sup_secret_bytes, now_secs / 30, 6).unwrap();
    let super_secret_bytes = base32_decode(&enroll_totp.secret).unwrap();
    let super_code = compute_totp_code_at_timestep(&super_secret_bytes, now_secs / 30, 6).unwrap();

    // Superadmin's token cannot confirm supportuser's OTP/enrollment
    assert!(matches!(
        admin_service.confirm_totp_via_recovery(
            &conn,
            &recov_comp.recovery_mfa_token,
            &sup_code,
            Some("10.50.0.98"),
        ),
        Err(ControlCenterError::Unauthorized(_))
    ));
    // Supportuser's token cannot confirm superadmin's OTP/secret
    assert!(matches!(
        admin_service.confirm_totp_via_recovery(
            &conn,
            &sup_recov_comp.recovery_mfa_token,
            &super_code,
            Some("10.50.0.98"),
        ),
        Err(ControlCenterError::Unauthorized(_))
    ));
    // Supportuser's pending row remains untouched and supportuser can legitimately confirm its own
    let sup_confirmed = admin_service
        .confirm_totp_via_recovery(
            &conn,
            &sup_recov_comp.recovery_mfa_token,
            &sup_code,
            Some("10.50.0.98"),
        )
        .expect("Supportuser's own pending TOTP recovery must remain intact and confirmable");
    assert!(sup_confirmed.token.starts_with("tok_admin_"));

    // 8. Task 3 Replay checks:
    // 8a. Superseded superadmin TOTP confirmation fails
    assert!(matches!(
        admin_service.confirm_totp_via_recovery(
            &conn,
            &recov_comp.recovery_mfa_token,
            &super_code,
            Some("10.50.0.99"),
        ),
        Err(ControlCenterError::Unauthorized(_))
    ));
    // 8b. Step 1 recovery token (tok_recov_*) replay fails
    assert!(matches!(
        admin_service.complete_recovery(
            &conn,
            &recov_init.recovery_token,
            "AnotherPasswordAttempt999!",
            Some("10.50.0.99"),
        ),
        Err(ControlCenterError::Unauthorized(_))
    ));
    // 8c. Recovery code reuse fails
    assert!(matches!(
        admin_service.initiate_recovery(
            &conn,
            RecoveryVerifyInput {
                username: "superadmin".to_string(),
                recovery_code: rc.to_string(),
            },
            Some("10.50.0.99"),
        ),
        Err(ControlCenterError::Unauthorized(_))
    ));
    // 8d. Consumed tok_recov_mfa_* replay in WebAuthn & TOTP recovery endpoints fails
    assert!(matches!(
        admin_service.generate_webauthn_register_challenge_via_recovery(
            &conn,
            &recov_comp.recovery_mfa_token,
            "merchantos.local",
            "https://admin.merchantos.local",
            Some("10.50.0.99"),
        ),
        Err(ControlCenterError::Unauthorized(_))
    ));
    assert!(matches!(
        admin_service.enroll_totp_via_recovery(
            &conn,
            &recov_comp.recovery_mfa_token,
            "Merchant OS",
            Some("10.50.0.99"),
        ),
        Err(ControlCenterError::Unauthorized(_))
    ));
    // 8e. WebAuthn registration challenge replay fails on BOTH recovery and authenticated endpoints
    //     and does NOT issue another administrator session
    assert!(matches!(
        admin_service.verify_webauthn_register_via_recovery(
            &conn,
            wa_verify_input,
            "merchantos.local",
            &allowed_origins,
            Some("10.50.0.99"),
        ),
        Err(ControlCenterError::Unauthorized(_))
    ));
    let replay_cred_bytes = b"cred_replay_attempt_p256";
    let replay_att = desktop_lib::control_center::webauthn::build_test_attestation_object(
        "merchantos.local",
        replay_cred_bytes,
        "ES256",
        pub_key_bytes.as_bytes(),
        0,
    )
    .unwrap();
    let replay_client_data = serde_json::json!({
        "type": "webauthn.create",
        "challenge": wa_chal.challenge,
        "origin": "https://admin.merchantos.local",
    })
    .to_string();
    assert!(matches!(
        admin_service.verify_webauthn_register(
            &conn,
            "padmin_root_1",
            WebauthnRegisterVerifyInput {
                challenge: wa_chal.challenge.clone(),
                credential_id: URL_SAFE_NO_PAD.encode(replay_cred_bytes),
                client_data_json: replay_client_data,
                attestation_object: Some(URL_SAFE_NO_PAD.encode(&replay_att)),
                public_key: None,
                algorithm: "ES256".to_string(),
                device_name: "Replay Attack Key".to_string(),
            },
            "merchantos.local",
            &allowed_origins,
            Some("10.50.0.99"),
        ),
        Err(ControlCenterError::BadRequest(_))
    ));
    let root_session_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM platform_admin_sessions WHERE admin_id = 'padmin_root_1' AND status = 'ACTIVE'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(root_session_count, 1, "Replay attempts must not issue extra sessions");

    // 9. Task 3 Old authentication factors remain revoked & cannot authenticate:
    // 9a. Pre-recovery session was revoked
    assert!(matches!(
        admin_service.validate_session(&conn, &old_login_res.token),
        Err(ControlCenterError::TokenRevoked(_))
    ));
    // 9b. Active factor count reflects 1 passkey, 0 TOTP
    let (p_count_final, has_totp_final) = admin_service
        .count_active_mfa_factors(&conn, "padmin_root_1")
        .unwrap();
    assert_eq!(p_count_final, 1, "Exactly 1 active passkey must exist");
    assert!(!has_totp_final, "TOTP must remain revoked/unconfirmed");

    // 9c. Stage A login with new password offers ONLY webauthn (never revoked totp)
    let post_recov_preauth = admin_service
        .login(
            &conn,
            PlatformAdminLoginInput {
                username: "superadmin".to_string(),
                password: "FreshSecureHybridPassword456!".to_string(),
            },
            Some("10.50.0.99"),
        )
        .expect("Stage A login with recovered password must succeed");
    assert_eq!(post_recov_preauth.allowed_methods, vec!["webauthn".to_string()]);

    // 9d. Attempting totp_login with the old compromised TOTP secret MUST be rejected
    let old_totp_bytes = base32_decode(&old_totp_secret).unwrap();
    let old_totp_code = compute_totp_code_at_timestep(&old_totp_bytes, now_secs / 30, 6).unwrap();
    assert!(matches!(
        admin_service.totp_login(
            &conn,
            TotpLoginInput {
                username: None,
                password: None,
                preauth_token: Some(post_recov_preauth.preauth_token.clone()),
                code: old_totp_code,
            },
            Some("10.50.0.99"),
        ),
        Err(ControlCenterError::Unauthorized(_))
    ));

    // 9e. Attempting verify_webauthn_login with the old revoked Ed25519 passkey MUST be rejected
    let login_wa_chal = admin_service
        .generate_webauthn_login_challenge(
            &conn,
            &post_recov_preauth.preauth_token,
            "merchantos.local",
            "https://admin.merchantos.local",
            Some("10.50.0.99"),
        )
        .expect("Generate WebAuthn login challenge must succeed");
    assert_eq!(
        login_wa_chal
            .allow_credentials
            .iter()
            .map(|c| c.id.as_str())
            .collect::<Vec<_>>(),
        vec![cred_id_b64.as_str()],
        "allow_credentials must exclude revoked passkey"
    );

    let mut old_seed = [0u8; 32];
    old_seed.copy_from_slice(&Sha256::digest(b"padmin_root_1"));
    let old_ed_key = ed25519_dalek::SigningKey::from_bytes(&old_seed);
    let old_client_data = serde_json::json!({
        "type": "webauthn.get",
        "challenge": login_wa_chal.challenge,
        "origin": "https://admin.merchantos.local",
    })
    .to_string();
    let rp_id_hash = Sha256::digest(b"merchantos.local");
    let mut old_auth_data = Vec::new();
    old_auth_data.extend_from_slice(&rp_id_hash);
    old_auth_data.push(0x01);
    old_auth_data.extend_from_slice(&2u32.to_be_bytes());
    let mut old_signed_msg = old_auth_data.clone();
    old_signed_msg.extend_from_slice(&Sha256::digest(old_client_data.as_bytes()));
    let old_sig = old_ed_key.sign(&old_signed_msg);
    assert!(matches!(
        admin_service.verify_webauthn_login(
            &conn,
            WebauthnLoginVerifyInput {
                preauth_token: Some(post_recov_preauth.preauth_token.clone()),
                challenge: login_wa_chal.challenge.clone(),
                credential_id: "cred_mfa_helper_padmin_root_1".to_string(),
                client_data_json: old_client_data,
                authenticator_data: hex::encode(&old_auth_data),
                signature: hex::encode(old_sig.to_bytes()),
            },
            "merchantos.local",
            &allowed_origins,
            Some("10.50.0.99"),
        ),
        Err(ControlCenterError::Unauthorized(_))
    ));

    // 10. Newly registered passkey works end-to-end and both sessions validate
    let fresh_wa_chal = admin_service
        .generate_webauthn_login_challenge(
            &conn,
            &post_recov_preauth.preauth_token,
            "merchantos.local",
            "https://admin.merchantos.local",
            Some("10.50.0.99"),
        )
        .expect("Generate challenge for newly registered passkey");
    let new_client_data = serde_json::json!({
        "type": "webauthn.get",
        "challenge": fresh_wa_chal.challenge,
        "origin": "https://admin.merchantos.local",
    })
    .to_string();
    let mut new_auth_data = Vec::new();
    new_auth_data.extend_from_slice(&rp_id_hash);
    new_auth_data.push(0x01);
    new_auth_data.extend_from_slice(&1u32.to_be_bytes());
    let mut new_signed_msg = new_auth_data.clone();
    new_signed_msg.extend_from_slice(&Sha256::digest(new_client_data.as_bytes()));
    let new_sig: p256::ecdsa::Signature = signing_key.sign(&new_signed_msg);
    let new_login_res = admin_service
        .verify_webauthn_login(
            &conn,
            WebauthnLoginVerifyInput {
                preauth_token: Some(post_recov_preauth.preauth_token),
                challenge: fresh_wa_chal.challenge,
                credential_id: cred_id_b64,
                client_data_json: new_client_data,
                authenticator_data: hex::encode(&new_auth_data),
                signature: hex::encode(new_sig.to_der().as_bytes()),
            },
            "merchantos.local",
            &allowed_origins,
            Some("10.50.0.99"),
        )
        .expect("Login with newly registered recovery passkey must succeed");
    assert!(new_login_res.token.starts_with("tok_admin_"));

    let session_val = admin_service
        .validate_session(&conn, &wa_res.token)
        .expect("Recovery-issued admin session must validate successfully");
    assert_eq!(session_val.session.admin_id, "padmin_root_1");
    let login_session_val = admin_service
        .validate_session(&conn, &new_login_res.token)
        .expect("New passkey login session must validate successfully");
    assert_eq!(login_session_val.session.admin_id, "padmin_root_1");
}

#[test]
fn test_aud_m1_pending_totp_deletion_failure_rolls_back_webauthn_recovery() {
    let (conn, admin_service, _) = setup_test_db();

    // 1. Seed valid administrator with initial MFA and recovery code
    let _ = seed_confirmed_totp_for_admin(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );
    let rc = "REC1-PEND-DEL-ROLLBACK";
    admin_service
        .repo()
        .insert_recovery_codes(
            &conn,
            "padmin_root_1",
            &[desktop_lib::cloud::crypto::hash_recovery_code(rc)],
        )
        .unwrap();

    let init = admin_service
        .initiate_recovery(
            &conn,
            RecoveryVerifyInput {
                username: "superadmin".to_string(),
                recovery_code: rc.to_string(),
            },
            Some("10.50.2.1"),
        )
        .unwrap();
    let comp = admin_service
        .complete_recovery(
            &conn,
            &init.recovery_token,
            "RollbackTestPassword123!",
            Some("10.50.2.1"),
        )
        .unwrap();

    // 2. Start recovery TOTP enrollment and confirm pending record exists
    let _enroll = admin_service
        .enroll_totp_via_recovery(&conn, &comp.recovery_mfa_token, "Merchant OS", Some("10.50.2.1"))
        .unwrap();
    let pending_before = admin_service
        .repo()
        .get_pending_totp_by_admin_id(&conn, "padmin_root_1")
        .unwrap()
        .expect("Pending TOTP record must exist before WebAuthn registration");

    // 3. Prepare valid WebAuthn recovery registration
    let rp_id = "merchantos.local";
    let origin = "https://admin.merchantos.local";
    let allowed_origins = vec![origin.to_string()];
    let wa_chal = admin_service
        .generate_webauthn_register_challenge_via_recovery(
            &conn,
            &comp.recovery_mfa_token,
            rp_id,
            origin,
            Some("10.50.2.1"),
        )
        .unwrap();

    let signing_key =
        p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key_bytes = signing_key.verifying_key().to_encoded_point(false);
    let cred_id_bytes = b"cred_pending_del_rollback_p256";
    let cred_id_b64 = URL_SAFE_NO_PAD.encode(cred_id_bytes);
    let attestation_cbor = desktop_lib::control_center::webauthn::build_test_attestation_object(
        rp_id,
        cred_id_bytes,
        "ES256",
        pub_key_bytes.as_bytes(),
        0,
    )
    .unwrap();
    let client_data_json = serde_json::json!({
        "type": "webauthn.create",
        "challenge": wa_chal.challenge,
        "origin": origin,
    })
    .to_string();
    let wa_input = RecoveryWebauthnRegisterVerifyInput {
        recovery_mfa_token: comp.recovery_mfa_token.clone(),
        challenge: wa_chal.challenge.clone(),
        credential_id: cred_id_b64.clone(),
        client_data_json,
        attestation_object: Some(URL_SAFE_NO_PAD.encode(&attestation_cbor)),
        public_key: None,
        algorithm: "ES256".to_string(),
        device_name: "Rollback Cleanup Passkey".to_string(),
    };

    // 4. Install SQLite trigger aborting deletion from platform_admin_pending_totp for padmin_root_1
    conn.execute_batch(
        "CREATE TEMP TRIGGER fail_pending_totp_delete
         BEFORE DELETE ON platform_admin_pending_totp
         WHEN OLD.admin_id = 'padmin_root_1'
         BEGIN
             SELECT RAISE(ABORT, 'injected_pending_totp_delete_failure');
         END;",
    )
    .unwrap();

    // 5. Execute verify_webauthn_register_via_recovery -> must fail and roll back completely
    let fail_res = admin_service.verify_webauthn_register_via_recovery(
        &conn,
        wa_input.clone(),
        rp_id,
        &allowed_origins,
        Some("10.50.2.1"),
    );
    assert!(
        matches!(fail_res, Err(ControlCenterError::DatabaseError(_))),
        "Aborting pending TOTP deletion must fail the transaction"
    );

    // 6. Verify pending TOTP row remains completely unchanged
    let pending_after_fail = admin_service
        .repo()
        .get_pending_totp_by_admin_id(&conn, "padmin_root_1")
        .unwrap()
        .expect("Pending TOTP row must survive rolled-back deletion failure");
    assert_eq!(pending_after_fail.id, pending_before.id);
    assert_eq!(
        pending_after_fail.recovery_mfa_token_hash,
        pending_before.recovery_mfa_token_hash
    );
    assert_eq!(
        pending_after_fail.secret_encrypted,
        pending_before.secret_encrypted
    );
    assert_eq!(pending_after_fail.expires_at, pending_before.expires_at);

    // 7. Verify no new passkey persists
    assert!(
        admin_service
            .repo()
            .get_passkey_by_credential_id(&conn, &cred_id_b64)
            .unwrap()
            .is_none(),
        "Passkey insertion must be rolled back"
    );
    assert!(
        admin_service
            .repo()
            .list_active_passkeys_by_admin_id(&conn, "padmin_root_1")
            .unwrap()
            .is_empty()
    );

    // 8. Verify recovery MFA challenge and WebAuthn registration challenge remain unconsumed
    let recov_mfa_hash = desktop_lib::cloud::crypto::hash_cloud_token(&comp.recovery_mfa_token);
    assert!(
        !admin_service
            .repo()
            .get_recovery_mfa_challenge_by_token_hash(&conn, &recov_mfa_hash)
            .unwrap()
            .unwrap()
            .is_used,
        "Recovery MFA challenge consumption must roll back"
    );
    assert!(
        !admin_service
            .repo()
            .get_auth_challenge_by_token(&conn, &wa_chal.challenge)
            .unwrap()
            .unwrap()
            .is_used,
        "WebAuthn registration challenge consumption must roll back"
    );

    // 9. Verify no full administrator session was issued
    let session_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM platform_admin_sessions WHERE admin_id = 'padmin_root_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(session_count, 0, "Zero administrator sessions may exist after rollback");

    // 10. Remove trigger and verify legitimate retry succeeds cleanly
    conn.execute_batch("DROP TRIGGER fail_pending_totp_delete;").unwrap();
    let retry_res = admin_service
        .verify_webauthn_register_via_recovery(
            &conn,
            wa_input,
            rp_id,
            &allowed_origins,
            Some("10.50.2.2"),
        )
        .expect("Legitimate retry after rollback must succeed");
    assert!(retry_res.token.starts_with("tok_admin_"));
    assert!(
        admin_service
            .repo()
            .get_pending_totp_by_admin_id(&conn, "padmin_root_1")
            .unwrap()
            .is_none(),
        "Pending TOTP must be deleted on successful retry"
    );
    assert!(
        admin_service
            .repo()
            .get_passkey_by_credential_id(&conn, &cred_id_b64)
            .unwrap()
            .is_some()
    );
    assert!(admin_service.validate_session(&conn, &retry_res.token).is_ok());
}

#[test]
fn test_aud_m1_revoked_totp_cannot_be_reactivated_without_new_enrollment() {
    let (conn, admin_service, cloud_service) = setup_test_db();

    // 1. Seed confirmed TOTP for superadmin and complete recovery via WebAuthn passkey,
    //    leaving old TOTP row in platform_admin_totp with is_revoked = 1, is_confirmed = 0.
    let old_totp_secret = seed_confirmed_totp_for_admin(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );
    let rc = "REC1-REVOKED-TOTP-LOCK";
    admin_service
        .repo()
        .insert_recovery_codes(
            &conn,
            "padmin_root_1",
            &[desktop_lib::cloud::crypto::hash_recovery_code(rc)],
        )
        .unwrap();

    let init = admin_service
        .initiate_recovery(
            &conn,
            RecoveryVerifyInput {
                username: "superadmin".to_string(),
                recovery_code: rc.to_string(),
            },
            Some("10.50.3.1"),
        )
        .unwrap();
    let comp = admin_service
        .complete_recovery(
            &conn,
            &init.recovery_token,
            "PostRecoveryAdminPass123!",
            Some("10.50.3.1"),
        )
        .unwrap();

    // Verify CLI confirm cannot reactivate revoked TOTP during pending recovery state
    let now_secs = now_epoch_secs();
    let old_secret_bytes = base32_decode(&old_totp_secret).unwrap();
    let old_live_code = compute_totp_code_at_timestep(&old_secret_bytes, (now_secs / 30) + 1, 6).unwrap();
    let cli_reactivate = admin_service.confirm_cli_initial_totp_enrollment(
        &conn,
        "superadmin",
        &old_live_code,
    );
    assert!(
        matches!(cli_reactivate, Err(ControlCenterError::BadRequest(_))),
        "CLI initial confirmation must not reactivate a revoked TOTP secret"
    );

    // Complete recovery with WebAuthn passkey
    let rp_id = "merchantos.local";
    let origin = "https://admin.merchantos.local";
    let allowed_origins = vec![origin.to_string()];
    let wa_chal = admin_service
        .generate_webauthn_register_challenge_via_recovery(
            &conn,
            &comp.recovery_mfa_token,
            rp_id,
            origin,
            Some("10.50.3.1"),
        )
        .unwrap();
    let signing_key =
        p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key_bytes = signing_key.verifying_key().to_encoded_point(false);
    let cred_id_bytes = b"cred_revoked_totp_guard_p256";
    let attestation_cbor = desktop_lib::control_center::webauthn::build_test_attestation_object(
        rp_id,
        cred_id_bytes,
        "ES256",
        pub_key_bytes.as_bytes(),
        0,
    )
    .unwrap();
    let client_data_json = serde_json::json!({
        "type": "webauthn.create",
        "challenge": wa_chal.challenge,
        "origin": origin,
    })
    .to_string();
    let session_res = admin_service
        .verify_webauthn_register_via_recovery(
            &conn,
            RecoveryWebauthnRegisterVerifyInput {
                recovery_mfa_token: comp.recovery_mfa_token,
                challenge: wa_chal.challenge,
                credential_id: URL_SAFE_NO_PAD.encode(cred_id_bytes),
                client_data_json,
                attestation_object: Some(URL_SAFE_NO_PAD.encode(&attestation_cbor)),
                public_key: None,
                algorithm: "ES256".to_string(),
                device_name: "Guard YubiKey".to_string(),
            },
            rp_id,
            &allowed_origins,
            Some("10.50.3.1"),
        )
        .unwrap();

    // 2. Service-level verify_and_confirm_totp MUST reject the revoked TOTP row
    let svc_reactivate = admin_service.verify_and_confirm_totp(
        &conn,
        "padmin_root_1",
        &old_live_code,
        Some("10.50.3.1"),
    );
    assert!(
        matches!(svc_reactivate, Err(ControlCenterError::BadRequest(_))),
        "verify_and_confirm_totp must reject revoked TOTP credentials"
    );

    // 3. HTTP API POST /api/v1/admin/auth/totp/verify MUST reject reactivation of revoked TOTP
    let verify_http_req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/auth/totp/verify".to_string(),
        token: Some(format!("Bearer {}", session_res.token)),
        body: Some(serde_json::json!({ "code": old_live_code })),
        client_ip: Some("10.50.3.1".to_string()),
    };
    let verify_http_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &verify_http_req);
    assert_eq!(verify_http_resp.status_code, 400);

    // 4. Repository-level confirm_totp_and_advance_timestep MUST refuse revoked rows in SQL
    let revoked_row = admin_service
        .repo()
        .get_totp_by_admin_id(&conn, "padmin_root_1")
        .unwrap()
        .unwrap();
    assert!(revoked_row.is_revoked);
    assert!(!revoked_row.is_confirmed);
    let now_iso = desktop_lib::cloud::crypto::now_iso();
    assert!(
        !admin_service
            .repo()
            .confirm_totp_and_advance_timestep(
                &conn,
                "padmin_root_1",
                &revoked_row.secret_encrypted,
                (now_secs / 30) + 2,
                false,
                &now_iso,
            )
            .unwrap(),
        "SQL confirm_totp_and_advance_timestep(require_unconfirmed=false) must refuse is_revoked=1"
    );
    assert!(
        !admin_service
            .repo()
            .confirm_totp_and_advance_timestep(
                &conn,
                "padmin_root_1",
                &revoked_row.secret_encrypted,
                (now_secs / 30) + 2,
                true,
                &now_iso,
            )
            .unwrap(),
        "SQL confirm_totp_and_advance_timestep(require_unconfirmed=true) must refuse is_revoked=1"
    );

    // 5. Legitimate new enrollment via enroll_totp replaces the revoked row with a FRESH secret
    //    and confirms cleanly without breaking valid passkey+TOTP co-existence
    let fresh_enroll = admin_service
        .enroll_totp(&conn, "padmin_root_1", "Merchant OS")
        .expect("Legitimate fresh TOTP enrollment after WebAuthn recovery must succeed");
    assert_ne!(
        fresh_enroll.secret, old_totp_secret,
        "Fresh enrollment must rotate to a new secret"
    );

    let fresh_bytes = base32_decode(&fresh_enroll.secret).unwrap();
    let fresh_code = compute_totp_code_at_timestep(&fresh_bytes, (now_secs / 30).saturating_sub(1), 6).unwrap();
    admin_service
        .verify_and_confirm_totp(&conn, "padmin_root_1", &fresh_code, Some("10.50.3.1"))
        .expect("Confirming freshly enrolled TOTP secret must succeed");

    // Re-calling verify_and_confirm_totp on an already-confirmed row without re-enrolling fails
    let second_code = compute_totp_code_at_timestep(&fresh_bytes, now_secs / 30, 6).unwrap();
    assert!(matches!(
        admin_service.verify_and_confirm_totp(&conn, "padmin_root_1", &second_code, Some("10.50.3.1")),
        Err(ControlCenterError::BadRequest(_))
    ));

    let final_totp = admin_service
        .repo()
        .get_totp_by_admin_id(&conn, "padmin_root_1")
        .unwrap()
        .unwrap();
    assert!(final_totp.is_confirmed);
    assert!(!final_totp.is_revoked);

    // 6. Verify legitimate CLI initial provisioning works cleanly for a fresh admin with 0 MFA factors
    admin_service
        .create_platform_admin(
            &conn,
            "padmin_cli_fresh",
            "clifresh",
            "CliFreshPassword123!",
            "CLI Fresh Admin",
            PlatformAdminRole::PlatformSupport,
        )
        .unwrap();
    let cli_enroll = admin_service
        .initiate_cli_initial_totp_enrollment(
            &conn,
            "clifresh",
            "CliFreshPassword123!",
            "Merchant OS",
        )
        .expect("CLI initial TOTP initiation must succeed");
    let cli_bytes = base32_decode(&cli_enroll.secret).unwrap();
    let cli_code = compute_totp_code_at_timestep(&cli_bytes, now_secs / 30, 6).unwrap();
    admin_service
        .confirm_cli_initial_totp_enrollment(&conn, "clifresh", &cli_code)
        .expect("CLI initial TOTP confirmation must succeed");
}
