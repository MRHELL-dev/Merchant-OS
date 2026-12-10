use argon2::password_hash::rand_core::OsRng;
use ed25519_dalek::SigningKey;
use rusqlite::Connection;
use std::sync::{Arc, Mutex};
use std::thread;

use desktop_lib::cloud::api::CloudApiRouter;
use desktop_lib::cloud::crypto;
use desktop_lib::cloud::models::*;
use desktop_lib::cloud::service::CloudService;
use desktop_lib::control_center::models::*;
use desktop_lib::control_center::service::ControlCenterService;
use desktop_lib::db::migration::run_sync_migrations;

// ================================================================================================
// TEST FIXTURES & HELPERS
// ================================================================================================

fn setup_test_db() -> (Connection, ControlCenterService, CloudService) {
    let mut conn = Connection::open_in_memory().expect("Open in-memory SQLite DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_sync_migrations(&mut conn).expect("Run full migrations through V12");

    let admin_service = ControlCenterService::new();
    let cloud_service = CloudService::new();

    // Seed Root Platform Administrator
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

    // Seed Platform Support Staff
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

fn get_admin_context(
    conn: &Connection,
    admin_service: &ControlCenterService,
    username: &str,
    password: &str,
) -> PlatformAdminSessionContext {
    use ed25519_dalek::Signer as _;
    use sha2::{Digest, Sha256};

    let admin = admin_service
        .repo()
        .get_platform_admin_by_username(conn, &username.trim().to_lowercase())
        .expect("Query admin")
        .expect("Admin must exist");
    let signing_key = SigningKey::from_bytes(&[0x43u8; 32]);
    let cred_id = format!("cred_boot_mfa_{}", admin.id);
    let current_count = match admin_service
        .repo()
        .get_passkey_by_credential_id(conn, &cred_id)
        .expect("Lookup passkey")
    {
        Some(pk) => pk.sign_count,
        None => {
            admin_service
                .repo()
                .create_passkey(
                    conn,
                    &desktop_lib::control_center::models::PlatformAdminPasskey {
                        id: format!("pk_boot_mfa_{}", admin.id),
                        admin_id: admin.id.clone(),
                        credential_id: cred_id.clone(),
                        public_key: hex::encode(signing_key.verifying_key().to_bytes()),
                        algorithm: "EdDSA".to_string(),
                        sign_count: 0,
                        device_name: "Test Fixture Passkey".to_string(),
                        created_at: desktop_lib::cloud::crypto::now_iso(),
                        last_used_at: None,
                        is_revoked: false,
                        revoked_at: None,
                    },
                )
                .expect("Seed test passkey");
            0
        }
    };

    let preauth = admin_service
        .login(
            conn,
            PlatformAdminLoginInput {
                username: username.to_string(),
                password: password.to_string(),
            },
            None,
        )
        .expect("Stage A password login");

    let challenge_resp = admin_service
        .generate_webauthn_login_challenge(
            conn,
            &preauth.preauth_token,
            "merchantos.local",
            "https://admin.merchantos.local",
            None,
        )
        .expect("Stage B WebAuthn challenge");

    let client_data_json = serde_json::json!({
        "type": "webauthn.get",
        "challenge": challenge_resp.challenge,
        "origin": "https://admin.merchantos.local",
    })
    .to_string();
    let mut auth_data = Vec::new();
    auth_data.extend_from_slice(&Sha256::digest(b"merchantos.local"));
    auth_data.push(0x01);
    auth_data.extend_from_slice(&(current_count + 1).to_be_bytes());
    let mut signed = auth_data.clone();
    signed.extend_from_slice(&Sha256::digest(client_data_json.as_bytes()));
    let sig = signing_key.sign(&signed);

    let login_resp = admin_service
        .verify_webauthn_login(
            conn,
            desktop_lib::control_center::models::WebauthnLoginVerifyInput {
                preauth_token: Some(preauth.preauth_token),
                challenge: challenge_resp.challenge,
                credential_id: cred_id,
                client_data_json,
                authenticator_data: hex::encode(&auth_data),
                signature: hex::encode(sig.to_bytes()),
            },
            "merchantos.local",
            &["https://admin.merchantos.local".to_string()],
            None,
        )
        .expect("Stage B WebAuthn MFA login");

    admin_service
        .validate_session(conn, &login_resp.token)
        .expect("Validate admin session")
}

fn generate_ed25519_public_key() -> String {
    use argon2::password_hash::rand_core::RngCore;
    let mut seed = [0u8; 32];
    OsRng.fill_bytes(&mut seed);
    let signing_key = SigningKey::from_bytes(&seed);
    hex::encode(signing_key.verifying_key().to_bytes())
}

// ================================================================================================
// TESTS
// ================================================================================================

/// Test 1: Authorized bootstrap issuance during merchant provisioning.
/// Platform admin provisions a merchant account. A 256-bit bootstrap token and challenge are issued.
/// Only the token hash is stored in the database.
#[test]
fn test_authorized_bootstrap_issuance() {
    let (conn, admin_service, _cloud_service) = setup_test_db();
    let admin_ctx = get_admin_context(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    let prov = admin_service
        .provision_merchant_account(
            &conn,
            &admin_ctx,
            ProvisionMerchantAccountInput {
                merchant_name: "Apex Electronics".to_string(),
                business_name: Some("Apex Store #1".to_string()),
                merchant_account_id: Some("cma_apex".to_string()),
                business_id: Some("cbiz_apex".to_string()),
                
                owner_user_id: Some("usr_apex_owner".to_string()),
                owner_password: None,
            },
            None,
        )
        .expect("Provision merchant account");

    let token = prov.bootstrap_token.expect("Bootstrap token returned");
    assert!(token.starts_with("tok_boot_"));
    assert_eq!(token.len(), 73); // "tok_boot_" (9) + 64 hex chars = 73

    let challenge = prov
        .bootstrap_challenge
        .expect("Bootstrap challenge returned");
    assert_eq!(challenge.merchant_account_id, "cma_apex");
    assert_eq!(challenge.business_id, "cbiz_apex");
    assert_eq!(challenge.owner_user_id, "usr_apex_owner");
    assert_eq!(challenge.status, CloudBootstrapChallengeStatus::Pending);

    // Verify database record: Plaintext token is NEVER persisted
    let (db_token_hash, db_salt): (String, String) = conn
        .query_row(
            "SELECT token_hash, salt FROM cloud_bootstrap_challenges WHERE merchant_account_id = ?1",
            rusqlite::params!["cma_apex"],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("Query challenge");

    assert_ne!(db_token_hash, token);
    assert_eq!(
        db_token_hash,
        crypto::hash_bootstrap_token(&token, &db_salt)
    );
}

/// Test 2: Unauthorized issuance rejected.
/// PLATFORM_SUPPORT role and unauthenticated callers cannot provision or issue bootstrap tokens.
#[test]
fn test_unauthorized_issuance_rejected() {
    let (conn, admin_service, _cloud_service) = setup_test_db();
    let support_ctx =
        get_admin_context(&conn, &admin_service, "supportuser", "SupportPassword123!");

    // 1. Support role cannot provision merchant account
    let prov_err = admin_service.provision_merchant_account(
        &conn,
        &support_ctx,
        ProvisionMerchantAccountInput {
            merchant_name: "Forbidden Retail".to_string(),
            business_name: None,
            merchant_account_id: None,
            business_id: None,
            
                owner_user_id: None,
                owner_password: None,
        },
        None,
    );
    assert!(prov_err.is_err());
    assert_eq!(prov_err.unwrap_err().http_status_code(), 403);

    // 2. Support role cannot re-issue bootstrap authorization
    let issue_err = admin_service.issue_bootstrap_authorization(
        &conn,
        &support_ctx,
        "cma_some_merchant",
        None,
        None,
    );
    assert!(issue_err.is_err());
    assert_eq!(issue_err.unwrap_err().http_status_code(), 403);

    // 3. Unauthenticated request via router rejected
    let req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/admin/merchants/cma_some_merchant/bootstrap".to_string(),
        token: None,
        body: None,
        client_ip: None,
    };
    let resp = CloudApiRouter::dispatch(&conn, &CloudService::new(), &req);
    assert_eq!(resp.status_code, 401);
}

/// Test 3: Bootstrap authorization is bound to the target merchant, business, and owner.
#[test]
fn test_bootstrap_authorization_binding() {
    let (conn, admin_service, _cloud_service) = setup_test_db();
    let admin_ctx = get_admin_context(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    let prov = admin_service
        .provision_merchant_account(
            &conn,
            &admin_ctx,
            ProvisionMerchantAccountInput {
                merchant_name: "Bound Merchant".to_string(),
                business_name: Some("Bound Store".to_string()),
                merchant_account_id: Some("cma_bound".to_string()),
                business_id: Some("cbiz_bound".to_string()),
                
                owner_user_id: Some("usr_bound_owner".to_string()),
                owner_password: None,
            },
            None,
        )
        .expect("Provision merchant");

    let chal = prov.bootstrap_challenge.unwrap();
    assert_eq!(chal.merchant_account_id, "cma_bound");
    assert_eq!(chal.business_id, "cbiz_bound");
    assert_eq!(chal.owner_user_id, "usr_bound_owner");

    // Re-issuance preserves the bound primary business and owner
    let reissued = admin_service
        .issue_bootstrap_authorization(&conn, &admin_ctx, "cma_bound", Some(3600), None)
        .expect("Re-issue bootstrap authorization");

    assert_eq!(reissued.challenge.merchant_account_id, "cma_bound");
    assert_eq!(reissued.challenge.business_id, "cbiz_bound");
    assert_eq!(reissued.challenge.owner_user_id, "usr_bound_owner");
}

/// Test 4: Wrong-merchant claim rejected.
/// Token for Merchant A cannot be claimed against Merchant B.
#[test]
fn test_wrong_merchant_claim_rejected() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let admin_ctx = get_admin_context(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    let prov_a = admin_service
        .provision_merchant_account(
            &conn,
            &admin_ctx,
            ProvisionMerchantAccountInput {
                merchant_name: "Merchant A".to_string(),
                business_name: None,
                merchant_account_id: Some("cma_alpha".to_string()),
                business_id: None,
                
                owner_user_id: None,
                owner_password: None,
            },
            None,
        )
        .unwrap();

    let _prov_b = admin_service
        .provision_merchant_account(
            &conn,
            &admin_ctx,
            ProvisionMerchantAccountInput {
                merchant_name: "Merchant B".to_string(),
                business_name: None,
                merchant_account_id: Some("cma_beta".to_string()),
                business_id: None,
                
                owner_user_id: None,
                owner_password: None,
            },
            None,
        )
        .unwrap();

    let token_a = prov_a.bootstrap_token.unwrap();
    let public_key = generate_ed25519_public_key();

    // Attempt to claim Token A using Merchant B's account ID
    let claim_err = cloud_service.claim_bootstrap_device_enrollment(
        &conn,
        ClaimBootstrapInput {
            token: token_a.clone(),
            merchant_account_id: Some("cma_beta".to_string()),
            device_name: "Attacker Terminal".to_string(),
            device_type: CloudDeviceType::Desktop,
            public_key,
        },
        None,
    );

    assert!(claim_err.is_err());
    assert_eq!(claim_err.unwrap_err().http_status_code(), 401);

    // Verify Merchant A's challenge remains intact and PENDING
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_bootstrap_challenges WHERE merchant_account_id = 'cma_alpha' AND status = 'PENDING'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
}

/// Test 5: Invalid token rejected.
/// Altered, truncated, or forged token is rejected.
#[test]
fn test_invalid_token_rejected() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let admin_ctx = get_admin_context(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    let prov = admin_service
        .provision_merchant_account(
            &conn,
            &admin_ctx,
            ProvisionMerchantAccountInput {
                merchant_name: "Test Store".to_string(),
                business_name: None,
                merchant_account_id: Some("cma_store".to_string()),
                business_id: None,
                
                owner_user_id: None,
                owner_password: None,
            },
            None,
        )
        .unwrap();

    let _valid_token = prov.bootstrap_token.unwrap();
    let fake_token = format!("tok_boot_{}", "0".repeat(64));
    let public_key = generate_ed25519_public_key();

    let res = cloud_service.claim_bootstrap_device_enrollment(
        &conn,
        ClaimBootstrapInput {
            token: fake_token,
            merchant_account_id: Some("cma_store".to_string()),
            device_name: "POS 1".to_string(),
            device_type: CloudDeviceType::Desktop,
            public_key,
        },
        None,
    );

    assert!(res.is_err());
    assert_eq!(res.unwrap_err().http_status_code(), 401);
}

/// Test 6: Expired token rejected.
#[test]
fn test_expired_token_rejected() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let admin_ctx = get_admin_context(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    let prov = admin_service
        .provision_merchant_account(
            &conn,
            &admin_ctx,
            ProvisionMerchantAccountInput {
                merchant_name: "Expiring Store".to_string(),
                business_name: None,
                merchant_account_id: Some("cma_expire".to_string()),
                business_id: None,
                
                owner_user_id: None,
                owner_password: None,
            },
            None,
        )
        .unwrap();

    let token = prov.bootstrap_token.unwrap();
    let challenge = prov.bootstrap_challenge.unwrap();

    // Manually expire the challenge in the database
    conn.execute(
        "UPDATE cloud_bootstrap_challenges SET expires_at = '2020-01-01T00:00:00Z' WHERE id = ?1",
        rusqlite::params![challenge.id],
    )
    .unwrap();

    let public_key = generate_ed25519_public_key();
    let res = cloud_service.claim_bootstrap_device_enrollment(
        &conn,
        ClaimBootstrapInput {
            token,
            merchant_account_id: Some("cma_expire".to_string()),
            device_name: "POS 1".to_string(),
            device_type: CloudDeviceType::Desktop,
            public_key,
        },
        None,
    );

    assert!(res.is_err());
    assert_eq!(res.unwrap_err().http_status_code(), 401);
}

/// Test 7: Successfully consumed token cannot be reused (one-time use).
#[test]
fn test_consumed_token_cannot_be_reused() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let admin_ctx = get_admin_context(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    let prov = admin_service
        .provision_merchant_account(
            &conn,
            &admin_ctx,
            ProvisionMerchantAccountInput {
                merchant_name: "One-Time Store".to_string(),
                business_name: None,
                merchant_account_id: Some("cma_onetime".to_string()),
                business_id: None,
                
                owner_user_id: None,
                owner_password: None,
            },
            None,
        )
        .unwrap();

    let token = prov.bootstrap_token.unwrap();
    let pk_1 = generate_ed25519_public_key();
    let pk_2 = generate_ed25519_public_key();

    // First claim succeeds
    let claim_1 = cloud_service.claim_bootstrap_device_enrollment(
        &conn,
        ClaimBootstrapInput {
            token: token.clone(),
            merchant_account_id: Some("cma_onetime".to_string()),
            device_name: "Terminal 1".to_string(),
            device_type: CloudDeviceType::Desktop,
            public_key: pk_1,
        },
        None,
    );
    assert!(claim_1.is_ok());

    // Replay attempt fails
    let claim_2 = cloud_service.claim_bootstrap_device_enrollment(
        &conn,
        ClaimBootstrapInput {
            token,
            merchant_account_id: Some("cma_onetime".to_string()),
            device_name: "Terminal 2".to_string(),
            device_type: CloudDeviceType::Desktop,
            public_key: pk_2,
        },
        None,
    );
    assert!(claim_2.is_err());
}

/// Test 8: Concurrent claims permit at most one successful consumption.
#[test]
fn test_concurrent_claims_single_success() {
    let (conn, admin_service, _cloud_service) = setup_test_db();
    let admin_ctx = get_admin_context(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    let prov = admin_service
        .provision_merchant_account(
            &conn,
            &admin_ctx,
            ProvisionMerchantAccountInput {
                merchant_name: "Concurrency Test Store".to_string(),
                business_name: None,
                merchant_account_id: Some("cma_concurrent".to_string()),
                business_id: None,
                
                owner_user_id: None,
                owner_password: None,
            },
            None,
        )
        .unwrap();

    let token = prov.bootstrap_token.unwrap();
    let shared_conn = Arc::new(Mutex::new(conn));
    let mut handles = Vec::new();

    for i in 0..4 {
        let conn_clone = Arc::clone(&shared_conn);
        let token_clone = token.clone();
        let pk = generate_ed25519_public_key();

        handles.push(thread::spawn(move || {
            let service = CloudService::new();
            let c = conn_clone.lock().unwrap();
            service.claim_bootstrap_device_enrollment(
                &c,
                ClaimBootstrapInput {
                    token: token_clone,
                    merchant_account_id: Some("cma_concurrent".to_string()),
                    device_name: format!("Terminal Race {}", i),
                    device_type: CloudDeviceType::Desktop,
                    public_key: pk,
                },
                None,
            )
        }));
    }

    let mut success_count = 0;
    let mut failure_count = 0;

    for h in handles {
        let res = h.join().unwrap();
        if res.is_ok() {
            success_count += 1;
        } else {
            failure_count += 1;
        }
    }

    assert_eq!(
        success_count, 1,
        "Exactly one concurrent claim must succeed"
    );
    assert_eq!(failure_count, 3, "All other concurrent claims must fail");

    // Verify database has exactly 1 enrolled device
    let c = shared_conn.lock().unwrap();
    let dev_count: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM cloud_devices WHERE merchant_account_id = 'cma_concurrent'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(dev_count, 1);
}

/// Test 9: Database failure rolls back all related records.
#[test]
fn test_database_failure_rolls_back() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let admin_ctx = get_admin_context(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    let prov = admin_service
        .provision_merchant_account(
            &conn,
            &admin_ctx,
            ProvisionMerchantAccountInput {
                merchant_name: "Rollback Store".to_string(),
                business_name: None,
                merchant_account_id: Some("cma_rollback".to_string()),
                business_id: None,
                
                owner_user_id: None,
                owner_password: None,
            },
            None,
        )
        .unwrap();

    let token = prov.bootstrap_token.unwrap();
    let challenge = prov.bootstrap_challenge.unwrap();

    // Simulate database corruption / impossible state by deleting the primary business
    conn.execute(
        "DELETE FROM cloud_businesses WHERE id = ?1",
        rusqlite::params![challenge.business_id],
    )
    .unwrap();

    let pk = generate_ed25519_public_key();
    let res = cloud_service.claim_bootstrap_device_enrollment(
        &conn,
        ClaimBootstrapInput {
            token,
            merchant_account_id: Some("cma_rollback".to_string()),
            device_name: "Failed Terminal".to_string(),
            device_type: CloudDeviceType::Desktop,
            public_key: pk,
        },
        None,
    );

    assert!(res.is_err());

    // Verify no device was partially enrolled
    let dev_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_devices WHERE merchant_account_id = 'cma_rollback'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(dev_count, 0);
}

/// Test 10: Audit-log failure rolls back the associated state changes.
/// If writing the authoritative audit log fails, the device is not enrolled and challenge is not consumed.
#[test]
fn test_audit_log_failure_rolls_back_enrollment() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let admin_ctx = get_admin_context(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    let prov = admin_service
        .provision_merchant_account(
            &conn,
            &admin_ctx,
            ProvisionMerchantAccountInput {
                merchant_name: "Audit Fail Store".to_string(),
                business_name: None,
                merchant_account_id: Some("cma_audit_fail".to_string()),
                business_id: None,
                
                owner_user_id: None,
                owner_password: None,
            },
            None,
        )
        .unwrap();

    let token = prov.bootstrap_token.unwrap();
    let pk = generate_ed25519_public_key();

    // Install a trigger that aborts audit log insertion for DEVICE_BOOTSTRAPPED
    conn.execute(
        "CREATE TRIGGER abort_bootstrap_audit BEFORE INSERT ON cloud_audit_logs
         WHEN NEW.action = 'DEVICE_BOOTSTRAPPED'
         BEGIN
             SELECT RAISE(ABORT, 'Simulated audit log insertion failure');
         END;",
        [],
    )
    .unwrap();

    let claim_res = cloud_service.claim_bootstrap_device_enrollment(
        &conn,
        ClaimBootstrapInput {
            token,
            merchant_account_id: Some("cma_audit_fail".to_string()),
            device_name: "Aborted POS".to_string(),
            device_type: CloudDeviceType::Desktop,
            public_key: pk,
        },
        None,
    );

    assert!(claim_res.is_err(), "Claim must fail if audit log fails");

    // Verify atomic rollback: No device was enrolled
    let dev_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_devices WHERE merchant_account_id = 'cma_audit_fail'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(dev_count, 0);

    // Verify atomic rollback: Challenge remains PENDING
    let chal_status: String = conn
        .query_row(
            "SELECT status FROM cloud_bootstrap_challenges WHERE merchant_account_id = 'cma_audit_fail'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(chal_status, "PENDING");
}

/// Test 11: Existing enrolled public keys cannot be silently overwritten.
#[test]
fn test_enrolled_public_key_cannot_be_overwritten() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let admin_ctx = get_admin_context(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    let prov_1 = admin_service
        .provision_merchant_account(
            &conn,
            &admin_ctx,
            ProvisionMerchantAccountInput {
                merchant_name: "Store 1".to_string(),
                business_name: None,
                merchant_account_id: Some("cma_store_1".to_string()),
                business_id: None,
                
                owner_user_id: None,
                owner_password: None,
            },
            None,
        )
        .unwrap();

    let prov_2 = admin_service
        .provision_merchant_account(
            &conn,
            &admin_ctx,
            ProvisionMerchantAccountInput {
                merchant_name: "Store 2".to_string(),
                business_name: None,
                merchant_account_id: Some("cma_store_2".to_string()),
                business_id: None,
                
                owner_user_id: None,
                owner_password: None,
            },
            None,
        )
        .unwrap();

    let shared_pk = generate_ed25519_public_key();

    // First enrollment succeeds with shared_pk
    let res_1 = cloud_service.claim_bootstrap_device_enrollment(
        &conn,
        ClaimBootstrapInput {
            token: prov_1.bootstrap_token.unwrap(),
            merchant_account_id: Some("cma_store_1".to_string()),
            device_name: "Store 1 Terminal".to_string(),
            device_type: CloudDeviceType::Desktop,
            public_key: shared_pk.clone(),
        },
        None,
    );
    assert!(res_1.is_ok());

    // Second enrollment with the SAME public key is rejected (Conflict)
    let res_2 = cloud_service.claim_bootstrap_device_enrollment(
        &conn,
        ClaimBootstrapInput {
            token: prov_2.bootstrap_token.unwrap(),
            merchant_account_id: Some("cma_store_2".to_string()),
            device_name: "Store 2 Terminal".to_string(),
            device_type: CloudDeviceType::Desktop,
            public_key: shared_pk,
        },
        None,
    );
    assert!(res_2.is_err());
    assert_eq!(res_2.unwrap_err().http_status_code(), 409);
}

/// Test 12: API router dispatches POST /api/v1/bootstrap/claim and admin endpoints.
#[test]
fn test_api_router_bootstrap_claim() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let admin_ctx = get_admin_context(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    let prov = admin_service
        .provision_merchant_account(
            &conn,
            &admin_ctx,
            ProvisionMerchantAccountInput {
                merchant_name: "Router Store".to_string(),
                business_name: None,
                merchant_account_id: Some("cma_router".to_string()),
                business_id: None,
                
                owner_user_id: None,
                owner_password: None,
            },
            None,
        )
        .unwrap();

    let token = prov.bootstrap_token.unwrap();
    let pk = generate_ed25519_public_key();

    let req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/bootstrap/claim".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "token": token,
            "merchantAccountId": "cma_router",
            "deviceName": "API Terminal",
            "deviceType": "DESKTOP",
            "publicKey": pk,
    })),
        client_ip: None,
    };

    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req);
    assert_eq!(resp.status_code, 200);
    assert!(resp.data.is_some());

    let val = resp.data.unwrap();
    assert_eq!(val["device"]["merchantAccountId"], "cma_router");
    assert_eq!(val["device"]["status"], "ACTIVE");
}

/// Test 13: Malformed public key is rejected before database execution.
#[test]
fn test_malformed_public_key_rejected() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let admin_ctx = get_admin_context(
        &conn,
        &admin_service,
        "superadmin",
        "SecureAdminPassword123!",
    );

    let prov = admin_service
        .provision_merchant_account(
            &conn,
            &admin_ctx,
            ProvisionMerchantAccountInput {
                merchant_name: "Malformed Key Store".to_string(),
                business_name: None,
                merchant_account_id: Some("cma_malformed".to_string()),
                business_id: None,
                
                owner_user_id: None,
                owner_password: None,
            },
            None,
        )
        .unwrap();

    let token = prov.bootstrap_token.unwrap();

    // 1. Non-hex characters
    let res1 = cloud_service.claim_bootstrap_device_enrollment(
        &conn,
        ClaimBootstrapInput {
            token: token.clone(),
            merchant_account_id: Some("cma_malformed".to_string()),
            device_name: "POS".to_string(),
            device_type: CloudDeviceType::Desktop,
            public_key: "zzzz".repeat(16),
        },
        None,
    );
    assert!(res1.is_err());
    assert_eq!(res1.unwrap_err().http_status_code(), 400);

    // 2. Wrong length (32 chars instead of 64 hex chars)
    let res2 = cloud_service.claim_bootstrap_device_enrollment(
        &conn,
        ClaimBootstrapInput {
            token,
            merchant_account_id: Some("cma_malformed".to_string()),
            device_name: "POS".to_string(),
            device_type: CloudDeviceType::Desktop,
            public_key: "a".repeat(32),
        },
        None,
    );
    assert!(res2.is_err());
    assert_eq!(res2.unwrap_err().http_status_code(), 400);
}
