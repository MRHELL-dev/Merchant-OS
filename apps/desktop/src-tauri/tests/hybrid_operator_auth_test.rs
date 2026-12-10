use ed25519_dalek::{Signer, SigningKey};
use rusqlite::{params, Connection};
use std::sync::{Arc, Mutex};
use std::thread;

use desktop_lib::auth::identity::Role;
use desktop_lib::auth::service::AuthService;
use desktop_lib::auth::error::AuthError;
use desktop_lib::auth::password::verify_password;
use desktop_lib::cloud::api::CloudApiRouter;
use desktop_lib::cloud::crypto;
use desktop_lib::cloud::error::CloudError;
use desktop_lib::cloud::models::*;
use desktop_lib::cloud::repository::CloudRepository;
use desktop_lib::cloud::service::CloudService;
use desktop_lib::control_center::models::*;
use desktop_lib::control_center::error::ControlCenterError;
use desktop_lib::control_center::service::ControlCenterService;
use desktop_lib::db::migration::run_sync_migrations;

// ================================================================================================
// TEST FIXTURES & SETUP HELPERS
// ================================================================================================

fn setup_test_db() -> (Connection, ControlCenterService, CloudService, CloudRepository) {
    let mut conn = Connection::open_in_memory().expect("Open in-memory SQLite DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_sync_migrations(&mut conn).expect("Run migrations up to V14");

    let admin_service = ControlCenterService::new();
    let cloud_service = CloudService::new();
    let repo = CloudRepository::new();

    // Seed Root Platform Administrator
    admin_service
        .create_platform_admin(
            &conn,
            "padmin_sec_root",
            "superadmin",
            "SecureAdminPassword123!",
            "Security Root Administrator",
            PlatformAdminRole::PlatformAdmin,
        )
        .expect("Create root platform admin");

    (conn, admin_service, cloud_service, repo)
}

fn sign_payload(signing_key: &SigningKey, canonical_payload: &str) -> String {
    let sig = signing_key.sign(canonical_payload.as_bytes());
    hex::encode(sig.to_bytes())
}

fn login_admin_with_mfa(
    conn: &Connection,
    admin_service: &ControlCenterService,
    username: &str,
    password: &str,
) -> desktop_lib::control_center::models::PlatformAdminLoginResponse {
    use sha2::{Digest, Sha256};

    let admin = admin_service
        .repo()
        .get_platform_admin_by_username(conn, &username.trim().to_lowercase())
        .expect("Query admin")
        .expect("Admin must exist");
    let signing_key = SigningKey::from_bytes(&[0x45u8; 32]);
    let cred_id = format!("cred_hyb_mfa_{}", admin.id);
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
                        id: format!("pk_hyb_mfa_{}", admin.id),
                        admin_id: admin.id.clone(),
                        credential_id: cred_id.clone(),
                        public_key: hex::encode(signing_key.verifying_key().to_bytes()),
                        algorithm: "EdDSA".to_string(),
                        sign_count: 0,
                        device_name: "Test Fixture Passkey".to_string(),
                        created_at: crypto::now_iso(),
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

fn provision_merchant_with_owner_and_password(
    conn: &Connection,
    admin_service: &ControlCenterService,
    cloud_service: &CloudService,
    prefix: &str,
    owner_pwd: &str,
) -> (
    CloudMerchantAccount,
    CloudBusiness,
    CloudBusinessUser,
    CloudDevice,
    SigningKey,
) {
    let admin_login = login_admin_with_mfa(conn, admin_service, "superadmin", "SecureAdminPassword123!");

    let admin_ctx = admin_service
        .validate_session(conn, &admin_login.token)
        .expect("Admin context");

    let merchant_id = format!("cma_{}", prefix);
    let prov = admin_service
        .provision_merchant_account(
            conn,
            &admin_ctx,
            ProvisionMerchantAccountInput {
                merchant_name: format!("Merchant {}", prefix),
                business_name: None,
                merchant_account_id: Some(merchant_id.clone()),
                business_id: None,
                owner_user_id: None,
                owner_password: Some(owner_pwd.to_string()),
            },
            None,
        )
        .expect("Provision merchant");

    let (signing_key, public_key_hex) = crypto::generate_ed25519_keypair();
    let bootstrap_token = prov.bootstrap_token.expect("Bootstrap token");

    let claim_resp = cloud_service
        .claim_bootstrap_device_enrollment(
            conn,
            ClaimBootstrapInput {
                token: bootstrap_token,
                merchant_account_id: Some(merchant_id),
                device_name: format!("POS-{}", prefix),
                device_type: CloudDeviceType::Desktop,
                public_key: public_key_hex,
            },
            None,
        )
        .expect("Claim bootstrap");

    let repo = CloudRepository::new();
    let owner_user = repo
        .get_business_user_by_merchant_and_user_id(
            conn,
            &claim_resp.merchant_account.id,
            &claim_resp.owner_user_id,
        )
        .expect("Query owner user")
        .expect("Owner user must exist");

    (
        claim_resp.merchant_account,
        claim_resp.business,
        owner_user,
        claim_resp.device,
        signing_key,
    )
}

// ================================================================================================
// 1. HUMAN AUTHENTICATION TESTS
// ================================================================================================

#[test]
fn test_human_auth_correct_credential_plus_device_proof_succeeds() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let owner_pwd = "CorrectOwnerPass123!";
    let (merchant, _, user, device, signing_key) = provision_merchant_with_owner_and_password(
        &conn,
        &admin_service,
        &cloud_service,
        "human_succ",
        owner_pwd,
    );

    // Operator initiates cryptographic authentication with Ed25519 signature + human password
    let auth_resp = cloud_service
        .authenticate_operator_cryptographically(
            &conn,
            &merchant.id,
            &device.id,
            &signing_key,
            &user.id,
            owner_pwd,
        )
        .expect("Hybrid operator authentication must succeed");

    assert!(!auth_resp.token.is_empty());
    assert_eq!(auth_resp.session.role, CloudUserRole::Owner);
    assert_eq!(auth_resp.user.role, CloudUserRole::Owner);
    assert_eq!(auth_resp.session.status, CloudSessionStatus::Active);

    // Verify session context
    let ctx = cloud_service
        .validate_session(&conn, &auth_resp.token)
        .expect("Session token validation must succeed");
    assert_eq!(ctx.merchant_account.id, merchant.id);
    assert_eq!(ctx.device.id, device.id);
    assert_eq!(ctx.business_user.id, user.id);
}

#[test]
fn test_human_auth_incorrect_credential_is_rejected() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, signing_key) = provision_merchant_with_owner_and_password(
        &conn,
        &admin_service,
        &cloud_service,
        "human_wrong",
        "CorrectOwnerPass123!",
    );

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");
    let now = crypto::now_iso();
    let canonical = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal.challenge,
        &now,
    )
    .expect("Canonical payload");
    let sig = sign_payload(&signing_key, &canonical);

    // Provide incorrect password
    let res = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            challenge: chal.challenge.clone(),
            timestamp: now,
            signature: sig,
            user_id: user.id.clone(),
            password: Some("WrongPassword456!".to_string()),
        },
        None,
    );

    assert!(res.is_err(), "Authentication must fail on incorrect credential");
    match res.unwrap_err() {
        CloudError::Unauthorized(msg) => {
            assert!(msg.to_lowercase().contains("credential") || msg.to_lowercase().contains("password"));
        }
        other => panic!("Expected Unauthorized, got: {:?}", other),
    }

    // Verify challenge was NOT consumed because verification rolled back
    let chal_status: String = conn
        .query_row(
            "SELECT status FROM cloud_auth_challenges WHERE challenge = ?1",
            params![chal.challenge],
            |r| r.get(0),
        )
        .expect("Query challenge status");
    assert_eq!(chal_status, "PENDING", "Challenge must remain PENDING on verification failure");
}

#[test]
fn test_human_auth_missing_credential_is_rejected() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, signing_key) = provision_merchant_with_owner_and_password(
        &conn,
        &admin_service,
        &cloud_service,
        "human_missing",
        "CorrectOwnerPass123!",
    );

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");
    let now = crypto::now_iso();
    let canonical = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal.challenge,
        &now,
    )
    .expect("Canonical payload");
    let sig = sign_payload(&signing_key, &canonical);

    // Omit password entirely when user has a password enrolled
    let res = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            challenge: chal.challenge.clone(),
            timestamp: now,
            signature: sig,
            user_id: user.id.clone(),
            password: None,
        },
        None,
    );

    assert!(res.is_err(), "Authentication must fail when password credential is missing");
    match res.unwrap_err() {
        CloudError::Unauthorized(msg) => {
            assert!(msg.contains("enrolled") || msg.contains("credential"));
        }
        other => panic!("Expected Unauthorized, got: {:?}", other),
    }
}

#[test]
fn test_human_auth_inactive_user_is_rejected() {
    let (conn, admin_service, cloud_service, repo) = setup_test_db();
    let owner_pwd = "CorrectOwnerPass123!";
    let (merchant, _, user, device, signing_key) = provision_merchant_with_owner_and_password(
        &conn,
        &admin_service,
        &cloud_service,
        "human_inact",
        owner_pwd,
    );

    // Deactivate user in database
    repo.update_business_user_status(&conn, &user.id, CloudBusinessUserStatus::Disabled, &crypto::now_iso())
        .expect("Deactivate user");

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id);
    assert!(chal.is_err(), "Challenge request must fail for inactive user");

    // Even if a pending challenge existed, verify rejects
    let nonce = crypto::generate_auth_challenge_nonce();
    let now = crypto::now_iso();
    repo.create_auth_challenge(
        &conn,
        &CloudAuthChallenge {
            id: crypto::generate_entity_id("cach"),
            challenge: nonce.clone(),
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            user_id: user.id.clone(),
            status: CloudAuthChallengeStatus::Pending,
            expires_at: crypto::expires_at_iso(300),
            consumed_at: None,
            created_at: now.clone(),
        },
    )
    .expect("Seed challenge");

    let canonical = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &nonce,
        &now,
    )
    .unwrap();
    let sig = sign_payload(&signing_key, &canonical);

    let verify_res = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            challenge: nonce,
            timestamp: now,
            signature: sig,
            user_id: user.id.clone(),
            password: Some(owner_pwd.to_string()),
        },
        None,
    );

    assert!(verify_res.is_err(), "Authentication must fail for inactive user");
    match verify_res.unwrap_err() {
        CloudError::Forbidden(msg) | CloudError::UserInactive(msg) => {
            assert!(msg.contains("active") || msg.contains("inactive") || msg.contains("disabled"));
        }
        other => panic!("Expected Forbidden or UserInactive, got: {:?}", other),
    }
}

#[test]
fn test_human_auth_employee_cannot_claim_owner_session() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, owner_user, owner_device, _) = provision_merchant_with_owner_and_password(
        &conn,
        &admin_service,
        &cloud_service,
        "emp_no_owner",
        "OwnerPass123!",
    );

    // Create an employee with enrolled password
    let emp_user = cloud_service
        .create_business_user_with_password(
            &conn,
            "cbu_staff_claim",
            &merchant.id,
            &business.id,
            "staff_claim",
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
            "EmployeePass123!",
        )
        .expect("Create employee user with password");

    // Employee registers their own secondary device
    let (emp_signing_key, emp_pk) = crypto::generate_ed25519_keypair();
    let emp_device = CloudDevice {
        id: "cdev_emp_device".to_string(),
        merchant_account_id: merchant.id.clone(),
        device_type: CloudDeviceType::Desktop,
        device_name: "Staff Device".to_string(),
        status: CloudDeviceStatus::Active,
        last_authenticated_at: None,
        last_seen_at: None,
        created_at: crypto::now_iso(),
        updated_at: crypto::now_iso(),
        public_key: Some(emp_pk),
        device_role: Some(CloudUserRole::Employee),
    };
    let repo = CloudRepository::new();
    repo.create_device(&conn, &emp_device).expect("Create emp device");

    // Attempt 1: Employee device tries to request challenge for Owner User ID -> Forbidden
    let chal_attempt = cloud_service.request_auth_challenge(
        &conn,
        &merchant.id,
        &emp_device.id,
        &owner_user.id,
    );
    assert!(chal_attempt.is_err(), "Employee device requesting owner challenge must fail");

    // Attempt 2: Even if an employee authenticates with valid employee credentials, session role is authoritative EMPLOYEE
    let auth = cloud_service
        .authenticate_operator_cryptographically(
            &conn,
            &merchant.id,
            &emp_device.id,
            &emp_signing_key,
            &emp_user.id,
            "EmployeePass123!",
        )
        .expect("Employee login must succeed");

    assert_eq!(auth.session.role, CloudUserRole::Employee);
    assert_eq!(auth.user.role, CloudUserRole::Employee);
    assert!(!auth.session.role.is_owner(), "Employee must never receive OWNER role");

    // Attempt 3: Employee tries to authenticate as Owner on owner's device with Employee password -> Unauthorized
    let res_impersonate = cloud_service.authenticate_operator_cryptographically(
        &conn,
        &merchant.id,
        &owner_device.id,
        &emp_signing_key, // wrong key for owner device
        &owner_user.id,
        "EmployeePass123!", // wrong password for owner
    );
    assert!(res_impersonate.is_err());
}

#[test]
fn test_human_auth_device_signature_alone_cannot_create_session() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, signing_key) = provision_merchant_with_owner_and_password(
        &conn,
        &admin_service,
        &cloud_service,
        "dev_only",
        "OwnerPass123!",
    );

    // Call authenticate_device_cryptographically (without human password)
    let res = cloud_service.authenticate_device_cryptographically(
        &conn,
        &merchant.id,
        &device.id,
        &signing_key,
        &user.id,
    );

    assert!(res.is_err(), "Device signature alone must NOT create a session when user has cloud password enrolled");
    match res.unwrap_err() {
        CloudError::Unauthorized(msg) => {
            assert!(msg.contains("enrolled") || msg.contains("credential") || msg.contains("password"));
        }
        other => panic!("Expected Unauthorized, got: {:?}", other),
    }
}

#[test]
fn test_human_auth_repeated_failed_attempts_triggers_lockout() {
    let (conn, admin_service, cloud_service, repo) = setup_test_db();
    let owner_pwd = "RealOwnerPassword123!";
    let (merchant, _, user, device, signing_key) = provision_merchant_with_owner_and_password(
        &conn,
        &admin_service,
        &cloud_service,
        "lockout_cloud",
        owner_pwd,
    );

    // Attempt 4 failed logins: attempts counter increments
    for i in 1..=4 {
        let chal = cloud_service
            .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
            .expect("Request challenge");
        let now = crypto::now_iso();
        let canonical = crypto::build_canonical_device_auth_payload(
            &merchant.id,
            &device.id,
            &user.id,
            &chal.challenge,
            &now,
        )
        .unwrap();
        let sig = sign_payload(&signing_key, &canonical);

        let err = cloud_service
            .authenticate_with_challenge(
                &conn,
                CloudVerifyChallengeInput {
                    merchant_account_id: merchant.id.clone(),
                    device_id: device.id.clone(),
                    challenge: chal.challenge,
                    timestamp: now,
                    signature: sig,
                    user_id: user.id.clone(),
                    password: Some(format!("WrongPass_{}!", i)),
                },
                None,
            )
            .unwrap_err();

        match err {
            CloudError::Unauthorized(msg) => {
                assert!(msg.contains("Invalid user credentials"));
            }
            other => panic!("Expected Invalid credentials, got: {:?}", other),
        }
    }

    // Verify failed_auth_attempts == 4 in database
    let u_db = repo
        .get_business_user_by_id(&conn, &user.id)
        .unwrap()
        .unwrap();
    assert_eq!(u_db.failed_auth_attempts, 4);
    assert!(u_db.locked_until.is_none());

    // 5th failed attempt: triggers account lockout
    let chal_5 = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge 5");
    let now_5 = crypto::now_iso();
    let canonical_5 = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal_5.challenge,
        &now_5,
    )
    .unwrap();
    let sig_5 = sign_payload(&signing_key, &canonical_5);

    let err_5 = cloud_service
        .authenticate_with_challenge(
            &conn,
            CloudVerifyChallengeInput {
                merchant_account_id: merchant.id.clone(),
                device_id: device.id.clone(),
                challenge: chal_5.challenge,
                timestamp: now_5,
                signature: sig_5,
                user_id: user.id.clone(),
                password: Some("WrongPass_5!".to_string()),
            },
            None,
        )
        .unwrap_err();

    match err_5 {
        CloudError::Unauthorized(msg) => {
            assert!(msg.contains("locked"), "Expected lockout message, got: {}", msg);
        }
        other => panic!("Expected lockout Unauthorized, got: {:?}", other),
    }

    // Check user is locked in DB
    let u_locked = repo
        .get_business_user_by_id(&conn, &user.id)
        .unwrap()
        .unwrap();
    assert_eq!(u_locked.failed_auth_attempts, 5);
    assert!(u_locked.locked_until.is_some());

    // Subsequent attempt with CORRECT password while locked is still rejected
    let chal_corr = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge while locked");
    let now_corr = crypto::now_iso();
    let canonical_corr = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal_corr.challenge,
        &now_corr,
    )
    .unwrap();
    let sig_corr = sign_payload(&signing_key, &canonical_corr);

    let err_locked = cloud_service
        .authenticate_with_challenge(
            &conn,
            CloudVerifyChallengeInput {
                merchant_account_id: merchant.id.clone(),
                device_id: device.id.clone(),
                challenge: chal_corr.challenge,
                timestamp: now_corr,
                signature: sig_corr,
                user_id: user.id.clone(),
                password: Some(owner_pwd.to_string()),
            },
            None,
        )
        .unwrap_err();

    match err_locked {
        CloudError::Unauthorized(msg) => {
            assert!(msg.contains("locked"), "Locked account must reject even valid password: {}", msg);
        }
        other => panic!("Expected lockout, got: {:?}", other),
    }
}

#[test]
fn test_human_auth_credentials_never_exposed_in_responses_or_audit() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let secret_pwd = "SuperSecretOwnerPassword123!";
    let (merchant, _, user, device, signing_key) = provision_merchant_with_owner_and_password(
        &conn,
        &admin_service,
        &cloud_service,
        "no_leak",
        secret_pwd,
    );

    let auth = cloud_service
        .authenticate_operator_cryptographically(
            &conn,
            &merchant.id,
            &device.id,
            &signing_key,
            &user.id,
            secret_pwd,
        )
        .expect("Authenticate");

    // 1. Check CloudSessionAuthResponse JSON serialization
    let auth_json = serde_json::to_string(&auth).unwrap();
    assert!(!auth_json.contains(secret_pwd), "Plaintext password must never appear in response JSON");
    assert!(!auth_json.contains("passwordHash"), "Password hash must never appear in response JSON");
    assert!(!auth_json.contains("password_hash"), "Password hash must never appear in response JSON");
    assert!(!auth_json.contains("$argon2id$"), "Argon2id hash must never appear in response JSON");

    // 2. Check audit logs table
    let mut stmt = conn
        .prepare("SELECT action, details FROM cloud_audit_logs WHERE merchant_account_id = ?1")
        .unwrap();
    let rows = stmt
        .query_map(params![merchant.id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })
        .unwrap();

    for row in rows {
        let (action, details) = row.unwrap();
        assert!(!action.contains(secret_pwd));
        if let Some(d) = details {
            assert!(!d.contains(secret_pwd), "Audit log details must never contain plaintext password");
            assert!(!d.contains("$argon2id$"), "Audit log details must never contain password hash");
        }
    }
}

// ================================================================================================
// 2. DEVICE AUTHENTICATION TESTS
// ================================================================================================

#[test]
fn test_device_auth_revoked_device_rejected() {
    let (conn, admin_service, cloud_service, repo) = setup_test_db();
    let owner_pwd = "OwnerPassword123!";
    let (merchant, _, user, device, signing_key) = provision_merchant_with_owner_and_password(
        &conn,
        &admin_service,
        &cloud_service,
        "dev_rev",
        owner_pwd,
    );

    // Revoke device
    repo.update_device_status(&conn, &device.id, CloudDeviceStatus::Revoked, &crypto::now_iso())
        .expect("Revoke device");

    let res = cloud_service.authenticate_operator_cryptographically(
        &conn,
        &merchant.id,
        &device.id,
        &signing_key,
        &user.id,
        owner_pwd,
    );

    assert!(res.is_err(), "Revoked device must be rejected");
    match res.unwrap_err() {
        CloudError::DeviceRevoked(msg) | CloudError::Forbidden(msg) => {
            assert!(msg.contains("revoked") || msg.contains("inactive"));
        }
        other => panic!("Expected DeviceRevoked or Forbidden, got: {:?}", other),
    }
}

#[test]
fn test_device_auth_invalid_signature_rejected() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let owner_pwd = "OwnerPassword123!";
    let (merchant, _, user, device, _) = provision_merchant_with_owner_and_password(
        &conn,
        &admin_service,
        &cloud_service,
        "dev_badsig",
        owner_pwd,
    );

    // Different signing key not registered for this device
    let (unregistered_key, _) = crypto::generate_ed25519_keypair();

    let res = cloud_service.authenticate_operator_cryptographically(
        &conn,
        &merchant.id,
        &device.id,
        &unregistered_key,
        &user.id,
        owner_pwd,
    );

    assert!(res.is_err(), "Authentication with invalid signature must fail");
    match res.unwrap_err() {
        CloudError::Unauthorized(msg) => {
            assert!(msg.contains("signature"));
        }
        other => panic!("Expected Unauthorized signature error, got: {:?}", other),
    }
}

#[test]
fn test_device_auth_challenge_replay_rejected() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let owner_pwd = "OwnerPassword123!";
    let (merchant, _, user, device, signing_key) = provision_merchant_with_owner_and_password(
        &conn,
        &admin_service,
        &cloud_service,
        "dev_replay",
        owner_pwd,
    );

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");
    let now = crypto::now_iso();
    let canonical = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal.challenge,
        &now,
    )
    .unwrap();
    let sig = sign_payload(&signing_key, &canonical);

    let verify_input = CloudVerifyChallengeInput {
        merchant_account_id: merchant.id.clone(),
        device_id: device.id.clone(),
        challenge: chal.challenge.clone(),
        timestamp: now,
        signature: sig,
        user_id: user.id.clone(),
        password: Some(owner_pwd.to_string()),
    };

    // First verification succeeds
    let first = cloud_service.authenticate_with_challenge(&conn, verify_input.clone(), None);
    assert!(first.is_ok(), "First challenge verification must succeed");

    // Second verification with the same consumed challenge must be rejected
    let second = cloud_service.authenticate_with_challenge(&conn, verify_input, None);
    assert!(second.is_err(), "Challenge replay must be rejected");
    match second.unwrap_err() {
        CloudError::Conflict(msg) | CloudError::Unauthorized(msg) => {
            assert!(msg.contains("consumed") || msg.contains("pending"));
        }
        other => panic!("Expected Conflict or Unauthorized, got: {:?}", other),
    }
}

#[test]
fn test_device_auth_concurrent_verification_single_winner() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let owner_pwd = "OwnerPassword123!";
    let (merchant, _, user, device, signing_key) = provision_merchant_with_owner_and_password(
        &conn,
        &admin_service,
        &cloud_service,
        "concurrent_winner",
        owner_pwd,
    );

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");
    let now = crypto::now_iso();
    let canonical = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal.challenge,
        &now,
    )
    .unwrap();
    let sig = sign_payload(&signing_key, &canonical);

    let shared_conn = Arc::new(Mutex::new(conn));
    let mut handles = Vec::new();

    for _ in 0..8 {
        let conn_clone = Arc::clone(&shared_conn);
        let mid = merchant.id.clone();
        let did = device.id.clone();
        let chal_val = chal.challenge.clone();
        let uid = user.id.clone();
        let sig_val = sig.clone();
        let now_val = now.clone();
        let pwd_val = owner_pwd.to_string();

        handles.push(thread::spawn(move || {
            let conn = conn_clone.lock().unwrap();
            let cs = CloudService::new();
            cs.authenticate_with_challenge(
                &conn,
                CloudVerifyChallengeInput {
                    merchant_account_id: mid,
                    device_id: did,
                    challenge: chal_val,
                    timestamp: now_val,
                    signature: sig_val,
                    user_id: uid,
                    password: Some(pwd_val),
                },
                None,
            )
        }));
    }

    let mut successes = 0;
    let mut failures = 0;

    for handle in handles {
        match handle.join().unwrap() {
            Ok(_) => successes += 1,
            Err(_) => failures += 1,
        }
    }

    assert_eq!(successes, 1, "Exactly one concurrent verification must succeed");
    assert_eq!(failures, 7, "All competing concurrent verifications must fail");
}

// ================================================================================================
// 3. OFFLINE OPERATION TESTS
// ================================================================================================

#[test]
fn test_offline_local_login_and_sales_without_cloud_connection() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_sync_migrations(&mut conn).expect("Run migrations");

    // 1. Establish initial local admin offline
    let admin = AuthService::create_initial_admin(
        &mut conn,
        "offline_admin",
        "AdminSecretPass123!",
        "AdminSecretPass123!",
        "Security Question 1",
        "Security Answer 1",
    )
    .expect("Setup initial admin offline");
    assert_eq!(admin.username(), "offline_admin");
    assert_eq!(admin.role(), Role::Admin);

    // 2. Admin creates local employee offline
    let emp_id = AuthService::create_employee(
        &mut conn,
        &admin,
        "offline_cashier",
        "CashierPass123!",
    )
    .expect("Create employee offline");
    assert!(!emp_id.is_empty());

    // 3. Employee logs in completely offline
    let cashier_identity = AuthService::authenticate(
        &conn,
        "offline_cashier",
        "CashierPass123!",
    )
    .expect("Local employee login offline must succeed");
    assert_eq!(cashier_identity.username(), "offline_cashier");
    assert_eq!(cashier_identity.role(), Role::Employee);

    // 4. Offline business operation: execute local sales transaction
    let now = crypto::now_iso();
    let sale_id = format!("sale_offline_{}", now);
    conn.execute(
        "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
         VALUES (?1, 'SALE-OFFLINE-001', NULL, 15000, 15000, 0, 'PAID', ?2, ?3, ?3)",
        params![sale_id, cashier_identity.user_id(), now],
    )
    .expect("Local sale record creation must succeed offline");

    // 5. Offline sync outbox recording: outbox records queued work for eventual sync
    let outbox_id = format!("outbox_{}", now);
    let event_id = format!("evt_{}", now);
    conn.execute(
        "INSERT INTO sync_outbox (id, event_id, merchant_account_id, business_id, device_id, entity_type, entity_id, operation, payload, status, retry_count, created_at, updated_at)
         VALUES (?1, ?2, 'cma_local', 'cbiz_local', 'cdev_local', 'sale', ?3, 'CREATE', '{\"total\":150.00}', 'PENDING', 0, ?4, ?4)",
        params![outbox_id, event_id, sale_id, now],
    )
    .expect("Sync outbox insert must succeed offline");

    // 6. Explicit local logout audit logged
    AuthService::logout(&conn, cashier_identity.user_id()).expect("Local logout must succeed");

    // 7. Verify local business and sync records are fully preserved after logout
    let sale_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM sales WHERE id = ?1", params![sale_id], |r| r.get(0))
        .unwrap();
    assert_eq!(sale_count, 1, "Sale record must remain intact after logout");

    let outbox_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM sync_outbox WHERE id = ?1", params![outbox_id], |r| r.get(0))
        .unwrap();
    assert_eq!(outbox_count, 1, "Sync outbox record must remain intact after logout");

    // 8. Invariant: Local authentication identity CANNOT be used as a cloud session token
    let cloud_service = CloudService::new();
    let val_cloud = cloud_service.validate_session(&conn, cashier_identity.user_id());
    assert!(val_cloud.is_err(), "Local user identity must never validate as a cloud session token");
}

#[test]
fn test_local_lockout_after_five_failed_attempts_and_admin_unlock() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_sync_migrations(&mut conn).expect("Run migrations");

    let admin = AuthService::create_initial_admin(
        &mut conn,
        "sysadmin",
        "SysAdminPass123!",
        "SysAdminPass123!",
        "What is the store?",
        "Main",
    )
    .unwrap();

    let emp_id = AuthService::create_employee(
        &mut conn,
        &admin,
        "john_cashier",
        "CashierSecret123!",
    )
    .unwrap();

    // 1. Fail 4 times: returns InvalidCredentials
    for _ in 0..4 {
        let err = AuthService::authenticate(&conn, "john_cashier", "WrongPassword!").unwrap_err();
        assert_eq!(err, AuthError::InvalidCredentials);
    }

    // 2. 5th failure: triggers local lockout
    let err_5 = AuthService::authenticate(&conn, "john_cashier", "WrongPassword!").unwrap_err();
    match err_5 {
        AuthError::AccountLocked(msg) => {
            assert!(msg.contains("locked") || msg.contains("15 minutes"));
        }
        other => panic!("Expected AccountLocked, got: {:?}", other),
    }

    // 3. Even correct password while locked is rejected
    let err_locked = AuthService::authenticate(&conn, "john_cashier", "CashierSecret123!").unwrap_err();
    match err_locked {
        AuthError::AccountLocked(_) => {}
        other => panic!("Expected AccountLocked, got: {:?}", other),
    }

    // 4. Admin unlocks the account
    AuthService::unlock_account(&conn, &admin, &emp_id).expect("Admin unlocks locked employee");

    // 5. Authentication with correct password succeeds immediately
    let auth_ok = AuthService::authenticate(&conn, "john_cashier", "CashierSecret123!");
    assert!(auth_ok.is_ok(), "Authentication must succeed after admin unlock");
    assert_eq!(auth_ok.unwrap().username(), "john_cashier");
}

// ================================================================================================
// 4. CREDENTIAL ENROLLMENT & LIFECYCLE
// ================================================================================================

#[test]
fn test_credential_lifecycle_enrollment_and_password_change() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, owner_user, owner_device, owner_signing_key) =
        provision_merchant_with_owner_and_password(
            &conn,
            &admin_service,
            &cloud_service,
            "lifecycle",
            "OwnerPass123!",
        );

    // Create business user without password initial enrollment
    let emp_user = cloud_service
        .create_business_user(
            &conn,
            "cbu_staff_enroll",
            &merchant.id,
            &business.id,
            "staff_enroll",
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
        )
        .expect("Create user without initial password");

    // Owner authenticates to get an active owner cloud session context
    let owner_auth = cloud_service
        .authenticate_operator_cryptographically(
            &conn,
            &merchant.id,
            &owner_device.id,
            &owner_signing_key,
            &owner_user.id,
            "OwnerPass123!",
        )
        .expect("Owner login");

    let owner_ctx = cloud_service
        .validate_session(&conn, &owner_auth.token)
        .expect("Validate owner session");

    // 1. Owner enrolls a credential for the employee user
    let enroll_resp = cloud_service
        .enroll_user_credential(&conn, &owner_ctx, &emp_user.id, "InitialStaffPass123!")
        .expect("Owner enrolling user credential must succeed");
    assert!(enroll_resp.success);
    assert_eq!(enroll_resp.user_id, emp_user.user_id);

    // Register secondary device for employee
    let (emp_signing_key, emp_pk) = crypto::generate_ed25519_keypair();
    let emp_device = CloudDevice {
        id: "cdev_staff_lc".to_string(),
        merchant_account_id: merchant.id.clone(),
        device_type: CloudDeviceType::Desktop,
        device_name: "Staff Terminal".to_string(),
        status: CloudDeviceStatus::Active,
        last_authenticated_at: None,
        last_seen_at: None,
        created_at: crypto::now_iso(),
        updated_at: crypto::now_iso(),
        public_key: Some(emp_pk),
        device_role: Some(CloudUserRole::Employee),
    };
    let repo = CloudRepository::new();
    repo.create_device(&conn, &emp_device).expect("Create staff device");

    // 2. Employee authenticates with newly enrolled credential
    let emp_auth = cloud_service
        .authenticate_operator_cryptographically(
            &conn,
            &merchant.id,
            &emp_device.id,
            &emp_signing_key,
            &emp_user.id,
            "InitialStaffPass123!",
        )
        .expect("Employee authentication with enrolled credential must succeed");

    let emp_ctx = cloud_service
        .validate_session(&conn, &emp_auth.token)
        .expect("Validate employee session");

    // 3. Employee attempts to enroll credential for someone else -> FORBIDDEN
    let forbidden_enroll = cloud_service.enroll_user_credential(
        &conn,
        &emp_ctx,
        &owner_user.id,
        "AttackerNewPass123!",
    );
    assert!(forbidden_enroll.is_err());
    match forbidden_enroll.unwrap_err() {
        CloudError::Forbidden(msg) => {
            assert!(msg.contains("owner") || msg.contains("Only merchant owner"));
        }
        other => panic!("Expected Forbidden, got: {:?}", other),
    }

    // 4. Employee changes their own password with valid current password verification
    let change_resp = cloud_service
        .change_user_password(
            &conn,
            &emp_ctx,
            "InitialStaffPass123!",
            "NewBrandStaffPass456!",
        )
        .expect("Employee changing own password must succeed");
    assert!(change_resp.success);

    // 5. Authenticating with old password fails
    let old_auth = cloud_service.authenticate_operator_cryptographically(
        &conn,
        &merchant.id,
        &emp_device.id,
        &emp_signing_key,
        &emp_user.id,
        "InitialStaffPass123!",
    );
    assert!(old_auth.is_err(), "Authentication with old password must fail");

    // 6. Authenticating with new password succeeds
    let new_auth = cloud_service.authenticate_operator_cryptographically(
        &conn,
        &merchant.id,
        &emp_device.id,
        &emp_signing_key,
        &emp_user.id,
        "NewBrandStaffPass456!",
    );
    assert!(new_auth.is_ok(), "Authentication with new password must succeed");
}

// ================================================================================================
// 5. SECURITY REVIEW & CORRECTIVE PATCH REGRESSION TESTS (STAGE 2.3B.5-PATCH)
// ================================================================================================

#[test]
fn test_legacy_user_null_password_hash_device_proof_alone_strictly_rejected() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, _, _, _) = provision_merchant_with_owner_and_password(
        &conn,
        &admin_service,
        &cloud_service,
        "legacy_null_dev",
        "OwnerPass123!",
    );

    // Create a legacy user with password_hash = NULL (unenrolled)
    let legacy_user = cloud_service
        .create_business_user(
            &conn,
            "cbu_legacy_unenrolled_1",
            &merchant.id,
            &business.id,
            "legacy_unenrolled_1",
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
        )
        .expect("Create legacy user with NULL password_hash");

    assert!(legacy_user.password_hash.is_none());

    // Register an active device with Ed25519 key for this merchant
    let (signing_key, pk) = crypto::generate_ed25519_keypair();
    let device = CloudDevice {
        id: "cdev_legacy_dev_1".to_string(),
        merchant_account_id: merchant.id.clone(),
        device_type: CloudDeviceType::Desktop,
        device_name: "Legacy POS".to_string(),
        status: CloudDeviceStatus::Active,
        last_authenticated_at: None,
        last_seen_at: None,
        created_at: crypto::now_iso(),
        updated_at: crypto::now_iso(),
        public_key: Some(pk),
        device_role: Some(CloudUserRole::Employee),
    };
    let repo = CloudRepository::new();
    repo.create_device(&conn, &device).expect("Create device");

    // Request challenge for legacy user
    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &legacy_user.id)
        .expect("Request challenge");

    let now = crypto::now_iso();
    let canonical = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &legacy_user.id,
        &chal.challenge,
        &now,
    )
    .unwrap();
    let sig = sign_payload(&signing_key, &canonical);

    // Attempt 1: Authenticate with device signature alone (password = None)
    let res = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            challenge: chal.challenge.clone(),
            timestamp: now.clone(),
            signature: sig.clone(),
            user_id: legacy_user.id.clone(),
            password: None,
        },
        None,
    );

    assert!(res.is_err(), "Authentication must fail closed for legacy user without enrolled password");
    match res.unwrap_err() {
        CloudError::Unauthorized(msg) => {
            assert!(
                msg.contains("no cloud password enrolled") || msg.contains("Credential enrollment"),
                "Expected fail-closed enrollment message, got: {}",
                msg
            );
        }
        other => panic!("Expected Unauthorized, got: {:?}", other),
    }

    // Verify NO session was created in cloud_sessions
    let session_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_sessions WHERE business_user_id = ?1",
            params![legacy_user.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(session_count, 0, "No cloud session must ever be issued for unenrolled user");
}

#[test]
fn test_legacy_user_null_password_hash_cannot_authenticate_with_arbitrary_password() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, _, _, _) = provision_merchant_with_owner_and_password(
        &conn,
        &admin_service,
        &cloud_service,
        "legacy_null_pwd",
        "OwnerPass123!",
    );

    // Create a legacy user with password_hash = NULL (unenrolled)
    let legacy_user = cloud_service
        .create_business_user(
            &conn,
            "cbu_legacy_unenrolled_2",
            &merchant.id,
            &business.id,
            "legacy_unenrolled_2",
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
        )
        .expect("Create legacy user");

    let (signing_key, pk) = crypto::generate_ed25519_keypair();
    let device = CloudDevice {
        id: "cdev_legacy_dev_2".to_string(),
        merchant_account_id: merchant.id.clone(),
        device_type: CloudDeviceType::Desktop,
        device_name: "Legacy POS 2".to_string(),
        status: CloudDeviceStatus::Active,
        last_authenticated_at: None,
        last_seen_at: None,
        created_at: crypto::now_iso(),
        updated_at: crypto::now_iso(),
        public_key: Some(pk),
        device_role: Some(CloudUserRole::Employee),
    };
    let repo = CloudRepository::new();
    repo.create_device(&conn, &device).expect("Create device");

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &legacy_user.id)
        .expect("Request challenge");

    let now = crypto::now_iso();
    let canonical = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &legacy_user.id,
        &chal.challenge,
        &now,
    )
    .unwrap();
    let sig = sign_payload(&signing_key, &canonical);

    // Attempt: Authenticate by guessing or providing arbitrary password when unenrolled
    let res = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            challenge: chal.challenge.clone(),
            timestamp: now,
            signature: sig,
            user_id: legacy_user.id.clone(),
            password: Some("ArbitraryGuessedPass123!".to_string()),
        },
        None,
    );

    assert!(res.is_err(), "Authentication with arbitrary password must fail closed for unenrolled user");
    match res.unwrap_err() {
        CloudError::Unauthorized(msg) => {
            assert!(msg.contains("no cloud password enrolled") || msg.contains("Credential enrollment"));
        }
        other => panic!("Expected Unauthorized, got: {:?}", other),
    }
}

#[test]
fn test_unauthenticated_credential_enrollment_rejected() {
    let (conn, _, cloud_service, _) = setup_test_db();

    // Call POST /api/v1/account/users/credential without Authorization token
    let req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/account/users/credential".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "userId": "some_user_id",
            "password": "AttackerPass123!",
    })),
        client_ip: None,
    };

    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req);
    assert_eq!(resp.status_code, 401, "Unauthenticated enrollment must return 401 Unauthorized");
    assert_eq!(resp.error_code, Some("UNAUTHORIZED".to_string()));
}

#[test]
fn test_non_owner_credential_enrollment_rejected_via_api() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, _, _, _) = provision_merchant_with_owner_and_password(
        &conn,
        &admin_service,
        &cloud_service,
        "non_owner_api",
        "OwnerPass123!",
    );

    // Create an employee with enrolled password and device
    let emp_user = cloud_service
        .create_business_user_with_password(
            &conn,
            "cbu_staff_enroll_fail",
            &merchant.id,
            &business.id,
            "staff_enroll_fail",
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
            "EmployeeSecret123!",
        )
        .unwrap();

    let (emp_key, emp_pk) = crypto::generate_ed25519_keypair();
    let emp_device = CloudDevice {
        id: "cdev_staff_enroll_dev".to_string(),
        merchant_account_id: merchant.id.clone(),
        device_type: CloudDeviceType::Desktop,
        device_name: "Staff Dev".to_string(),
        status: CloudDeviceStatus::Active,
        last_authenticated_at: None,
        last_seen_at: None,
        created_at: crypto::now_iso(),
        updated_at: crypto::now_iso(),
        public_key: Some(emp_pk),
        device_role: Some(CloudUserRole::Employee),
    };
    let repo = CloudRepository::new();
    repo.create_device(&conn, &emp_device).unwrap();

    // Employee authenticates to obtain a valid employee session token
    let emp_auth = cloud_service
        .authenticate_operator_cryptographically(
            &conn,
            &merchant.id,
            &emp_device.id,
            &emp_key,
            &emp_user.id,
            "EmployeeSecret123!",
        )
        .unwrap();

    // Employee tries to call POST /api/v1/account/users/credential
    let req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/account/users/credential".to_string(),
        token: Some(format!("Bearer {}", emp_auth.token)),
        body: Some(serde_json::json!({
            "userId": emp_user.id,
            "password": "NewEmployeePass123!"
        })),
        client_ip: None,
    };

    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req);
    assert_eq!(resp.status_code, 403, "Non-owner enrollment must return 403 Forbidden");
    assert_eq!(resp.error_code, Some("FORBIDDEN".to_string()));
}

#[test]
fn test_owner_enrolling_legacy_user_then_hybrid_auth_succeeds() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, owner_user, owner_device, owner_signing_key) =
        provision_merchant_with_owner_and_password(
            &conn,
            &admin_service,
            &cloud_service,
            "owner_enroll_leg",
            "OwnerPass123!",
        );

    // Create a legacy user with NULL password
    let legacy_emp = cloud_service
        .create_business_user(
            &conn,
            "cbu_legacy_to_enroll",
            &merchant.id,
            &business.id,
            "legacy_cashier",
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
        )
        .unwrap();
    assert!(legacy_emp.password_hash.is_none());

    // Owner authenticates
    let owner_auth = cloud_service
        .authenticate_operator_cryptographically(
            &conn,
            &merchant.id,
            &owner_device.id,
            &owner_signing_key,
            &owner_user.id,
            "OwnerPass123!",
        )
        .unwrap();

    // Owner enrolls credential for the legacy employee via API router
    let enroll_req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/account/users/credential".to_string(),
        token: Some(format!("Bearer {}", owner_auth.token)),
        body: Some(serde_json::json!({
            "userId": legacy_emp.id,
            "password": "NewlyEnrolledPass123!"
        })),
        client_ip: None,
    };

    let enroll_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &enroll_req);
    assert_eq!(enroll_resp.status_code, 200, "Owner credential enrollment must return 200 OK");
    assert_eq!(enroll_resp.data.as_ref().unwrap()["success"], true);

    // Employee registers device
    let (emp_key, emp_pk) = crypto::generate_ed25519_keypair();
    let emp_dev = CloudDevice {
        id: "cdev_leg_enrolled_dev".to_string(),
        merchant_account_id: merchant.id.clone(),
        device_type: CloudDeviceType::Desktop,
        device_name: "Cashier Station".to_string(),
        status: CloudDeviceStatus::Active,
        last_authenticated_at: None,
        last_seen_at: None,
        created_at: crypto::now_iso(),
        updated_at: crypto::now_iso(),
        public_key: Some(emp_pk),
        device_role: Some(CloudUserRole::Employee),
    };
    let repo = CloudRepository::new();
    repo.create_device(&conn, &emp_dev).unwrap();

    // Employee now authenticates with the newly enrolled credential + device proof -> SUCCEEDS
    let emp_auth = cloud_service
        .authenticate_operator_cryptographically(
            &conn,
            &merchant.id,
            &emp_dev.id,
            &emp_key,
            &legacy_emp.id,
            "NewlyEnrolledPass123!",
        )
        .expect("Hybrid operator auth must succeed after owner credential enrollment");

    assert!(!emp_auth.token.is_empty());
    assert_eq!(emp_auth.session.role, CloudUserRole::Employee);
    assert_eq!(emp_auth.user.user_id, legacy_emp.user_id);
}

#[test]
fn test_platform_admin_enrolling_legacy_owner_then_hybrid_auth_succeeds() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();

    // Platform admin logs in
    let admin_login = login_admin_with_mfa(&conn, &admin_service, "superadmin", "SecureAdminPassword123!");

    let admin_ctx = admin_service
        .validate_session(&conn, &admin_login.token)
        .expect("Admin context");

    // Provision a legacy merchant account with owner_password = None (unenrolled owner)
    let merchant_id = "cma_legacy_owner_prov".to_string();
    let prov = admin_service
        .provision_merchant_account(
            &conn,
            &admin_ctx,
            ProvisionMerchantAccountInput {
                merchant_name: "Legacy Provisioned Store".to_string(),
                business_name: None,
                merchant_account_id: Some(merchant_id.clone()),
                business_id: None,
                owner_user_id: None,
                owner_password: None, // Legacy unenrolled owner
            },
            None,
        )
        .unwrap();

    let (signing_key, pk_hex) = crypto::generate_ed25519_keypair();
    let boot_token = prov.bootstrap_token.unwrap();
    let claim_resp = cloud_service
        .claim_bootstrap_device_enrollment(
            &conn,
            ClaimBootstrapInput {
                token: boot_token,
                merchant_account_id: Some(merchant_id.clone()),
                device_name: "Primary POS".to_string(),
                device_type: CloudDeviceType::Desktop,
                public_key: pk_hex,
            },
            None,
        )
        .unwrap();

    // Owner tries to authenticate before admin enrollment -> FAILS CLOSED
    let auth_fail = cloud_service.authenticate_operator_cryptographically(
        &conn,
        &merchant_id,
        &claim_resp.device.id,
        &signing_key,
        &claim_resp.owner_user_id,
        "AnyPass123!",
    );
    assert!(auth_fail.is_err(), "Unenrolled owner must not be able to authenticate");

    // Platform admin enrolls credential for the legacy owner via admin route
    let admin_enroll_req = CloudApiRequest {
        method: "POST".to_string(),
        path: format!("/api/v1/admin/merchants/{}/credential", merchant_id),
        token: Some(format!("Bearer {}", admin_login.token)),
        body: Some(serde_json::json!({
            "userId": claim_resp.owner_user_id,
            "password": "AdminEnrolledPass123!"
        })),
        client_ip: None,
    };

    let admin_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &admin_enroll_req);
    assert_eq!(admin_resp.status_code, 200, "Platform admin credential enrollment must return 200 OK");
    assert_eq!(admin_resp.data.as_ref().unwrap()["success"], true);

    // Owner now authenticates successfully with the admin-enrolled credential + device proof
    let auth_ok = cloud_service
        .authenticate_operator_cryptographically(
            &conn,
            &merchant_id,
            &claim_resp.device.id,
            &signing_key,
            &claim_resp.owner_user_id,
            "AdminEnrolledPass123!",
        )
        .expect("Owner authentication must succeed after admin enrollment");

    assert_eq!(auth_ok.session.role, CloudUserRole::Owner);
    assert_eq!(auth_ok.session.status, CloudSessionStatus::Active);
}

#[test]
fn test_user_password_change_api_lifecycle() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, signing_key) = provision_merchant_with_owner_and_password(
        &conn,
        &admin_service,
        &cloud_service,
        "pwd_change_api",
        "OriginalPass123!",
    );

    // Authenticate to get valid bearer token
    let auth = cloud_service
        .authenticate_operator_cryptographically(
            &conn,
            &merchant.id,
            &device.id,
            &signing_key,
            &user.id,
            "OriginalPass123!",
        )
        .unwrap();

    // 1. Password change with wrong current password -> 401
    let wrong_req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/account/password".to_string(),
        token: Some(format!("Bearer {}", auth.token)),
        body: Some(serde_json::json!({
            "currentPassword": "WrongCurrentPass123!",
            "newPassword": "ValidBrandNewPass456!"
        })),
        client_ip: None,
    };
    let wrong_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &wrong_req);
    assert_eq!(wrong_resp.status_code, 401);

    // 2. Password change with short new password (< 8 chars) -> 400
    let short_req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/account/password".to_string(),
        token: Some(format!("Bearer {}", auth.token)),
        body: Some(serde_json::json!({
            "currentPassword": "OriginalPass123!",
            "newPassword": "short"
        })),
        client_ip: None,
    };
    let short_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &short_req);
    assert_eq!(short_resp.status_code, 400);

    // 3. Valid password change -> 200 OK
    let ok_req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/account/password".to_string(),
        token: Some(format!("Bearer {}", auth.token)),
        body: Some(serde_json::json!({
            "currentPassword": "OriginalPass123!",
            "newPassword": "ValidBrandNewPass456!"
        })),
        client_ip: None,
    };
    let ok_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &ok_req);
    assert_eq!(ok_resp.status_code, 200);
    assert_eq!(ok_resp.data.as_ref().unwrap()["success"], true);

    // 4. Authenticating with old password fails
    let old_auth = cloud_service.authenticate_operator_cryptographically(
        &conn,
        &merchant.id,
        &device.id,
        &signing_key,
        &user.id,
        "OriginalPass123!",
    );
    assert!(old_auth.is_err(), "Old password must fail authentication");

    // 5. Authenticating with new password succeeds
    let new_auth = cloud_service.authenticate_operator_cryptographically(
        &conn,
        &merchant.id,
        &device.id,
        &signing_key,
        &user.id,
        "ValidBrandNewPass456!",
    );
    assert!(new_auth.is_ok(), "New password must authenticate successfully");
}

#[test]
fn test_platform_admin_and_merchant_two_way_token_isolation() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, signing_key) = provision_merchant_with_owner_and_password(
        &conn,
        &admin_service,
        &cloud_service,
        "isolation_test",
        "OwnerPass123!",
    );

    // Platform admin logs in
    let admin_login = login_admin_with_mfa(&conn, &admin_service, "superadmin", "SecureAdminPassword123!");

    // Merchant owner logs in
    let merchant_auth = cloud_service
        .authenticate_operator_cryptographically(
            &conn,
            &merchant.id,
            &device.id,
            &signing_key,
            &user.id,
            "OwnerPass123!",
        )
        .unwrap();

    // 1. Platform admin token sent to merchant endpoint (/api/v1/account) -> 403 Forbidden
    let admin_to_merchant = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/account".to_string(),
        token: Some(format!("Bearer {}", admin_login.token)),
        body: None,
        client_ip: None,
    };
    let resp1 = CloudApiRouter::dispatch(&conn, &cloud_service, &admin_to_merchant);
    assert_eq!(resp1.status_code, 403, "Platform admin token cannot access merchant endpoints");

    // 2. Merchant session token sent to platform admin endpoint (/api/v1/admin/dashboard) -> 403 Forbidden
    let merchant_to_admin = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/admin/dashboard".to_string(),
        token: Some(format!("Bearer {}", merchant_auth.token)),
        body: None,
        client_ip: None,
    };
    let resp2 = CloudApiRouter::dispatch(&conn, &cloud_service, &merchant_to_admin);
    assert_eq!(resp2.status_code, 403, "Merchant session token cannot access admin endpoints");
}


// ================================================================================================
// 10. STAGE 2.3B.5-FIX1 SECURITY REGRESSION TESTS: CREDENTIAL ENROLLMENT & ATOMIC AUDIT LOGGING
// ================================================================================================

#[test]
fn test_first_time_enrollment_rejects_existing_password_hash_admin() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, owner_user, owner_device, owner_signing_key) =
        provision_merchant_with_owner_and_password(
            &conn,
            &admin_service,
            &cloud_service,
            "admin_reject_existing",
            "InitialOwnerPass123!",
        );

    // Platform admin logs in
    let admin_login = login_admin_with_mfa(&conn, &admin_service, "superadmin", "SecureAdminPassword123!");

    let admin_ctx = admin_service
        .validate_session(&conn, &admin_login.token)
        .expect("Admin session valid");

    // Attempting to enroll when user already has an enrolled password must be rejected with Conflict
    let conflict_result = admin_service.enroll_merchant_user_credential(
        &conn,
        &admin_ctx,
        &merchant.id,
        &owner_user.id,
        "MaliciousNewPassword123!",
    );

    assert!(conflict_result.is_err(), "Must reject overwriting existing credentials");
    match conflict_result.unwrap_err() {
        ControlCenterError::Conflict(msg) => {
            assert!(
                msg.contains("User already has an enrolled cloud credential. First-time enrollment cannot overwrite existing credentials."),
                "Unexpected conflict message: {}", msg
            );
        }
        other => panic!("Expected Conflict error, got: {:?}", other),
    }

    // Verify via HTTP API endpoint as well: POST /api/v1/admin/merchants/{id}/credential -> 409 Conflict
    let req = CloudApiRequest {
        method: "POST".to_string(),
        path: format!("/api/v1/admin/merchants/{}/credential", merchant.id),
        token: Some(format!("Bearer {}", admin_login.token)),
        body: Some(serde_json::json!({
            "userId": owner_user.user_id,
            "password": "MaliciousNewPassword123!"
        })),
        client_ip: None,
    };
    let api_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req);
    assert_eq!(api_resp.status_code, 409, "API must return HTTP 409 Conflict");
    assert_eq!(api_resp.error_code.as_deref(), Some("CONFLICT"));

    // Verify original password is still intact and can authenticate
    let auth = cloud_service.authenticate_operator_cryptographically(
        &conn,
        &merchant.id,
        &owner_device.id,
        &owner_signing_key,
        &owner_user.id,
        "InitialOwnerPass123!",
    );
    assert!(auth.is_ok(), "Original password must remain functional");
}

#[test]
fn test_first_time_enrollment_rejects_existing_password_hash_owner() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, owner_user, owner_device, owner_signing_key) =
        provision_merchant_with_owner_and_password(
            &conn,
            &admin_service,
            &cloud_service,
            "owner_reject_existing",
            "OwnerSecretPass123!",
        );

    // Create employee user initially without password
    let emp_user = cloud_service
        .create_business_user(
            &conn,
            "cbu_staff_reject_test",
            &merchant.id,
            &business.id,
            "staff_reject_test",
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
        )
        .expect("Create user without initial password");

    let owner_auth = cloud_service
        .authenticate_operator_cryptographically(
            &conn,
            &merchant.id,
            &owner_device.id,
            &owner_signing_key,
            &owner_user.id,
            "OwnerSecretPass123!",
        )
        .expect("Owner login");

    let owner_ctx = cloud_service
        .validate_session(&conn, &owner_auth.token)
        .expect("Owner session context");

    // 1. First-time enrollment succeeds for employee user
    let enroll_ok = cloud_service
        .enroll_user_credential(&conn, &owner_ctx, &emp_user.id, "StaffOriginalPass123!")
        .expect("First-time enrollment must succeed");
    assert!(enroll_ok.success);

    // 2. Second enrollment attempt against the same user must be rejected with Conflict
    let conflict_result = cloud_service.enroll_user_credential(
        &conn,
        &owner_ctx,
        &emp_user.id,
        "StaffOverwritingPass123!",
    );

    assert!(conflict_result.is_err(), "Must reject overwriting existing credentials");
    match conflict_result.unwrap_err() {
        CloudError::Conflict(msg) => {
            assert!(
                msg.contains("User already has an enrolled cloud credential. First-time enrollment cannot overwrite existing credentials."),
                "Unexpected conflict message: {}", msg
            );
        }
        other => panic!("Expected Conflict error, got: {:?}", other),
    }

    // 3. Verify via HTTP API endpoint as well: POST /api/v1/account/users/credential -> 409 Conflict
    let req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/account/users/credential".to_string(),
        token: Some(format!("Bearer {}", owner_auth.token)),
        body: Some(serde_json::json!({
            "userId": emp_user.user_id,
            "password": "StaffOverwritingPass123!"
        })),
        client_ip: None,
    };
    let api_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req);
    assert_eq!(api_resp.status_code, 409, "API must return HTTP 409 Conflict");
    assert_eq!(api_resp.error_code.as_deref(), Some("CONFLICT"));
}

#[test]
fn test_owner_self_enrollment_blocked_at_service_and_api() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, owner_user, owner_device, owner_signing_key) =
        provision_merchant_with_owner_and_password(
            &conn,
            &admin_service,
            &cloud_service,
            "owner_self_enroll",
            "OwnerInitialPass123!",
        );

    let owner_auth = cloud_service
        .authenticate_operator_cryptographically(
            &conn,
            &merchant.id,
            &owner_device.id,
            &owner_signing_key,
            &owner_user.id,
            "OwnerInitialPass123!",
        )
        .expect("Owner login");

    let owner_ctx = cloud_service
        .validate_session(&conn, &owner_auth.token)
        .expect("Owner session context");

    // 1. Owner attempts self-enrollment via user_id -> 403 Forbidden
    let self_enroll_by_user_id = cloud_service.enroll_user_credential(
        &conn,
        &owner_ctx,
        &owner_user.user_id,
        "BypassPassword123!",
    );
    assert!(self_enroll_by_user_id.is_err());
    match self_enroll_by_user_id.unwrap_err() {
        CloudError::Forbidden(msg) => {
            assert!(
                msg.contains("Merchant owners cannot enroll credentials for their own account; use /api/v1/account/password with current password verification."),
                "Unexpected message: {}", msg
            );
        }
        other => panic!("Expected Forbidden, got: {:?}", other),
    }

    // 2. Owner attempts self-enrollment via entity id -> 403 Forbidden
    let self_enroll_by_id = cloud_service.enroll_user_credential(
        &conn,
        &owner_ctx,
        &owner_user.id,
        "BypassPassword123!",
    );
    assert!(self_enroll_by_id.is_err());
    match self_enroll_by_id.unwrap_err() {
        CloudError::Forbidden(msg) => {
            assert!(
                msg.contains("Merchant owners cannot enroll credentials for their own account; use /api/v1/account/password with current password verification."),
                "Unexpected message: {}", msg
            );
        }
        other => panic!("Expected Forbidden, got: {:?}", other),
    }

    // 3. API dispatch test: POST /api/v1/account/users/credential targeting self -> 403 Forbidden
    let req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/account/users/credential".to_string(),
        token: Some(format!("Bearer {}", owner_auth.token)),
        body: Some(serde_json::json!({
            "userId": owner_user.user_id,
            "password": "BypassPassword123!"
        })),
        client_ip: None,
    };
    let api_resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req);
    assert_eq!(api_resp.status_code, 403, "Self enrollment must be 403 Forbidden");
    assert_eq!(api_resp.error_code.as_deref(), Some("FORBIDDEN"));
}

#[test]
fn test_owner_password_change_requires_valid_current_password() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, owner_user, owner_device, owner_signing_key) =
        provision_merchant_with_owner_and_password(
            &conn,
            &admin_service,
            &cloud_service,
            "owner_pwd_change",
            "CurrentStrongPass123!",
        );

    let owner_auth = cloud_service
        .authenticate_operator_cryptographically(
            &conn,
            &merchant.id,
            &owner_device.id,
            &owner_signing_key,
            &owner_user.id,
            "CurrentStrongPass123!",
        )
        .expect("Owner login");

    let owner_ctx = cloud_service
        .validate_session(&conn, &owner_auth.token)
        .expect("Owner session context");

    // 1. Password change with wrong current password -> 401 Unauthorized
    let wrong_pwd_result = cloud_service.change_user_password(
        &conn,
        &owner_ctx,
        "WrongCurrentPassword!",
        "NewStrongPass456!",
    );
    assert!(wrong_pwd_result.is_err());
    match wrong_pwd_result.unwrap_err() {
        CloudError::Unauthorized(msg) => {
            assert!(msg.contains("Current password is incorrect"));
        }
        other => panic!("Expected Unauthorized, got: {:?}", other),
    }

    // API check with wrong password -> 401
    let api_req_wrong = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/account/password".to_string(),
        token: Some(format!("Bearer {}", owner_auth.token)),
        body: Some(serde_json::json!({
            "currentPassword": "WrongCurrentPassword!",
            "newPassword": "NewStrongPass456!"
        })),
        client_ip: None,
    };
    let resp_wrong = CloudApiRouter::dispatch(&conn, &cloud_service, &api_req_wrong);
    assert_eq!(resp_wrong.status_code, 401);

    // 2. Password change with correct current password -> 200 OK
    let change_ok = cloud_service.change_user_password(
        &conn,
        &owner_ctx,
        "CurrentStrongPass123!",
        "NewStrongPass456!",
    );
    assert!(change_ok.is_ok(), "Password change with correct current password must succeed");

    // 3. Verify owner can authenticate with new password
    let new_auth = cloud_service.authenticate_operator_cryptographically(
        &conn,
        &merchant.id,
        &owner_device.id,
        &owner_signing_key,
        &owner_user.id,
        "NewStrongPass456!",
    );
    assert!(new_auth.is_ok(), "Authentication with newly changed password must succeed");

    // 4. Verify old password no longer works
    let old_auth = cloud_service.authenticate_operator_cryptographically(
        &conn,
        &merchant.id,
        &owner_device.id,
        &owner_signing_key,
        &owner_user.id,
        "CurrentStrongPass123!",
    );
    assert!(old_auth.is_err(), "Authentication with old password must fail");
}

#[test]
fn test_atomic_audit_logging_and_transaction_rollback_on_audit_failure() {
    let (conn, admin_service, cloud_service, repo) = setup_test_db();
    let (merchant, business, _, _, _) =
        provision_merchant_with_owner_and_password(
            &conn,
            &admin_service,
            &cloud_service,
            "atomic_audit",
            "OwnerPass123!",
        );

    // Create an unenrolled employee user (password_hash is NULL)
    let unenrolled_user = cloud_service
        .create_business_user(
            &conn,
            "cbu_atomic_test",
            &merchant.id,
            &business.id,
            "staff_atomic_test",
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
        )
        .expect("Create user without password");

    let initial_user = repo
        .get_business_user_by_id(&conn, &unenrolled_user.id)
        .unwrap()
        .unwrap();
    assert!(initial_user.password_hash.is_none());

    let admin_login = login_admin_with_mfa(&conn, &admin_service, "superadmin", "SecureAdminPassword123!");

    let admin_ctx = admin_service
        .validate_session(&conn, &admin_login.token)
        .expect("Admin session valid");

    // Install an SQLite trigger that simulates an audit table write failure
    conn.execute_batch(
        "CREATE TRIGGER trigger_fail_admin_audit
         BEFORE INSERT ON cloud_audit_logs
         WHEN NEW.action = 'ADMIN_CREDENTIAL_ENROLLED'
         BEGIN
             SELECT RAISE(ABORT, 'Simulated audit log disk error');
         END;",
    )
    .expect("Install trigger");

    // Attempt enrollment - must fail because audit log insert aborts
    let result = admin_service.enroll_merchant_user_credential(
        &conn,
        &admin_ctx,
        &merchant.id,
        &unenrolled_user.id,
        "PasswordNeverCommitted123!",
    );

    assert!(result.is_err(), "Enrollment must fail if audit logging fails");

    // CRUCIAL VERIFICATION: Transaction rollback verified
    // User's password_hash must STILL be NULL! No partial update was committed!
    let post_fail_user = repo
        .get_business_user_by_id(&conn, &unenrolled_user.id)
        .unwrap()
        .unwrap();
    assert!(
        post_fail_user.password_hash.is_none(),
        "Transaction rollback must leave password_hash as NULL if audit log fails"
    );

    // Remove the failure trigger
    conn.execute_batch("DROP TRIGGER trigger_fail_admin_audit;").unwrap();

    // Now enrollment must succeed cleanly
    let success_result = admin_service.enroll_merchant_user_credential(
        &conn,
        &admin_ctx,
        &merchant.id,
        &unenrolled_user.id,
        "PasswordCommitted123!",
    );
    assert!(success_result.is_ok(), "Enrollment succeeds when audit logging succeeds");

    // User's password_hash is now populated
    let post_success_user = repo
        .get_business_user_by_id(&conn, &unenrolled_user.id)
        .unwrap()
        .unwrap();
    assert!(post_success_user.password_hash.is_some());

    // Audit log was cleanly recorded
    let logs = repo
        .get_audit_logs_by_merchant(&conn, &merchant.id, 50)
        .unwrap();
    let audit_entry = logs
        .iter()
        .find(|l| l.action == "ADMIN_CREDENTIAL_ENROLLED" && l.entity_id.as_deref() == Some(&unenrolled_user.id))
        .expect("Audit log must exist");

    // Verify secret redaction: plaintext password must never appear in audit details
    assert!(
        !audit_entry.details.as_deref().unwrap_or("").contains("PasswordCommitted123!"),
        "Secrets must never be stored in audit logs"
    );
}

#[test]
fn test_first_time_enrollment_with_empty_string_password_hash_allowed() {
    let (conn, admin_service, cloud_service, repo) = setup_test_db();
    let (merchant, business, _, _, _) =
        provision_merchant_with_owner_and_password(
            &conn,
            &admin_service,
            &cloud_service,
            "empty_hash_test",
            "OwnerPass123!",
        );

    // Create a user and simulate legacy database row with empty string password_hash ("")
    let user = cloud_service
        .create_business_user(
            &conn,
            "cbu_empty_pwd_test",
            &merchant.id,
            &business.id,
            "staff_empty_pwd",
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
        )
        .unwrap();

    conn.execute(
        "UPDATE cloud_business_users SET password_hash = '' WHERE id = ?1",
        rusqlite::params![user.id],
    )
    .unwrap();

    let admin_login = login_admin_with_mfa(&conn, &admin_service, "superadmin", "SecureAdminPassword123!");

    let admin_ctx = admin_service
        .validate_session(&conn, &admin_login.token)
        .unwrap();

    // First-time enrollment on empty password_hash must succeed
    let enroll_result = admin_service.enroll_merchant_user_credential(
        &conn,
        &admin_ctx,
        &merchant.id,
        &user.id,
        "ValidNewPassword123!",
    );
    assert!(enroll_result.is_ok(), "First-time enrollment must treat empty string as unenrolled");

    let updated_user = repo.get_business_user_by_id(&conn, &user.id).unwrap().unwrap();
    assert!(updated_user.password_hash.is_some());
    assert!(!updated_user.password_hash.as_ref().unwrap().is_empty());
}


#[test]
fn test_concurrent_first_time_enrollment_race_safety_admin() {
    let db_path = std::env::temp_dir().join(format!(
        "merchant_os_admin_enroll_race_{}.db",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));

    let (admin_token, merchant_id, unenrolled_user_id) = {
        let mut conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.pragma_update(None, "busy_timeout", 5000).unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        run_sync_migrations(&mut conn).unwrap();

        let admin_service = ControlCenterService::new();
        let cloud_service = CloudService::new();

        admin_service
            .create_platform_admin(
                &conn,
                "padmin_race_root",
                "superadmin_race",
                "SecureAdminPassword123!",
                "Platform Admin Race",
                PlatformAdminRole::PlatformAdmin,
            )
            .unwrap();

        let admin_login = login_admin_with_mfa(&conn, &admin_service, "superadmin_race", "SecureAdminPassword123!");

        let merchant = cloud_service
            .create_merchant_account(&conn, "cma_race_admin", Some("Race Admin Merchant"), CloudMerchantAccountStatus::Active)
            .unwrap();

        let business = cloud_service
            .create_business(&conn, "cbiz_race_admin", &merchant.id, "Race Admin Biz", CloudBusinessStatus::Active)
            .unwrap();

        let unenrolled = cloud_service
            .create_business_user(
                &conn,
                "cbu_race_target",
                &merchant.id,
                &business.id,
                "staff_race_target",
                CloudUserRole::Employee,
                CloudBusinessUserStatus::Active,
            )
            .unwrap();

        (admin_login.token, merchant.id, unenrolled.user_id)
    };

    let thread_count = 4;
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(thread_count));
    let mut handles = Vec::new();

    for i in 0..thread_count {
        let b = std::sync::Arc::clone(&barrier);
        let path = db_path.clone();
        let tok = admin_token.clone();
        let mid = merchant_id.clone();
        let uid = unenrolled_user_id.clone();
        let candidate_pwd = format!("RacerPassword{}!", i);

        let handle = std::thread::spawn(move || {
            let conn = Connection::open(&path).unwrap();
            conn.pragma_update(None, "busy_timeout", 5000).unwrap();

            let cloud_service = CloudService::new();
            let req = CloudApiRequest {
                method: "POST".to_string(),
                path: format!("/api/v1/admin/merchants/{}/credential", mid),
                token: Some(format!("Bearer {}", tok)),
                body: Some(serde_json::json!({
                    "userId": uid,
                    "password": candidate_pwd
                })),
        client_ip: None,
    };

            b.wait();
            (candidate_pwd, CloudApiRouter::dispatch(&conn, &cloud_service, &req))
        });

        handles.push(handle);
    }

    let mut successes = Vec::new();
    let mut conflicts = 0;

    for handle in handles {
        let (pwd, resp) = handle.join().expect("Racer thread panicked");
        if resp.status_code == 200 {
            successes.push(pwd);
        } else if resp.status_code == 409 {
            conflicts += 1;
            assert_eq!(resp.error_code.as_deref(), Some("CONFLICT"));
        } else {
            panic!("Unexpected response status: {} error: {:?}", resp.status_code, resp.error);
        }
    }

    assert_eq!(successes.len(), 1, "Exactly one first-time enrollment must succeed");
    assert_eq!(conflicts, thread_count - 1, "All other concurrent attempts must be rejected with 409 Conflict");

    // Verify DB integrity
    let verify_conn = Connection::open(&db_path).unwrap();
    let repo = CloudRepository::new();
    let final_user = repo
        .get_business_user_by_merchant_and_user_id(&verify_conn, &merchant_id, &unenrolled_user_id)
        .unwrap()
        .unwrap();

    let final_hash = final_user.password_hash.expect("Password hash must exist");
    let winning_pwd = &successes[0];

    assert!(
        verify_password(winning_pwd, &final_hash).unwrap(),
        "The winning thread's password must verify against the stored hash"
    );

    // Verify audit logs: exactly ONE enrollment audit log must exist
    let audit_logs = repo.get_audit_logs_by_merchant(&verify_conn, &merchant_id, 50).unwrap();
    let enrollment_logs: Vec<_> = audit_logs
        .iter()
        .filter(|l| l.action == "ADMIN_CREDENTIAL_ENROLLED")
        .collect();
    assert_eq!(enrollment_logs.len(), 1, "Exactly one audit event must exist");

    // Clean up temp files
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}

#[test]
fn test_concurrent_first_time_enrollment_race_safety_owner() {
    let db_path = std::env::temp_dir().join(format!(
        "merchant_os_owner_enroll_race_{}.db",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));

    let (owner_token, merchant_id, unenrolled_user_id) = {
        let mut conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.pragma_update(None, "busy_timeout", 5000).unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        run_sync_migrations(&mut conn).unwrap();

        let admin_service = ControlCenterService::new();
        let cloud_service = CloudService::new();

        admin_service
            .create_platform_admin(
                &conn,
                "padmin_owner_race",
                "superadmin",
                "SecureAdminPassword123!",
                "Platform Admin",
                PlatformAdminRole::PlatformAdmin,
            )
            .unwrap();

        let (merchant, business, owner_user, owner_device, owner_signing_key) =
            provision_merchant_with_owner_and_password(
                &conn,
                &admin_service,
                &cloud_service,
                "owner_race_m",
                "OwnerPass123!",
            );

        let owner_auth = cloud_service
            .authenticate_operator_cryptographically(
                &conn,
                &merchant.id,
                &owner_device.id,
                &owner_signing_key,
                &owner_user.id,
                "OwnerPass123!",
            )
            .unwrap();

        let unenrolled = cloud_service
            .create_business_user(
                &conn,
                "cbu_owner_race_target",
                &merchant.id,
                &business.id,
                "staff_owner_race_target",
                CloudUserRole::Employee,
                CloudBusinessUserStatus::Active,
            )
            .unwrap();

        (owner_auth.token, merchant.id, unenrolled.user_id)
    };

    let thread_count = 4;
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(thread_count));
    let mut handles = Vec::new();

    for i in 0..thread_count {
        let b = std::sync::Arc::clone(&barrier);
        let path = db_path.clone();
        let tok = owner_token.clone();
        let uid = unenrolled_user_id.clone();
        let candidate_pwd = format!("OwnerRacerPwd{}!", i);

        let handle = std::thread::spawn(move || {
            let conn = Connection::open(&path).unwrap();
            conn.pragma_update(None, "busy_timeout", 5000).unwrap();

            let cloud_service = CloudService::new();
            let req = CloudApiRequest {
                method: "POST".to_string(),
                path: "/api/v1/account/users/credential".to_string(),
                token: Some(format!("Bearer {}", tok)),
                body: Some(serde_json::json!({
                    "userId": uid,
                    "password": candidate_pwd
                })),
        client_ip: None,
    };

            b.wait();
            (candidate_pwd, CloudApiRouter::dispatch(&conn, &cloud_service, &req))
        });

        handles.push(handle);
    }

    let mut successes = Vec::new();
    let mut conflicts = 0;

    for handle in handles {
        let (pwd, resp) = handle.join().expect("Racer thread panicked");
        if resp.status_code == 200 {
            successes.push(pwd);
        } else if resp.status_code == 409 {
            conflicts += 1;
            assert_eq!(resp.error_code.as_deref(), Some("CONFLICT"));
        } else {
            panic!("Unexpected response status: {} error: {:?}", resp.status_code, resp.error);
        }
    }

    assert_eq!(successes.len(), 1, "Exactly one owner enrollment must succeed");
    assert_eq!(conflicts, thread_count - 1, "All other concurrent attempts must be rejected with 409 Conflict");

    // Verify DB integrity
    let verify_conn = Connection::open(&db_path).unwrap();
    let repo = CloudRepository::new();
    let final_user = repo
        .get_business_user_by_merchant_and_user_id(&verify_conn, &merchant_id, &unenrolled_user_id)
        .unwrap()
        .unwrap();

    let final_hash = final_user.password_hash.expect("Password hash must exist");
    let winning_pwd = &successes[0];

    assert!(
        verify_password(winning_pwd, &final_hash).unwrap(),
        "The winning thread's password must verify against the stored hash"
    );

    // Verify audit logs: exactly ONE enrollment audit log must exist
    let audit_logs = repo.get_audit_logs_by_merchant(&verify_conn, &merchant_id, 50).unwrap();
    let enrollment_logs: Vec<_> = audit_logs
        .iter()
        .filter(|l| l.action == "CREDENTIAL_ENROLLED" && l.entity_id.as_deref() == Some(&final_user.id))
        .collect();
    assert_eq!(enrollment_logs.len(), 1, "Exactly one audit event must exist");

    // Clean up temp files
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
}
