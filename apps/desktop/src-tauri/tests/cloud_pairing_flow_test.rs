use ed25519_dalek::Signer;
use rusqlite::{params, Connection};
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

    (conn, admin_service, cloud_service)
}

fn login_admin_with_mfa(
    conn: &Connection,
    admin_service: &ControlCenterService,
    username: &str,
    password: &str,
) -> desktop_lib::control_center::models::PlatformAdminLoginResponse {
    use ed25519_dalek::Signer as _;
    use sha2::{Digest, Sha256};

    let admin = admin_service
        .repo()
        .get_platform_admin_by_username(conn, &username.trim().to_lowercase())
        .expect("Query admin")
        .expect("Admin must exist");
    let signing_key = ed25519_dalek::SigningKey::from_bytes(&[0x44u8; 32]);
    let cred_id = format!("cred_pair_mfa_{}", admin.id);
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
                        id: format!("pk_pair_mfa_{}", admin.id),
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

    admin_service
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
        .expect("Stage B WebAuthn MFA login")
}

fn provision_merchant_with_owner(
    conn: &Connection,
    admin_service: &ControlCenterService,
    cloud_service: &CloudService,
    merchant_id: &str,
    merchant_name: &str,
) -> (
    CloudMerchantAccount,
    CloudBusiness,
    CloudBusinessUser,
    CloudDevice,
    String,
    ed25519_dalek::SigningKey,
) {
    let login_resp = login_admin_with_mfa(conn, admin_service, "superadmin", "SecureAdminPassword123!");

    let admin_ctx = admin_service
        .validate_session(conn, &login_resp.token)
        .expect("Validate platform admin session");

    let prov = admin_service
        .provision_merchant_account(
            conn,
            &admin_ctx,
            ProvisionMerchantAccountInput {
                merchant_name: merchant_name.to_string(),
                business_name: None,
                merchant_account_id: Some(merchant_id.to_string()),
                business_id: None,
                owner_user_id: None,
                owner_password: Some("SecureOwnerPassword123!".to_string()),
            },
            None,
        )
        .expect("Provision merchant account");

    let (signing_key, public_key_hex) = crypto::generate_ed25519_keypair();
    let bootstrap_token = prov.bootstrap_token.expect("Must have bootstrap token");

    let claim_resp = cloud_service
        .claim_bootstrap_device_enrollment(
            conn,
            ClaimBootstrapInput {
                token: bootstrap_token,
                merchant_account_id: Some(merchant_id.to_string()),
                device_name: "Primary POS".to_string(),
                device_type: CloudDeviceType::Desktop,
                public_key: public_key_hex,
            },
            None,
        )
        .expect("Claim bootstrap enrollment");

    // Authenticate owner cryptographically with operator password
    let auth_resp = cloud_service
        .authenticate_operator_cryptographically(
            conn,
            merchant_id,
            &claim_resp.device.id,
            &signing_key,
            &claim_resp.owner_user_id,
            "SecureOwnerPassword123!",
        )
        .expect("Authenticate owner session cryptographically");

    (
        claim_resp.merchant_account,
        claim_resp.business,
        auth_resp.user,
        claim_resp.device,
        auth_resp.token,
        signing_key,
    )
}

fn seed_employee_with_session(
    conn: &Connection,
    cloud_service: &CloudService,
    merchant_id: &str,
    business_id: &str,
    device_id: &str,
    emp_user_id: &str,
) -> (CloudBusinessUser, String) {
    let emp = cloud_service
        .create_business_user_with_password(
            conn,
            &format!("cbu_{}", emp_user_id),
            merchant_id,
            business_id,
            emp_user_id,
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
            "SecureStaffPassword123!",
        )
        .expect("Create employee business user");

    let auth_resp = cloud_service
        .create_test_session(
            conn,
            merchant_id,
            business_id,
            &emp.id,
            device_id,
            CloudUserRole::Employee,
        )
        .expect("Authenticate employee session");

    (emp, auth_resp.token)
}

// ================================================================================================
// TESTS: STAGE 2.3B SECONDARY DEVICE PAIRING FLOW
// ================================================================================================

#[test]
fn test_device_pairing_request_success() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let (merchant, _, _, _, _, _) = provision_merchant_with_owner(
        &conn,
        &admin_service,
        &cloud_service,
        "cma_pair_1",
        "Pairing Store 1",
    );

    let resp = cloud_service
        .request_device_pairing(
            &conn,
            CloudPairingRequestInput {
                merchant_account_id: merchant.id.clone(),
                device_name: "Checkout 2".to_string(),
                device_type: Some(CloudDeviceType::Tablet),
            },
            None,
        )
        .expect("Request pairing must succeed");

    assert!(resp.pairing_challenge_id.starts_with("cpair_"));
    assert_eq!(resp.pairing_pin.len(), 6);
    assert!(resp.pairing_pin.chars().all(|c| c.is_ascii_digit()));
    assert!(resp.pairing_token.starts_with("tok_pair_"));
    assert_eq!(resp.pairing_token.len(), 73); // "tok_pair_" (9) + 64 hex = 73
}

#[test]
fn test_device_pairing_pin_lockout_after_max_attempts() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let (merchant, _, _, _, token, _) = provision_merchant_with_owner(
        &conn,
        &admin_service,
        &cloud_service,
        "cma_pair_lockout",
        "Lockout Store",
    );

    let pair_resp = cloud_service
        .request_device_pairing(
            &conn,
            CloudPairingRequestInput {
                merchant_account_id: merchant.id.clone(),
                device_name: "Secondary POS".to_string(),
                device_type: Some(CloudDeviceType::Desktop),
            },
            None,
        )
        .expect("Request pairing");

    let owner_ctx = cloud_service
        .validate_session(&conn, &token)
        .expect("Validate owner session");

    // Attempts 1 to 4: Fail with remaining attempts warning
    for attempt in 1..=4 {
        let err = cloud_service
            .approve_device_pairing(
                &conn,
                &owner_ctx,
                CloudPairingApproveInput {
                    pairing_challenge_id: pair_resp.pairing_challenge_id.clone(),
                    pairing_pin: "000000".to_string(), // Wrong PIN
                },
                None,
            )
            .unwrap_err();

        assert_eq!(err.http_status_code(), 401);
        let expected_remaining = 5 - attempt;
        assert!(
            err.to_string()
                .contains(&format!("{} attempts remaining", expected_remaining)),
            "Error should state remaining attempts: {}",
            err
        );
    }

    // 5th attempt: Locks out the challenge
    let err_lockout = cloud_service
        .approve_device_pairing(
            &conn,
            &owner_ctx,
            CloudPairingApproveInput {
                pairing_challenge_id: pair_resp.pairing_challenge_id.clone(),
                pairing_pin: "000000".to_string(),
            },
            None,
        )
        .unwrap_err();

    assert_eq!(err_lockout.http_status_code(), 401);
    assert!(err_lockout.to_string().contains("locked out"));

    // Subsequent attempt with correct PIN is now rejected because challenge is locked out
    let err_subsequent = cloud_service
        .approve_device_pairing(
            &conn,
            &owner_ctx,
            CloudPairingApproveInput {
                pairing_challenge_id: pair_resp.pairing_challenge_id.clone(),
                pairing_pin: pair_resp.pairing_pin.clone(),
            },
            None,
        )
        .unwrap_err();

    assert_eq!(err_subsequent.http_status_code(), 400);
}

#[test]
fn test_device_pairing_cross_account_isolation() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let (merchant_a, _, _, _, _, _) = provision_merchant_with_owner(
        &conn,
        &admin_service,
        &cloud_service,
        "cma_acct_a",
        "Store A",
    );
    let (_, _, _, _, token_b, _) = provision_merchant_with_owner(
        &conn,
        &admin_service,
        &cloud_service,
        "cma_acct_b",
        "Store B",
    );

    let pair_resp_a = cloud_service
        .request_device_pairing(
            &conn,
            CloudPairingRequestInput {
                merchant_account_id: merchant_a.id.clone(),
                device_name: "Terminal A2".to_string(),
                device_type: Some(CloudDeviceType::Terminal),
            },
            None,
        )
        .expect("Request pairing for account A");

    let owner_b_ctx = cloud_service
        .validate_session(&conn, &token_b)
        .expect("Validate owner B session");

    // Owner of Store B attempts to approve pairing for Store A
    let err = cloud_service
        .approve_device_pairing(
            &conn,
            &owner_b_ctx,
            CloudPairingApproveInput {
                pairing_challenge_id: pair_resp_a.pairing_challenge_id.clone(),
                pairing_pin: pair_resp_a.pairing_pin.clone(),
            },
            None,
        )
        .unwrap_err();

    assert_eq!(err.http_status_code(), 403);
    assert!(err.to_string().contains("different merchant account"));
}

#[test]
fn test_device_pairing_full_lifecycle_and_replay_prevention() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let (merchant, business, _, _, owner_token, _) = provision_merchant_with_owner(
        &conn,
        &admin_service,
        &cloud_service,
        "cma_lifecycle",
        "Lifecycle Store",
    );

    // 1. Device requests pairing
    let pair_resp = cloud_service
        .request_device_pairing(
            &conn,
            CloudPairingRequestInput {
                merchant_account_id: merchant.id.clone(),
                device_name: "Drive-thru Terminal".to_string(),
                device_type: Some(CloudDeviceType::Terminal),
            },
            None,
        )
        .expect("Request pairing");

    // 2. Attempting to claim before approval is rejected
    let (_, secondary_pub_key) = crypto::generate_ed25519_keypair();
    let err_premature = cloud_service
        .claim_device_pairing(
            &conn,
            CloudPairingClaimInput {
                pairing_challenge_id: pair_resp.pairing_challenge_id.clone(),
                pairing_token: pair_resp.pairing_token.clone(),
                public_key: secondary_pub_key.clone(),
            },
            None,
        )
        .unwrap_err();
    assert_eq!(err_premature.http_status_code(), 400);
    assert!(err_premature.to_string().contains("must be APPROVED"));

    // 3. Owner approves pairing
    let owner_ctx = cloud_service
        .validate_session(&conn, &owner_token)
        .expect("Validate owner session");
    let approve_resp = cloud_service
        .approve_device_pairing(
            &conn,
            &owner_ctx,
            CloudPairingApproveInput {
                pairing_challenge_id: pair_resp.pairing_challenge_id.clone(),
                pairing_pin: pair_resp.pairing_pin.clone(),
            },
            None,
        )
        .expect("Approve pairing");
    assert!(approve_resp.success);
    assert_eq!(approve_resp.status, CloudPairingChallengeStatus::Approved);

    // 4. Device claims pairing with its public key
    let claim_resp = cloud_service
        .claim_device_pairing(
            &conn,
            CloudPairingClaimInput {
                pairing_challenge_id: pair_resp.pairing_challenge_id.clone(),
                pairing_token: pair_resp.pairing_token.clone(),
                public_key: secondary_pub_key.clone(),
            },
            None,
        )
        .expect("Claim pairing must succeed");

    assert_eq!(claim_resp.device.merchant_account_id, merchant.id);
    assert_eq!(claim_resp.device.device_name, "Drive-thru Terminal");
    assert_eq!(claim_resp.device.device_type, CloudDeviceType::Terminal);
    assert_eq!(claim_resp.device.status, CloudDeviceStatus::Active);
    assert_eq!(
        claim_resp.device.public_key.as_deref(),
        Some(secondary_pub_key.as_str())
    );
    assert_eq!(claim_resp.business.id, business.id);

    // 5. Replay claim is rejected
    let err_replay = cloud_service
        .claim_device_pairing(
            &conn,
            CloudPairingClaimInput {
                pairing_challenge_id: pair_resp.pairing_challenge_id.clone(),
                pairing_token: pair_resp.pairing_token.clone(),
                public_key: secondary_pub_key,
            },
            None,
        )
        .unwrap_err();
    assert_eq!(err_replay.http_status_code(), 400);
}

// ================================================================================================
// TESTS: STAGE 2.3C CRYPTOGRAPHIC CHALLENGE-RESPONSE AUTHENTICATION
// ================================================================================================

#[test]
fn test_cryptographic_challenge_authentication_full_lifecycle() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let (merchant, _, user, device, _, signing_key) = provision_merchant_with_owner(
        &conn,
        &admin_service,
        &cloud_service,
        "cma_crypto_auth",
        "Crypto Auth Store",
    );

    // 1. Device requests challenge nonce
    let chal_resp = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request auth challenge must succeed");

    assert_eq!(chal_resp.challenge.len(), 64);
    assert!(chal_resp.challenge.chars().all(|c| c.is_ascii_hexdigit()));

    // 2. Construct canonical payload and sign with device's private key
    let timestamp = crypto::now_iso();
    let canonical = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal_resp.challenge,
        &timestamp,
    )
    .expect("Build canonical payload");

    let signature = signing_key.sign(canonical.as_bytes());
    let sig_hex = hex::encode(signature.to_bytes());

    // 3. Authenticate with challenge and signature
    let auth_resp = cloud_service
        .authenticate_with_challenge(
            &conn,
            CloudVerifyChallengeInput {
                merchant_account_id: merchant.id.clone(),
                device_id: device.id.clone(),
                challenge: chal_resp.challenge.clone(),
                timestamp,
                signature: sig_hex,
                user_id: user.id.clone(),
                password: Some("SecureOwnerPassword123!".to_string()),
            },
            None,
        )
        .expect("Authenticate with challenge must succeed");

    assert!(auth_resp.token.starts_with("tok_cloud_"));
    assert_eq!(auth_resp.device.id, device.id);
    assert_eq!(auth_resp.session.status, CloudSessionStatus::Active);

    // 4. Verify token works for API access
    let session_ctx = cloud_service
        .validate_session(&conn, &auth_resp.token)
        .expect("Validate session token");
    assert_eq!(session_ctx.device.id, device.id);
    assert_eq!(session_ctx.merchant_account.id, merchant.id);

    // 5. Replay attack: submitting the same challenge again must be rejected (single-use)
    let err_replay = cloud_service
        .authenticate_with_challenge(
            &conn,
            CloudVerifyChallengeInput {
                merchant_account_id: merchant.id.clone(),
                device_id: device.id.clone(),
                challenge: chal_resp.challenge,
                timestamp: crypto::now_iso(),
                signature: hex::encode(signature.to_bytes()),
                user_id: user.id.clone(),
                password: Some("SecureOwnerPassword123!".to_string()),
            },
            None,
        )
        .unwrap_err();

    assert_eq!(err_replay.http_status_code(), 401);
    assert!(err_replay.to_string().contains("already been consumed"));
}

#[test]
fn test_cryptographic_challenge_tampered_signature_rejected() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let (merchant, _, user, device, _, _) = provision_merchant_with_owner(
        &conn,
        &admin_service,
        &cloud_service,
        "cma_tamper",
        "Tamper Store",
    );

    let chal_resp = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");

    // Invalid signature (signed with an unrelated attacker key)
    let (attacker_key, _) = crypto::generate_ed25519_keypair();
    let timestamp = crypto::now_iso();
    let canonical = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal_resp.challenge,
        &timestamp,
    )
    .unwrap();

    let invalid_sig = attacker_key.sign(canonical.as_bytes());
    let invalid_sig_hex = hex::encode(invalid_sig.to_bytes());

    let err = cloud_service
        .authenticate_with_challenge(
            &conn,
            CloudVerifyChallengeInput {
                merchant_account_id: merchant.id,
                device_id: device.id,
                challenge: chal_resp.challenge,
                timestamp,
                signature: invalid_sig_hex,
                user_id: user.id,
                password: Some("SecureOwnerPassword123!".to_string()),
            },
            None,
        )
        .unwrap_err();

    assert_eq!(err.http_status_code(), 401);
    assert!(err.to_string().contains("verification failed"));
}

#[test]
fn test_cloud_api_router_pairing_and_challenge_routes() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let (merchant, _, user, device, owner_token, signing_key) = provision_merchant_with_owner(
        &conn,
        &admin_service,
        &cloud_service,
        "cma_router_pair",
        "Router Pair Store",
    );

    // 1. POST /api/v1/pairing/request
    let req_val = serde_json::json!({
        "merchantAccountId": merchant.id,
        "deviceName": "Counter Tablet",
        "deviceType": "TABLET"
    });
    let resp = CloudApiRouter::dispatch(
        &conn,
        &cloud_service,
        &CloudApiRequest {
            method: "POST".to_string(),
            path: "/api/v1/pairing/request".to_string(),
            token: None,
            body: Some(req_val),
            client_ip: None,
    },
    );
    assert_eq!(resp.status_code, 200);
    let pair_data = resp.data.unwrap();
    let challenge_id = pair_data["pairingChallengeId"]
        .as_str()
        .unwrap()
        .to_string();
    let pin = pair_data["pairingPin"].as_str().unwrap().to_string();
    let token = pair_data["pairingToken"].as_str().unwrap().to_string();

    // 2. POST /api/v1/pairing/approve
    let approve_val = serde_json::json!({
        "pairingChallengeId": challenge_id,
        "pairingPin": pin
    });
    let resp_approve = CloudApiRouter::dispatch(
        &conn,
        &cloud_service,
        &CloudApiRequest {
            method: "POST".to_string(),
            path: "/api/v1/pairing/approve".to_string(),
            token: Some(owner_token.clone()),
            body: Some(approve_val),
            client_ip: None,
    },
    );
    assert_eq!(resp_approve.status_code, 200);

    // 3. POST /api/v1/pairing/claim
    let (_, secondary_pub_key) = crypto::generate_ed25519_keypair();
    let claim_val = serde_json::json!({
        "pairingChallengeId": challenge_id,
        "pairingToken": token,
        "publicKey": secondary_pub_key
    });
    let resp_claim = CloudApiRouter::dispatch(
        &conn,
        &cloud_service,
        &CloudApiRequest {
            method: "POST".to_string(),
            path: "/api/v1/pairing/claim".to_string(),
            token: None,
            body: Some(claim_val),
            client_ip: None,
    },
    );
    assert_eq!(resp_claim.status_code, 200);
    let claim_data = resp_claim.data.unwrap();
    assert_eq!(claim_data["device"]["deviceName"], "Counter Tablet");

    // 4. POST /api/v1/auth/challenge
    let chal_req_val = serde_json::json!({
        "merchantAccountId": merchant.id,
        "deviceId": device.id,
        "userId": user.id,
        "password": "SecureOwnerPassword123!"
    });
    let resp_chal = CloudApiRouter::dispatch(
        &conn,
        &cloud_service,
        &CloudApiRequest {
            method: "POST".to_string(),
            path: "/api/v1/auth/challenge".to_string(),
            token: None,
            body: Some(chal_req_val),
            client_ip: None,
    },
    );
    assert_eq!(resp_chal.status_code, 200);
    let chal_nonce = resp_chal.data.unwrap()["challenge"]
        .as_str()
        .unwrap()
        .to_string();

    // 5. POST /api/v1/auth/verify-challenge
    let timestamp = crypto::now_iso();
    let canonical = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal_nonce,
        &timestamp,
    )
    .unwrap();
    let sig = signing_key.sign(canonical.as_bytes());
    let sig_hex = hex::encode(sig.to_bytes());

    let verify_val = serde_json::json!({
        "merchantAccountId": merchant.id,
        "deviceId": device.id,
        "challenge": chal_nonce,
        "timestamp": timestamp,
        "signature": sig_hex,
        "userId": user.id,
        "password": "SecureOwnerPassword123!"
    });
    let resp_verify = CloudApiRouter::dispatch(
        &conn,
        &cloud_service,
        &CloudApiRequest {
            method: "POST".to_string(),
            path: "/api/v1/auth/verify-challenge".to_string(),
            token: None,
            body: Some(verify_val),
            client_ip: None,
    },
    );
    assert_eq!(resp_verify.status_code, 200);
    let auth_data = resp_verify.data.unwrap();
    assert!(auth_data["token"]
        .as_str()
        .unwrap()
        .starts_with("tok_cloud_"));
}

// ================================================================================================
// TESTS: STAGE 2.3B.3-FIX SECURITY HARDENING REGRESSIONS
// ================================================================================================

#[test]
fn test_device_pairing_approve_rejects_employee_and_cross_merchant() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let (merchant1, biz1, _, dev1, owner1_token, _) = provision_merchant_with_owner(
        &conn,
        &admin_service,
        &cloud_service,
        "cma_pair_sec_1",
        "Security Store 1",
    );

    let (_, emp1_token) = seed_employee_with_session(
        &conn,
        &cloud_service,
        &merchant1.id,
        &biz1.id,
        &dev1.id,
        "emp_sec_1",
    );

    let (_merchant2, _, _, _, owner2_token, _) = provision_merchant_with_owner(
        &conn,
        &admin_service,
        &cloud_service,
        "cma_pair_sec_2",
        "Security Store 2",
    );

    // Merchant 1 requests pairing for a new device
    let pair_resp = cloud_service
        .request_device_pairing(
            &conn,
            CloudPairingRequestInput {
                merchant_account_id: merchant1.id.clone(),
                device_name: "Checkout 3".to_string(),
                device_type: Some(CloudDeviceType::Tablet),
            },
            None,
        )
        .expect("Request pairing succeeds");

    let challenge_id = pair_resp.pairing_challenge_id.clone();
    let pin = pair_resp.pairing_pin.clone();

    let approve_body = serde_json::json!({
        "pairingChallengeId": challenge_id,
        "pairingPin": pin
    });

    // 1. Employee of Merchant 1 attempts to approve pairing -> MUST FAIL with 403 Forbidden
    let resp_emp = CloudApiRouter::dispatch(
        &conn,
        &cloud_service,
        &CloudApiRequest {
            method: "POST".to_string(),
            path: "/api/v1/pairing/approve".to_string(),
            token: Some(emp1_token),
            body: Some(approve_body.clone()),
            client_ip: None,
    },
    );
    assert_eq!(
        resp_emp.status_code, 403,
        "Employee role must be rejected with 403 Forbidden"
    );
    assert!(resp_emp
        .error
        .unwrap()
        .contains("Only OWNER role is authorized"));

    // Verify challenge state was not mutated and attempts count was NOT incremented
    let (status, attempts): (String, i64) = conn
        .query_row(
            "SELECT status, attempts FROM cloud_device_pairing_challenges WHERE id = ?1",
            params![challenge_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("Query challenge");
    assert_eq!(status, "PENDING", "Challenge must remain in PENDING state");
    assert_eq!(
        attempts, 0,
        "Unauthorized attempt must NOT increment attempts count"
    );

    // 2. Owner of Merchant 2 attempts to approve Merchant 1's challenge -> MUST FAIL with 403 or 404
    let resp_cross = CloudApiRouter::dispatch(
        &conn,
        &cloud_service,
        &CloudApiRequest {
            method: "POST".to_string(),
            path: "/api/v1/pairing/approve".to_string(),
            token: Some(owner2_token),
            body: Some(approve_body.clone()),
            client_ip: None,
    },
    );
    assert!(
        resp_cross.status_code == 403 || resp_cross.status_code == 404,
        "Cross-merchant approval attempt must be rejected"
    );

    // Verify challenge state is still untouched
    let (status_after_cross, attempts_after_cross): (String, i64) = conn
        .query_row(
            "SELECT status, attempts FROM cloud_device_pairing_challenges WHERE id = ?1",
            params![challenge_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("Query challenge");
    assert_eq!(status_after_cross, "PENDING");
    assert_eq!(attempts_after_cross, 0);

    // 3. Authenticated Owner of Merchant 1 approves pairing -> MUST SUCCEED with 200 OK
    let resp_owner = CloudApiRouter::dispatch(
        &conn,
        &cloud_service,
        &CloudApiRequest {
            method: "POST".to_string(),
            path: "/api/v1/pairing/approve".to_string(),
            token: Some(owner1_token),
            body: Some(approve_body),
            client_ip: None,
    },
    );
    assert_eq!(resp_owner.status_code, 200, "Owner approval must succeed");

    let status_final: String = conn
        .query_row(
            "SELECT status FROM cloud_device_pairing_challenges WHERE id = ?1",
            params![challenge_id],
            |r| r.get(0),
        )
        .expect("Query challenge");
    assert_eq!(
        status_final, "APPROVED",
        "Challenge must transition to APPROVED"
    );
}

#[test]
fn test_claim_device_pairing_atomic_rollback_on_audit_failure() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let (merchant, _, _, _, owner_token, _) = provision_merchant_with_owner(
        &conn,
        &admin_service,
        &cloud_service,
        "cma_atomic_roll",
        "Atomic Store",
    );

    // Request & approve pairing
    let pair_resp = cloud_service
        .request_device_pairing(
            &conn,
            CloudPairingRequestInput {
                merchant_account_id: merchant.id.clone(),
                device_name: "Rollback Device".to_string(),
                device_type: Some(CloudDeviceType::Tablet),
            },
            None,
        )
        .expect("Request pairing");

    cloud_service
        .approve_device_pairing(
            &conn,
            &cloud_service.validate_session(&conn, &owner_token).unwrap(),
            CloudPairingApproveInput {
                pairing_challenge_id: pair_resp.pairing_challenge_id.clone(),
                pairing_pin: pair_resp.pairing_pin.clone(),
            },
            None,
        )
        .expect("Approve pairing");

    // Install trigger on cloud_audit_logs that aborts transaction
    conn.execute_batch(
        "CREATE TRIGGER trigger_fail_audit_event BEFORE INSERT ON cloud_audit_logs
         BEGIN
             SELECT RAISE(ABORT, 'Simulated audit event write failure');
         END;",
    )
    .expect("Create trigger");

    let (_, pub_key) = crypto::generate_ed25519_keypair();

    // Claim attempt must fail due to audit trigger
    let claim_res = cloud_service.claim_device_pairing(
        &conn,
        CloudPairingClaimInput {
            pairing_challenge_id: pair_resp.pairing_challenge_id.clone(),
            pairing_token: pair_resp.pairing_token.clone(),
            public_key: pub_key.clone(),
        },
        None,
    );
    assert!(
        claim_res.is_err(),
        "Claim must fail when audit logging fails"
    );

    // Verify transactional rollback:
    // 1. Device was NOT created
    let dev_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_devices WHERE merchant_account_id = ?1",
            params![merchant.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        dev_count, 1,
        "No secondary device should have been committed"
    );

    // 2. Challenge was NOT consumed (remains APPROVED)
    let chal_status: String = conn
        .query_row(
            "SELECT status FROM cloud_device_pairing_challenges WHERE id = ?1",
            params![pair_resp.pairing_challenge_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        chal_status, "APPROVED",
        "Challenge must remain APPROVED on rollback"
    );

    // Drop the trigger and retry claim
    conn.execute_batch("DROP TRIGGER trigger_fail_audit_event;")
        .expect("Drop trigger");

    let claim_retry = cloud_service.claim_device_pairing(
        &conn,
        CloudPairingClaimInput {
            pairing_challenge_id: pair_resp.pairing_challenge_id.clone(),
            pairing_token: pair_resp.pairing_token,
            public_key: pub_key,
        },
        None,
    );
    assert!(
        claim_retry.is_ok(),
        "Claim retry must succeed after resolving error"
    );

    // Verify final state
    let dev_count_after: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_devices WHERE merchant_account_id = ?1",
            params![merchant.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(dev_count_after, 2, "Second device is now committed");

    let chal_status_after: String = conn
        .query_row(
            "SELECT status FROM cloud_device_pairing_challenges WHERE id = ?1",
            params![pair_resp.pairing_challenge_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(chal_status_after, "CONSUMED", "Challenge is now CONSUMED");
}

#[test]
fn test_claim_device_pairing_duplicate_public_key_rejected() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let (merchant, _, _, dev1, owner_token, _) = provision_merchant_with_owner(
        &conn,
        &admin_service,
        &cloud_service,
        "cma_dup_key",
        "Duplicate Key Store",
    );

    // Retrieve dev1's public key
    let primary_pub_key: String = conn
        .query_row(
            "SELECT public_key FROM cloud_devices WHERE id = ?1",
            params![dev1.id],
            |r| r.get(0),
        )
        .expect("Get primary device public key");

    // Request & approve pairing for secondary device
    let pair_resp = cloud_service
        .request_device_pairing(
            &conn,
            CloudPairingRequestInput {
                merchant_account_id: merchant.id.clone(),
                device_name: "Tablet Duplicate".to_string(),
                device_type: Some(CloudDeviceType::Tablet),
            },
            None,
        )
        .expect("Request pairing");

    cloud_service
        .approve_device_pairing(
            &conn,
            &cloud_service.validate_session(&conn, &owner_token).unwrap(),
            CloudPairingApproveInput {
                pairing_challenge_id: pair_resp.pairing_challenge_id.clone(),
                pairing_pin: pair_resp.pairing_pin.clone(),
            },
            None,
        )
        .expect("Approve pairing");

    // Attempt to claim with dev1's public key (duplicate)
    let claim_dup = cloud_service.claim_device_pairing(
        &conn,
        CloudPairingClaimInput {
            pairing_challenge_id: pair_resp.pairing_challenge_id.clone(),
            pairing_token: pair_resp.pairing_token.clone(),
            public_key: primary_pub_key,
        },
        None,
    );
    assert!(
        claim_dup.is_err(),
        "Duplicate active public key must be rejected"
    );
    let err = claim_dup.unwrap_err();
    assert_eq!(err.http_status_code(), 409, "Must return 409 Conflict");
    assert!(err.to_string().contains("already enrolled"));

    // Verify challenge remains APPROVED and is not consumed
    let chal_status: String = conn
        .query_row(
            "SELECT status FROM cloud_device_pairing_challenges WHERE id = ?1",
            params![pair_resp.pairing_challenge_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(chal_status, "APPROVED", "Challenge must remain APPROVED");

    // Device count remains 1
    let dev_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_devices WHERE merchant_account_id = ?1",
            params![merchant.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(dev_count, 1);

    // Claiming with fresh unique public key succeeds
    let (_, fresh_pub_key) = crypto::generate_ed25519_keypair();
    let claim_ok = cloud_service.claim_device_pairing(
        &conn,
        CloudPairingClaimInput {
            pairing_challenge_id: pair_resp.pairing_challenge_id.clone(),
            pairing_token: pair_resp.pairing_token,
            public_key: fresh_pub_key,
        },
        None,
    );
    assert!(
        claim_ok.is_ok(),
        "Claim with unique public key must succeed"
    );
}

#[test]
fn test_device_revocation_by_owner_api() {
    let (conn, admin_service, cloud_service) = setup_test_db();
    let (merchant1, biz1, _owner1_user, dev1, owner1_token, _) = provision_merchant_with_owner(
        &conn,
        &admin_service,
        &cloud_service,
        "cma_rev_api_1",
        "Revocation Store 1",
    );

    let (emp1_user, emp1_token) = seed_employee_with_session(
        &conn,
        &cloud_service,
        &merchant1.id,
        &biz1.id,
        &dev1.id,
        "emp_rev_1",
    );

    let (_merchant2, _, _, _, owner2_token, _) = provision_merchant_with_owner(
        &conn,
        &admin_service,
        &cloud_service,
        "cma_rev_api_2",
        "Revocation Store 2",
    );

    // Pair a secondary tablet device for merchant 1
    let pair_resp = cloud_service
        .request_device_pairing(
            &conn,
            CloudPairingRequestInput {
                merchant_account_id: merchant1.id.clone(),
                device_name: "Tablet Revoke".to_string(),
                device_type: Some(CloudDeviceType::Tablet),
            },
            None,
        )
        .unwrap();

    cloud_service
        .approve_device_pairing(
            &conn,
            &cloud_service
                .validate_session(&conn, &owner1_token)
                .unwrap(),
            CloudPairingApproveInput {
                pairing_challenge_id: pair_resp.pairing_challenge_id.clone(),
                pairing_pin: pair_resp.pairing_pin.clone(),
            },
            None,
        )
        .unwrap();

    let (sec_signing_key, secondary_pub_key) = crypto::generate_ed25519_keypair();
    let claim_res = cloud_service
        .claim_device_pairing(
            &conn,
            CloudPairingClaimInput {
                pairing_challenge_id: pair_resp.pairing_challenge_id,
                pairing_token: pair_resp.pairing_token,
                public_key: secondary_pub_key,
            },
            None,
        )
        .unwrap();

    let secondary_dev_id = claim_res.device.id.clone();

    // Authenticate an employee session on this secondary device (fail-closed secondary devices cannot authenticate as Owner)
    let sec_sess = cloud_service
        .authenticate_operator_cryptographically(
            &conn,
            &merchant1.id,
            &secondary_dev_id,
            &sec_signing_key,
            &emp1_user.user_id,
            "SecureStaffPassword123!",
        )
        .expect("Authenticate secondary device session cryptographically");
    let sec_token = sec_sess.token;

    // Verify secondary device session is active
    let check_sess = cloud_service.validate_session(&conn, &sec_token);
    assert!(check_sess.is_ok(), "Secondary device session must be valid");

    let revoke_body = serde_json::json!({
        "deviceId": secondary_dev_id,
        "reason": "Tablet lost or stolen"
    });

    // 1. Employee attempts revocation -> 403 Forbidden
    let resp_emp = CloudApiRouter::dispatch(
        &conn,
        &cloud_service,
        &CloudApiRequest {
            method: "POST".to_string(),
            path: "/api/v1/account/devices/revoke".to_string(),
            token: Some(emp1_token),
            body: Some(revoke_body.clone()),
            client_ip: None,
    },
    );
    assert_eq!(
        resp_emp.status_code, 403,
        "Employee must not be able to revoke devices"
    );

    // 2. Merchant 2 Owner attempts revocation of Merchant 1's device -> 404 Not Found
    let resp_cross = CloudApiRouter::dispatch(
        &conn,
        &cloud_service,
        &CloudApiRequest {
            method: "POST".to_string(),
            path: "/api/v1/account/devices/revoke".to_string(),
            token: Some(owner2_token),
            body: Some(revoke_body.clone()),
            client_ip: None,
    },
    );
    assert!(
        resp_cross.status_code == 404 || resp_cross.status_code == 403,
        "Cross-merchant revocation rejected"
    );

    // 3. Merchant 1 Owner revokes device -> 200 OK
    let resp_owner = CloudApiRouter::dispatch(
        &conn,
        &cloud_service,
        &CloudApiRequest {
            method: "POST".to_string(),
            path: "/api/v1/account/devices/revoke".to_string(),
            token: Some(owner1_token),
            body: Some(revoke_body),
            client_ip: None,
    },
    );
    assert_eq!(resp_owner.status_code, 200, "Owner revocation must succeed");

    // Verify device is REVOKED
    let dev_status: String = conn
        .query_row(
            "SELECT status FROM cloud_devices WHERE id = ?1",
            params![secondary_dev_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(dev_status, "REVOKED");

    // Verify secondary device session is REVOKED and rejected
    let check_sec_after = cloud_service.validate_session(&conn, &sec_token);
    assert!(
        check_sec_after.is_err(),
        "Revoked device session must be rejected"
    );

    // Verify audit log has DEVICE_REVOKED
    let audit_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_audit_logs WHERE merchant_account_id = ?1 AND action = 'DEVICE_REVOKED'",
            params![merchant1.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(audit_count, 1, "Must record DEVICE_REVOKED audit event");
}

#[test]
fn test_device_pairing_claim_concurrent_race() {
    let db_path = std::env::temp_dir().join(format!("pairing_race_{}.db", crypto::generate_salt()));

    let challenge_id;
    let pairing_token;
    let merchant_id = "cma_race".to_string();

    // 1. Setup file-backed SQLite database with WAL and migrations
    {
        let mut init_conn = Connection::open(&db_path).expect("Open temp SQLite DB");
        init_conn
            .pragma_update(None, "journal_mode", "WAL")
            .unwrap();
        init_conn.pragma_update(None, "busy_timeout", 5000).unwrap();
        init_conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        run_sync_migrations(&mut init_conn).expect("Run migrations");

        let admin_service = ControlCenterService::new();
        let cloud_service = CloudService::new();

        admin_service
            .create_platform_admin(
                &init_conn,
                "padmin_root_race",
                "superadmin",
                "SecureAdminPassword123!",
                "Global Root Administrator",
                PlatformAdminRole::PlatformAdmin,
            )
            .expect("Create platform admin");

        let (merchant, _, _, _, owner_token, _) = provision_merchant_with_owner(
            &init_conn,
            &admin_service,
            &cloud_service,
            &merchant_id,
            "Race Store",
        );

        let pair_resp = cloud_service
            .request_device_pairing(
                &init_conn,
                CloudPairingRequestInput {
                    merchant_account_id: merchant.id.clone(),
                    device_name: "Contender Device".to_string(),
                    device_type: Some(CloudDeviceType::Desktop),
                },
                None,
            )
            .expect("Request pairing");

        cloud_service
            .approve_device_pairing(
                &init_conn,
                &cloud_service
                    .validate_session(&init_conn, &owner_token)
                    .unwrap(),
                CloudPairingApproveInput {
                    pairing_challenge_id: pair_resp.pairing_challenge_id.clone(),
                    pairing_pin: pair_resp.pairing_pin.clone(),
                },
                None,
            )
            .expect("Approve pairing");

        challenge_id = pair_resp.pairing_challenge_id;
        pairing_token = pair_resp.pairing_token;
    }

    // 2. Spawn 8 concurrent worker threads racing with independent SQLite connections
    let mut handles = Vec::new();
    for _ in 0..8 {
        let p = db_path.clone();
        let c_id = challenge_id.clone();
        let tok = pairing_token.clone();

        handles.push(thread::spawn(move || {
            let conn = Connection::open(&p).expect("Open thread connection");
            conn.pragma_update(None, "busy_timeout", 5000).unwrap();
            let service = CloudService::new();
            let (_, pub_key) = crypto::generate_ed25519_keypair();
            service.claim_device_pairing(
                &conn,
                CloudPairingClaimInput {
                    pairing_challenge_id: c_id,
                    pairing_token: tok,
                    public_key: pub_key,
                },
                None,
            )
        }));
    }

    let mut success_count = 0;
    let mut failure_count = 0;

    for h in handles {
        match h.join().unwrap() {
            Ok(_) => success_count += 1,
            Err(_) => failure_count += 1,
        }
    }

    assert_eq!(
        success_count, 1,
        "Exactly one concurrent claim must succeed"
    );
    assert_eq!(
        failure_count, 7,
        "All 7 competing concurrent claims must fail"
    );

    // 3. Verify database state on fresh connection
    {
        let verify_conn = Connection::open(&db_path).expect("Open verification connection");
        verify_conn
            .pragma_update(None, "busy_timeout", 5000)
            .unwrap();

        // Exactly 2 devices in merchant account: primary + 1 claimed secondary
        let dev_count: i64 = verify_conn
            .query_row(
                "SELECT COUNT(*) FROM cloud_devices WHERE merchant_account_id = ?1",
                params![merchant_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(dev_count, 2, "Exactly 2 devices must exist");

        // Challenge status is CONSUMED
        let status: String = verify_conn
            .query_row(
                "SELECT status FROM cloud_device_pairing_challenges WHERE id = ?1",
                params![challenge_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status, "CONSUMED", "Challenge status must be CONSUMED");

        // Exactly 1 DEVICE_PAIRING_CLAIMED audit event
        let enroll_audits: i64 = verify_conn
            .query_row(
                "SELECT COUNT(*) FROM cloud_audit_logs WHERE merchant_account_id = ?1 AND action = 'DEVICE_PAIRING_CLAIMED'",
                params![merchant_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            enroll_audits, 1,
            "Exactly 1 pairing claim audit record must exist"
        );

        // Database remains functional and usable
        let check_val: i64 = verify_conn.query_row("SELECT 1", [], |r| r.get(0)).unwrap();
        assert_eq!(check_val, 1);
    }

    // Clean up temporary database files
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}
