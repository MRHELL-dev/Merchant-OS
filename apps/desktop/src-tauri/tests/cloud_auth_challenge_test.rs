use ed25519_dalek::{Signer, SigningKey};
use rusqlite::{params, Connection};
use std::sync::{Arc, Mutex};
use std::thread;

use desktop_lib::cloud::api::CloudApiRouter;
use desktop_lib::cloud::crypto;
use desktop_lib::cloud::error::CloudError;
use desktop_lib::cloud::models::*;
use desktop_lib::cloud::repository::CloudRepository;
use desktop_lib::cloud::service::CloudService;
use desktop_lib::control_center::models::*;
use desktop_lib::control_center::service::ControlCenterService;
use desktop_lib::db::migration::run_sync_migrations;

// ================================================================================================
// TEST FIXTURES & SETUP HELPERS
// ================================================================================================

fn setup_test_db() -> (Connection, ControlCenterService, CloudService, CloudRepository) {
    let mut conn = Connection::open_in_memory().expect("Open in-memory SQLite DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_sync_migrations(&mut conn).expect("Run migrations up to V12");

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
    let signing_key = SigningKey::from_bytes(&[0x42u8; 32]);
    let cred_id = format!("cred_test_mfa_{}", admin.id);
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
                        id: format!("pk_test_mfa_{}", admin.id),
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

fn provision_merchant_with_device(
    conn: &Connection,
    admin_service: &ControlCenterService,
    cloud_service: &CloudService,
    prefix: &str,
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
        .expect("Validate admin session");

    let merchant_id = format!("cmacct_{}", prefix);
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
                owner_password: Some("SecureOwnerPassword123!".to_string()),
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
                merchant_account_id: Some(merchant_id.clone()),
                device_name: format!("POS Device {}", prefix),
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
            &merchant_id,
            &claim_resp.device.id,
            &signing_key,
            &claim_resp.owner_user_id,
            "SecureOwnerPassword123!",
        )
        .expect("Authenticate owner session");

    (
        claim_resp.merchant_account,
        claim_resp.business,
        auth_resp.user,
        claim_resp.device,
        signing_key,
    )
}

fn sign_payload(key: &SigningKey, payload: &str) -> String {
    let sig = key.sign(payload.as_bytes());
    hex::encode(sig.to_bytes())
}

// ================================================================================================

fn provision_merchant_with_device_and_token(
    conn: &Connection,
    admin_service: &ControlCenterService,
    cloud_service: &CloudService,
    prefix: &str,
) -> (
    CloudMerchantAccount,
    CloudBusiness,
    CloudBusinessUser,
    CloudDevice,
    String,
    SigningKey,
) {
    let (merchant, business, user, device, signing_key) =
        provision_merchant_with_device(conn, admin_service, cloud_service, prefix);

    let chal = cloud_service
        .request_auth_challenge(conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge for token");
    let now = crypto::now_iso();
    let payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal.challenge,
        &now,
    )
    .unwrap();
    let sig = sign_payload(&signing_key, &payload);
    let auth = cloud_service
        .authenticate_with_challenge(
            conn,
            CloudVerifyChallengeInput {
                merchant_account_id: merchant.id.clone(),
                device_id: device.id.clone(),
                challenge: chal.challenge,
                timestamp: now,
                signature: sig,
                
                user_id: user.id.clone(),
                password: Some("SecureOwnerPassword123!".to_string()),
            },
            None,
        )
        .expect("Authenticate token");

    (merchant, business, user, device, auth.token, signing_key)
}

// 1. AUTHENTICATION CHALLENGE REQUEST TESTS
// ================================================================================================

#[test]
fn test_challenge_request_unknown_device_fails() {
    let (conn, _, cloud_service, _) = setup_test_db();

    let result = cloud_service.request_auth_challenge(
        &conn,
        "cmacct_nonexistent",
        "cdev_nonexistent",
        "usr_nonexistent",
    );

    assert!(result.is_err());
    match result.unwrap_err() {
        CloudError::NotFound(msg) => assert!(msg.contains("not found")),
        other => panic!("Expected NotFound, got: {:?}", other),
    }
}

#[test]
fn test_challenge_request_revoked_device_fails() {
    let (conn, admin_service, cloud_service, repo) = setup_test_db();
    let (merchant, _, user, device, _) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "revoked_dev");

    // Revoke the device
    repo.update_device_status(&conn, &device.id, CloudDeviceStatus::Revoked, &crypto::now_iso())
        .expect("Revoke device");

    let result = cloud_service.request_auth_challenge(
        &conn,
        &merchant.id,
        &device.id,
        &user.id,
    );

    assert!(result.is_err());
    match result.unwrap_err() {
        CloudError::DeviceRevoked(msg) => assert!(msg.contains("revoked") || msg.contains("inactive")),
        CloudError::Forbidden(msg) => assert!(msg.contains("revoked") || msg.contains("inactive")),
        other => panic!("Expected DeviceRevoked or Forbidden, got: {:?}", other),
    }
}

#[test]
fn test_challenge_request_device_without_public_key_fails() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, _) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "no_pubkey_dev");

    // Clear enrolled public key
    conn.execute(
        "UPDATE cloud_devices SET public_key = NULL WHERE id = ?1",
        params![device.id],
    )
    .expect("Clear device public key");

    let result = cloud_service.request_auth_challenge(
        &conn,
        &merchant.id,
        &device.id,
        &user.id,
    );

    assert!(result.is_err());
    match result.unwrap_err() {
        CloudError::BadRequest(msg) => assert!(msg.contains("public key")),
        CloudError::Forbidden(msg) => assert!(msg.contains("public key")),
        other => panic!("Expected BadRequest or Forbidden, got: {:?}", other),
    }
}

#[test]
fn test_challenge_request_inactive_merchant_fails() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, _) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "inactive_m");

    // Suspend merchant account
    conn.execute(
        "UPDATE cloud_merchant_accounts SET status = 'SUSPENDED' WHERE id = ?1",
        params![merchant.id],
    )
    .expect("Suspend merchant");

    let result = cloud_service.request_auth_challenge(
        &conn,
        &merchant.id,
        &device.id,
        &user.id,
    );

    assert!(result.is_err());
    match result.unwrap_err() {
        CloudError::AccountInactive(msg) => assert!(msg.contains("active") || msg.contains("suspended")),
        CloudError::Forbidden(msg) => assert!(msg.contains("active") || msg.contains("suspended")),
        other => panic!("Expected AccountInactive or Forbidden, got: {:?}", other),
    }
}

#[test]
fn test_challenge_request_inactive_business_fails() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, user, device, _) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "inactive_biz");

    conn.execute(
        "UPDATE cloud_businesses SET status = 'INACTIVE' WHERE id = ?1",
        params![business.id],
    )
    .expect("Set business to inactive");

    let result = cloud_service.request_auth_challenge(
        &conn,
        &merchant.id,
        &device.id,
        &user.id,
    );

    assert!(result.is_err());
    match result.unwrap_err() {
        CloudError::BusinessInactive(_) | CloudError::AccountInactive(_) | CloudError::Forbidden(_) => {}
        other => panic!("Expected BusinessInactive, AccountInactive, or Forbidden, got: {:?}", other),
    }
}

#[test]
fn test_challenge_request_merchant_device_mismatch_fails() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (_, _, _, dev_a, _) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "mismatch_a");
    let (merchant_b, _, user_b, _, _) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "mismatch_b");

    let result = cloud_service.request_auth_challenge(
        &conn,
        &merchant_b.id,
        &dev_a.id,
        &user_b.id,
    );

    assert!(result.is_err());
    match result.unwrap_err() {
        CloudError::Forbidden(msg) => assert!(msg.contains("does not belong")),
        other => panic!("Expected Forbidden, got: {:?}", other),
    }
}

#[test]
fn test_challenge_request_missing_invalid_fields_fails() {
    let (conn, _, cloud_service, _) = setup_test_db();

    let result = cloud_service.request_auth_challenge(
        &conn,
        "",
        "",
        "",
    );

    assert!(result.is_err());
    match result.unwrap_err() {
        CloudError::BadRequest(_) => {}
        other => panic!("Expected BadRequest, got: {:?}", other),
    }
}

#[test]
fn test_challenge_unpredictable_persisted_and_bounded_expiry() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, _) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "unpredictable");

    let chal1 = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge 1");

    let chal2 = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge 2");

    assert_ne!(
        chal1.challenge, chal2.challenge,
        "Consecutive challenges must be unique and unpredictable"
    );
    assert_eq!(chal1.challenge.len(), 64, "Challenge must be a 32-byte hex string (64 chars)");
    assert!(!chal1.expires_at.is_empty(), "Challenge must have an expiry timestamp");

    // Verify stored in DB with status PENDING
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_auth_challenges WHERE challenge = ?1 AND status = 'PENDING'",
            params![chal1.challenge],
            |r| r.get(0),
        )
        .expect("Query challenge");
    assert_eq!(count, 1);
}

// ================================================================================================
// 2. SIGNATURE VERIFICATION TESTS
// ================================================================================================

#[test]
fn test_signature_verification_valid_signature_succeeds() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "valid_sig");

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal.challenge,
        &now,
    )
    .expect("Canonical payload");

    let signature_hex = sign_payload(&signing_key, &canonical_payload);

    let auth_resp = cloud_service
        .authenticate_with_challenge(
            &conn,
            CloudVerifyChallengeInput {
                merchant_account_id: merchant.id.clone(),
                device_id: device.id.clone(),
                challenge: chal.challenge.clone(),
                timestamp: now,
                signature: signature_hex,
                
                user_id: user.id.clone(),
                password: Some("SecureOwnerPassword123!".to_string()),
            },
            None,
        )
        .expect("Authenticate with challenge");

    assert!(!auth_resp.token.is_empty());
    assert_eq!(auth_resp.session.device_id, device.id);
    assert_eq!(auth_resp.session.business_user_id, user.id);
    assert_eq!(auth_resp.session.merchant_account_id, merchant.id);
}

#[test]
fn test_signature_verification_invalid_signature_fails() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, _) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "invalid_sig");

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");

    let now = crypto::now_iso();
    let invalid_signature_hex = hex::encode([0xAAu8; 64]);

    let result = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            challenge: chal.challenge.clone(),
            timestamp: now,
            signature: invalid_signature_hex,
            
                user_id: user.id.clone(),
                password: Some("SecureOwnerPassword123!".to_string()),
        },
        None,
    );

    assert!(result.is_err());
    match result.unwrap_err() {
        CloudError::Unauthorized(msg) => assert!(msg.contains("signature")),
        other => panic!("Expected Unauthorized, got: {:?}", other),
    }
}

#[test]
fn test_signature_verification_tampered_payload_fields_fail() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "tamper");

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal.challenge,
        &now,
    )
    .unwrap();
    let sig_valid = sign_payload(&signing_key, &canonical_payload);

    // 1. Tampered challenge nonce in request
    let bad_nonce = hex::encode([0x55u8; 32]);
    let res1 = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            challenge: bad_nonce,
            timestamp: now.clone(),
            signature: sig_valid.clone(),
            
                user_id: user.id.clone(),
                password: Some("SecureOwnerPassword123!".to_string()),
        },
        None,
    );
    assert!(res1.is_err(), "Tampered challenge nonce must be rejected");

    // 2. Tampered timestamp in request (differs from signed payload)
    let bad_ts = "2026-10-27T00:00:00Z";
    let res2 = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            challenge: chal.challenge.clone(),
            timestamp: bad_ts.to_string(),
            signature: sig_valid.clone(),
            
                user_id: user.id.clone(),
                password: Some("SecureOwnerPassword123!".to_string()),
        },
        None,
    );
    assert!(res2.is_err(), "Tampered timestamp must be rejected");

    // 3. Tampered device ID in request
    let res3 = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: "cdev_tampered".to_string(),
            challenge: chal.challenge.clone(),
            timestamp: now.clone(),
            signature: sig_valid.clone(),
            
                user_id: user.id.clone(),
                password: Some("SecureOwnerPassword123!".to_string()),
        },
        None,
    );
    assert!(res3.is_err(), "Tampered device ID must be rejected");

    // 4. Tampered merchant account ID in request
    let res4 = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: "cmacct_tampered".to_string(),
            device_id: device.id.clone(),
            challenge: chal.challenge.clone(),
            timestamp: now.clone(),
            signature: sig_valid,
            
                user_id: user.id.clone(),
                password: Some("SecureOwnerPassword123!".to_string()),
        },
        None,
    );
    assert!(res4.is_err(), "Tampered merchant ID must be rejected");
}

#[test]
fn test_signature_verification_wrong_public_key_fails() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, _) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "wrong_key");

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");

    let now = crypto::now_iso();
    // Foreign keypair
    let (wrong_signing_key, _) = crypto::generate_ed25519_keypair();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal.challenge,
        &now,
    )
    .expect("Canonical payload");
    let signature_hex = sign_payload(&wrong_signing_key, &canonical_payload);

    let result = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            challenge: chal.challenge.clone(),
            timestamp: now,
            signature: signature_hex,
            
                user_id: user.id.clone(),
                password: Some("SecureOwnerPassword123!".to_string()),
        },
        None,
    );

    assert!(result.is_err());
    match result.unwrap_err() {
        CloudError::Unauthorized(msg) => assert!(msg.contains("signature")),
        other => panic!("Expected Unauthorized, got: {:?}", other),
    }
}

#[test]
fn test_signature_verification_malformed_signature_fails() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, _) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "malformed_sig");

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");

    let now = crypto::now_iso();

    let result = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            challenge: chal.challenge.clone(),
            timestamp: now,
            signature: "not_a_valid_hex_string!!!".to_string(),
                user_id: user.id.clone(),
                password: Some("SecureOwnerPassword123!".to_string()),
        },
        None,
    );

    assert!(result.is_err());
    match result.unwrap_err() {
        CloudError::Unauthorized(msg) => assert!(msg.contains("signature")),
        other => panic!("Expected Unauthorized, got: {:?}", other),
    }
}

#[test]
fn test_signature_verification_cross_device_challenge_replay_fails() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, dev_a, _) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "xdev_a");
    let (_, _, _, dev_b, signing_key_b) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "xdev_b");

    // Challenge is requested for dev_a
    let chal_a = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &dev_a.id, &user.id)
        .expect("Request challenge for dev_a");

    let now = crypto::now_iso();
    // dev_b signs dev_a's challenge
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &dev_b.id,
        &user.id,
        &chal_a.challenge,
        &now,
    )
    .expect("Canonical payload");
    let signature_hex = sign_payload(&signing_key_b, &canonical_payload);

    let result = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: dev_b.id.clone(),
            challenge: chal_a.challenge.clone(),
            timestamp: now,
            signature: signature_hex,
            user_id: user.id.clone(),
            password: Some("SecureOwnerPassword123!".to_string()),
        },
        None,
    );

    assert!(result.is_err(), "Cross-device challenge replay must be rejected");
}

#[test]
fn test_signature_verification_cross_merchant_challenge_replay_fails() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant_a, _, user_a, dev_a, _) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "xm_a");
    let (merchant_b, _, user_b, dev_b, signing_key_b) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "xm_b");

    let chal_a = cloud_service
        .request_auth_challenge(&conn, &merchant_a.id, &dev_a.id, &user_a.id)
        .expect("Request challenge for merchant A");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant_b.id,
        &dev_b.id,
        &user_b.id,
        &chal_a.challenge,
        &now,
    )
    .expect("Canonical payload");
    let signature_hex = sign_payload(&signing_key_b, &canonical_payload);

    let result = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant_b.id.clone(),
            device_id: dev_b.id.clone(),
            challenge: chal_a.challenge.clone(),
            timestamp: now,
            signature: signature_hex,
            user_id: user_b.id.clone(),
            password: Some("SecureOwnerPassword123!".to_string()),
        },
        None,
    );

    assert!(result.is_err(), "Cross-merchant challenge replay must fail");
}

#[test]
fn test_signature_verification_expired_challenge_fails() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "expired");

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");

    // Backdate challenge expiry to the past
    conn.execute(
        "UPDATE cloud_auth_challenges SET expires_at = '2020-01-01T00:00:00Z' WHERE challenge = ?1",
        params![chal.challenge],
    )
    .expect("Backdate challenge expiry");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal.challenge,
        &now,
    )
    .expect("Canonical payload");
    let signature_hex = sign_payload(&signing_key, &canonical_payload);

    let result = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            challenge: chal.challenge.clone(),
            timestamp: now,
            signature: signature_hex,
            
                user_id: user.id.clone(),
            password: Some("SecureOwnerPassword123!".to_string()),
        },
        None,
    );

    assert!(result.is_err());
    match result.unwrap_err() {
        CloudError::Unauthorized(msg) => assert!(msg.contains("expired")),
        other => panic!("Expected Unauthorized, got: {:?}", other),
    }
}

#[test]
fn test_signature_verification_previously_consumed_challenge_fails() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "reused");

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal.challenge,
        &now,
    )
    .expect("Canonical payload");
    let signature_hex = sign_payload(&signing_key, &canonical_payload);

    let verify_input = CloudVerifyChallengeInput {
        merchant_account_id: merchant.id.clone(),
        device_id: device.id.clone(),
        challenge: chal.challenge.clone(),
        timestamp: now,
        signature: signature_hex,
        
                user_id: user.id.clone(),
            password: Some("SecureOwnerPassword123!".to_string()),
    };

    // First verification succeeds
    let first = cloud_service.authenticate_with_challenge(&conn, verify_input.clone(), None);
    assert!(first.is_ok(), "First verification must succeed");

    // Second verification with the same consumed challenge must fail
    let second = cloud_service.authenticate_with_challenge(&conn, verify_input, None);
    assert!(second.is_err(), "Reused challenge must be rejected");
    match second.unwrap_err() {
        CloudError::Conflict(msg) => assert!(msg.contains("consumed") || msg.contains("pending")),
        CloudError::Unauthorized(msg) => assert!(msg.contains("consumed") || msg.contains("pending")),
        other => panic!("Expected Conflict or Unauthorized, got: {:?}", other),
    }
}

#[test]
fn test_signature_verification_device_revoked_after_challenge_issuance_fails() {
    let (conn, admin_service, cloud_service, repo) = setup_test_db();
    let (merchant, _, user, device, signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "rev_post_issuance");

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");

    // Revoke device right after challenge issuance
    repo.update_device_status(&conn, &device.id, CloudDeviceStatus::Revoked, &crypto::now_iso())
        .expect("Revoke device");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal.challenge,
        &now,
    )
    .expect("Canonical payload");
    let signature_hex = sign_payload(&signing_key, &canonical_payload);

    let result = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            challenge: chal.challenge.clone(),
            timestamp: now,
            signature: signature_hex,
            
                user_id: user.id.clone(),
            password: Some("SecureOwnerPassword123!".to_string()),
        },
        None,
    );

    assert!(result.is_err(), "Verification on revoked device must fail");
    match result.unwrap_err() {
        CloudError::DeviceRevoked(msg) => assert!(msg.contains("revoked") || msg.contains("inactive")),
        CloudError::Forbidden(msg) => assert!(msg.contains("revoked") || msg.contains("inactive")),
        other => panic!("Expected DeviceRevoked or Forbidden, got: {:?}", other),
    }
}

// ================================================================================================
// 3. ELIMINATE ID-ONLY SESSION ISSUANCE (ACCEPTANCE REQUIREMENT)
// ================================================================================================

#[test]
fn test_legacy_id_only_session_endpoint_rejected_with_401() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, user, device, _) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "legacy_rejection");

    let initial_sessions: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_sessions WHERE device_id = ?1",
            params![device.id],
            |r| r.get(0),
        )
        .expect("Query initial sessions");

    let req = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/auth/session".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "merchantAccountId": merchant.id,
            "businessId": business.id,
            "userId": user.user_id,
            "deviceId": device.id,
    })),
        client_ip: None,
    };

    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req);

    assert_eq!(
        resp.status_code, 401,
        "POST /api/v1/auth/session MUST return HTTP 401 Unauthorized"
    );
    assert_eq!(resp.error_code.as_deref(), Some("UNAUTHORIZED"));
    assert!(
        resp.error.as_deref().unwrap_or("").contains("ID-only authentication has been eliminated"),
        "Response must explain that ID-only auth is eliminated"
    );

    // Verify ZERO additional sessions were created for this device
    let post_sessions: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_sessions WHERE device_id = ?1",
            params![device.id],
            |r| r.get(0),
        )
        .expect("Query post sessions");
    assert_eq!(
        post_sessions, initial_sessions,
        "Acceptance requirement: 4 IDs alone must NEVER create a session"
    );

    // Verify an audit log record of AUTH_LEGACY_REJECTED was written
    let audit_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_audit_logs WHERE action = 'AUTH_LEGACY_REJECTED' AND merchant_account_id = ?1",
            params![merchant.id],
            |r| r.get(0),
        )
        .expect("Query audit logs");
    assert_eq!(
        audit_count, 1,
        "Legacy auth attempt must be logged in cloud_audit_logs"
    );
}

#[test]
fn test_legacy_id_only_service_call_rejected() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, user, device, _) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "svc_legacy");

    let result = cloud_service.authenticate_session(
        &conn,
        CreateCloudSessionInput {
            merchant_account_id: merchant.id,
            business_id: business.id,
            user_id: user.user_id,
            device_id: device.id,
        },
        None,
    );

    assert!(result.is_err());
    match result.unwrap_err() {
        CloudError::Unauthorized(msg) => {
            assert!(msg.contains("ID-only authentication has been eliminated"))
        }
        other => panic!("Expected Unauthorized, got: {:?}", other),
    }
}

// ================================================================================================
// 4. CONCURRENCY & ATOMICITY (SINGLE WINNER RACE)
// ================================================================================================

#[test]
fn test_concurrent_verification_single_winner() {
    let (conn, admin_service, cloud_service, repo) = setup_test_db();
    let (merchant, business, user, device, signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "race_cond");

    // Clear initial bootstrap session so we strictly test the race
    conn.execute(
        "DELETE FROM cloud_sessions WHERE device_id = ?1",
        params![device.id],
    )
    .expect("Clear sessions");

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal.challenge,
        &now,
    )
    .expect("Canonical payload");
    let _signature_hex = sign_payload(&signing_key, &canonical_payload);

    let shared_conn = Arc::new(Mutex::new(conn));
    let shared_repo = Arc::new(repo);

    let mut handles = Vec::new();
    let thread_count = 10;

    for _ in 0..thread_count {
        let conn_clone = Arc::clone(&shared_conn);
        let repo_clone = Arc::clone(&shared_repo);
        let chal_val = chal.challenge.clone();
        let mid = merchant.id.clone();
        let _bid = business.id.clone();
        let uid = user.id.clone();
        let did = device.id.clone();
        let now_val = now.clone();

        handles.push(thread::spawn(move || {
            let conn = conn_clone.lock().unwrap();
            repo_clone.authenticate_with_challenge_atomic(
                &conn,
                &mid,
                &did,
                &chal_val,
                &uid,
                Some("SecureOwnerPassword123!"),
                Some("127.0.0.1"),
                &now_val,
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

    assert_eq!(
        successes, 1,
        "Exactly one thread must successfully consume the challenge and create a session"
    );
    assert_eq!(
        failures,
        thread_count - 1,
        "All other concurrent attempts must be rejected"
    );

    // Verify in database that exactly ONE session exists
    let conn = shared_conn.lock().unwrap();
    let session_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_sessions WHERE device_id = ?1",
            params![device.id],
            |r| r.get(0),
        )
        .expect("Query session count");
    assert_eq!(
        session_count, 1,
        "Exactly one session must exist in the database"
    );
}

// ================================================================================================
// 5. SESSION SECURITY & DEVICE REVOCATION
// ================================================================================================

#[test]
fn test_session_token_hashed_in_database() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "hashed_token");

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal.challenge,
        &now,
    )
    .expect("Canonical payload");
    let signature_hex = sign_payload(&signing_key, &canonical_payload);

    let auth_resp = cloud_service
        .authenticate_with_challenge(
            &conn,
            CloudVerifyChallengeInput {
                merchant_account_id: merchant.id.clone(),
                device_id: device.id.clone(),
                challenge: chal.challenge.clone(),
                timestamp: now,
                signature: signature_hex,
                
                user_id: user.id.clone(),
                password: Some("SecureOwnerPassword123!".to_string()),
            },
            None,
        )
        .expect("Authenticate");

    // Query the stored session_token_hash from DB
    let stored_hash: String = conn
        .query_row(
            "SELECT session_token_hash FROM cloud_sessions WHERE id = ?1",
            params![auth_resp.session.id],
            |r| r.get(0),
        )
        .expect("Query session token hash");

    assert_ne!(
        stored_hash, auth_resp.token,
        "Raw bearer token must NOT be stored in plaintext"
    );
    assert_eq!(
        stored_hash,
        crypto::hash_cloud_token(&auth_resp.token),
        "Stored hash must equal SHA-256 of the raw bearer token"
    );
}

#[test]
fn test_session_expiration_enforced() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "expiry_check");

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal.challenge,
        &now,
    )
    .expect("Canonical payload");
    let signature_hex = sign_payload(&signing_key, &canonical_payload);

    let auth_resp = cloud_service
        .authenticate_with_challenge(
            &conn,
            CloudVerifyChallengeInput {
                merchant_account_id: merchant.id.clone(),
                device_id: device.id.clone(),
                challenge: chal.challenge.clone(),
                timestamp: now,
                signature: signature_hex,
                
                user_id: user.id.clone(),
            password: Some("SecureOwnerPassword123!".to_string()),
            },
            None,
        )
        .expect("Authenticate");

    // Manually expire the session in DB
    conn.execute(
        "UPDATE cloud_sessions SET expires_at = '2020-01-01T00:00:00Z' WHERE id = ?1",
        params![auth_resp.session.id],
    )
    .expect("Expire session");

    let val_result = cloud_service.validate_session(&conn, &auth_resp.token);
    assert!(val_result.is_err(), "Expired session must fail validation");
    match val_result.unwrap_err() {
        CloudError::TokenExpired(msg) => assert!(msg.contains("expired")),
        CloudError::Unauthorized(msg) => assert!(msg.contains("expired")),
        other => panic!("Expected TokenExpired or Unauthorized, got: {:?}", other),
    }
}

#[test]
fn test_revoked_device_invalidates_all_active_sessions() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "rev_sess");

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal.challenge,
        &now,
    )
    .expect("Canonical payload");
    let signature_hex = sign_payload(&signing_key, &canonical_payload);

    let auth_resp = cloud_service
        .authenticate_with_challenge(
            &conn,
            CloudVerifyChallengeInput {
                merchant_account_id: merchant.id.clone(),
                device_id: device.id.clone(),
                challenge: chal.challenge.clone(),
                timestamp: now,
                signature: signature_hex,
                
                user_id: user.id.clone(),
            password: Some("SecureOwnerPassword123!".to_string()),
            },
            None,
        )
        .expect("Authenticate");

    // Session is valid before revocation
    assert!(cloud_service.validate_session(&conn, &auth_resp.token).is_ok());

    // Revoke device using owner session
    let owner_ctx = cloud_service
        .validate_session(&conn, &auth_resp.token)
        .expect("Owner ctx");
    cloud_service
        .revoke_device(
            &conn,
            &owner_ctx,
            CloudRevokeDeviceInput {
                device_id: device.id.clone(),
                reason: Some("Device stolen".to_string()),
            },
            None,
        )
        .expect("Revoke device");

    // Session must now be rejected
    let val_after = cloud_service.validate_session(&conn, &auth_resp.token);
    assert!(
        val_after.is_err(),
        "Session belonging to revoked device must be rejected"
    );
    match val_after.unwrap_err() {
        CloudError::TokenRevoked(msg) => assert!(msg.contains("revoked")),
        CloudError::Forbidden(msg) => assert!(msg.contains("revoked")),
        other => panic!("Expected TokenRevoked or Forbidden, got: {:?}", other),
    }

    // New challenge requests must also be rejected
    let chal_after = cloud_service.request_auth_challenge(
        &conn,
        &merchant.id,
        &device.id,
        &user.id,
    );
    assert!(
        chal_after.is_err(),
        "Revoked device cannot request new challenge"
    );
}

// ================================================================================================
// 6. PLATFORM ADMIN & EMPLOYEE ROLE ISOLATION
// ================================================================================================

#[test]
fn test_merchant_token_cannot_access_platform_admin_endpoints() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "m_vs_admin");

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal.challenge,
        &now,
    )
    .expect("Canonical payload");
    let signature_hex = sign_payload(&signing_key, &canonical_payload);

    let auth_resp = cloud_service
        .authenticate_with_challenge(
            &conn,
            CloudVerifyChallengeInput {
                merchant_account_id: merchant.id.clone(),
                device_id: device.id.clone(),
                challenge: chal.challenge.clone(),
                timestamp: now,
                signature: signature_hex,
                
                user_id: user.id.clone(),
                password: Some("SecureOwnerPassword123!".to_string()),
            },
            None,
        )
        .expect("Authenticate");

    // Merchant token attempted on platform admin validation
    let admin_val = admin_service.validate_session(&conn, &auth_resp.token);
    assert!(
        admin_val.is_err(),
        "Merchant session token must NOT authenticate platform admin endpoints"
    );

    // API router check
    let req = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/admin/merchants".to_string(),
        token: Some(auth_resp.token.clone()),
        body: None,
        client_ip: None,
    };
    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req);
    assert!(
        resp.status_code == 401 || resp.status_code == 403,
        "Admin endpoints must reject merchant token with 401 or 403, got {}",
        resp.status_code
    );
}

#[test]
fn test_employee_cannot_perform_owner_only_operations() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, _, primary_device, _) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "role_iso");

    // Create Employee User
    let emp_user = cloud_service
        .create_business_user(
            &conn,
            "cbu_staff_001",
            &merchant.id,
            &business.id,
            "employee_user",
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
        )
        .expect("Create employee");

    // Seed session for employee
    let emp_auth_resp = cloud_service
        .create_test_session(
            &conn,
            &merchant.id,
            &business.id,
            &emp_user.id,
            &primary_device.id,
            CloudUserRole::Employee,
        )
        .expect("Seed employee session");

    let emp_ctx = cloud_service
        .validate_session(&conn, &emp_auth_resp.token)
        .expect("Validate employee session");

    // Employee tries to revoke device (Owner-only)
    let revoke_res = cloud_service.revoke_device(
        &conn,
        &emp_ctx,
        CloudRevokeDeviceInput {
            device_id: primary_device.id.clone(),
            reason: Some("Unauthorized attempt".to_string()),
        },
        None,
    );
    assert!(
        revoke_res.is_err(),
        "Employee must be forbidden from revoking devices"
    );
    match revoke_res.unwrap_err() {
        CloudError::Forbidden(_) => {}
        other => panic!("Expected Forbidden, got: {:?}", other),
    }
}


// ================================================================================================
// 7. STAGE 2.3B.4-FIX: IDENTITY BINDING & PRIVILEGE ESCALATION REGRESSION SUITE
// ================================================================================================

#[test]
fn test_cannot_request_challenge_for_user_a_and_verify_as_user_b() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, user_a, device, signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "user_sub_ab");

    // Create user B
    let user_b = cloud_service
        .create_business_user(
            &conn,
            "cbu_staff_sub_b",
            &merchant.id,
            &business.id,
            "user_b_staff",
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
        )
        .expect("Create user B");

    // Device requests challenge explicitly bound to User A
    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user_a.id)
        .expect("Request challenge for user A");

    let chal_db_uid: String = conn
        .query_row(
            "SELECT user_id FROM cloud_auth_challenges WHERE challenge = ?1",
            params![chal.challenge],
            |r| r.get(0),
        )
        .expect("Query challenge user_id");
    assert_eq!(chal_db_uid, user_a.id, "Challenge must be bound to User A in DB");

    let now = crypto::now_iso();
    // Device tries to verify as User B
    let canonical_payload_b = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user_b.id,
        &chal.challenge,
        &now,
    )
    .expect("Build payload for user B");
    let sig_b = sign_payload(&signing_key, &canonical_payload_b);

    let verify_result = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            challenge: chal.challenge.clone(),
            timestamp: now,
            signature: sig_b,
            
                user_id: user_b.id.clone(),
            password: Some("SecureOwnerPassword123!".to_string()),
        },
        None,
    );

    assert!(
        verify_result.is_err(),
        "Verification must fail when verifying challenge as User B when issued for User A"
    );
    match verify_result.unwrap_err() {
        CloudError::Unauthorized(msg) => {
            assert!(msg.contains("mismatch"), "Expected user mismatch error, got: {}", msg);
        }
        other => panic!("Expected Unauthorized user mismatch, got: {:?}", other),
    }
}

#[test]
fn test_tampered_user_id_in_canonical_payload_invalidates_signature() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, user_a, device, signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "tamper_uid");

    let user_b = cloud_service
        .create_business_user(
            &conn,
            "cbu_staff_tamper_b",
            &merchant.id,
            &business.id,
            "user_b_tamper",
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
        )
        .expect("Create user B");

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user_a.id)
        .expect("Request challenge for user A");

    let now = crypto::now_iso();
    // Device signs payload with User B instead of User A
    let canonical_payload_b = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user_b.id,
        &chal.challenge,
        &now,
    )
    .expect("Build payload with user B");
    let sig_b = sign_payload(&signing_key, &canonical_payload_b);

    // Verify request claims user_a.id, but signature was generated over user_b.id
    let verify_result = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            challenge: chal.challenge.clone(),
            timestamp: now,
            signature: sig_b,
            user_id: user_a.id.clone(),
                password: Some("SecureOwnerPassword123!".to_string()),
        },
        None,
    );

    assert!(
        verify_result.is_err(),
        "Tampering with user_id in payload must cause signature verification failure"
    );
    match verify_result.unwrap_err() {
        CloudError::Unauthorized(msg) => {
            assert!(msg.contains("signature"), "Expected signature verification failure, got: {}", msg);
        }
        other => panic!("Expected Unauthorized signature failure, got: {:?}", other),
    }
}

#[test]
fn test_employee_device_cannot_obtain_owner_session() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, owner_user, device, signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "emp_esc_prevent");

    // Mark device as an EMPLOYEE terminal in the database
    conn.execute(
        "UPDATE cloud_devices SET device_role = 'EMPLOYEE' WHERE id = ?1",
        params![device.id],
    )
    .expect("Set device role to EMPLOYEE");

    // 1. Employee device attempts to request challenge for Owner user -> rejected at challenge issuance
    let challenge_attempt = cloud_service.request_auth_challenge(
        &conn,
        &merchant.id,
        &device.id,
        &owner_user.id,
    );
    assert!(
        challenge_attempt.is_err(),
        "Employee device must NOT be allowed to request a challenge for an Owner user"
    );
    match challenge_attempt.unwrap_err() {
        CloudError::Forbidden(msg) => {
            assert!(msg.contains("Owner") || msg.contains("authorized") || msg.contains("Employee"), "Got: {}", msg);
        }
        other => panic!("Expected Forbidden, got: {:?}", other),
    }

    // Create an employee user
    let emp_user = cloud_service
        .create_business_user_with_password(
            &conn,
            "cbu_staff_esc",
            &merchant.id,
            &business.id,
            "staff_esc",
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
            "SecureStaffPassword123!",
        )
        .expect("Create employee user");

    // 2. Employee device requesting challenge for Employee user succeeds
    let chal_emp = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &emp_user.id)
        .expect("Employee device requesting challenge for employee user must succeed");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &emp_user.id,
        &chal_emp.challenge,
        &now,
    )
    .expect("Canonical payload");
    let sig = sign_payload(&signing_key, &canonical_payload);

    let auth_resp = cloud_service
        .authenticate_with_challenge(
            &conn,
            CloudVerifyChallengeInput {
                merchant_account_id: merchant.id.clone(),
                device_id: device.id.clone(),
                challenge: chal_emp.challenge.clone(),
                timestamp: now,
                signature: sig,
                user_id: emp_user.id.clone(),
                password: Some("SecureStaffPassword123!".to_string()),
            },
            None,
        )
        .expect("Employee authentication must succeed");

    assert_eq!(auth_resp.session.role, CloudUserRole::Employee);
    assert_eq!(auth_resp.user.role, CloudUserRole::Employee);
}

#[test]
fn test_missing_or_empty_user_id_rejected() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "empty_uid");

    // Empty user_id in request_auth_challenge
    let chal_err = cloud_service.request_auth_challenge(
        &conn,
        &merchant.id,
        &device.id,
        "",
    );
    assert!(chal_err.is_err(), "Empty user ID in challenge request must be rejected");
    match chal_err.unwrap_err() {
        CloudError::BadRequest(msg) => assert!(msg.to_lowercase().contains("user") || msg.contains("parameters")),
        other => panic!("Expected BadRequest, got: {:?}", other),
    }

    // Valid challenge
    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request valid challenge");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal.challenge,
        &now,
    )
    .expect("Build payload");
    let sig = sign_payload(&signing_key, &canonical_payload);

    // Empty user_id in verify
    let verify_err = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            challenge: chal.challenge.clone(),
            timestamp: now,
            signature: sig,
            
                user_id: "".to_string(),
            password: Some("SecureOwnerPassword123!".to_string()),
        },
        None,
    );
    assert!(verify_err.is_err(), "Empty user ID in verify must be rejected");
    match verify_err.unwrap_err() {
        CloudError::BadRequest(msg) => assert!(msg.to_lowercase().contains("user") || msg.contains("parameters")),
        other => panic!("Expected BadRequest, got: {:?}", other),
    }
}

#[test]
fn test_cross_merchant_user_substitution_rejected() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant_a, _, _user_a, dev_a, _) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "xmerch_u_a");
    let (_merchant_b, _, user_b, _, _) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "xmerch_u_b");

    // Device belonging to merchant A attempts to request challenge for user belonging to merchant B
    let chal_res = cloud_service.request_auth_challenge(
        &conn,
        &merchant_a.id,
        &dev_a.id,
        &user_b.id,
    );
    assert!(
        chal_res.is_err(),
        "Cross-merchant user challenge request must be rejected"
    );
    match chal_res.unwrap_err() {
        CloudError::NotFound(msg) => {
            assert!(msg.contains("not found") || msg.contains("belong"));
        }
        CloudError::Forbidden(msg) => {
            assert!(msg.contains("not found") || msg.contains("belong"));
        }
        other => panic!("Expected NotFound or Forbidden, got: {:?}", other),
    }
}

#[test]
fn test_cross_business_user_substitution_rejected() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, user, device, _) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "xbiz_u");

    // Inactivate business
    conn.execute(
        "UPDATE cloud_businesses SET status = 'INACTIVE' WHERE id = ?1",
        params![business.id],
    )
    .expect("Inactivate business");

    let chal_res = cloud_service.request_auth_challenge(
        &conn,
        &merchant.id,
        &device.id,
        &user.id,
    );
    assert!(
        chal_res.is_err(),
        "Challenge request for user in inactive business must be rejected"
    );
}

#[test]
fn test_disabled_user_cannot_authenticate() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, _, device, signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "dis_user");

    let emp_user = cloud_service
        .create_business_user(
            &conn,
            "cbu_staff_dis",
            &merchant.id,
            &business.id,
            "staff_dis",
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
        )
        .expect("Create employee");

    // Disable the user
    conn.execute(
        "UPDATE cloud_business_users SET status = 'DISABLED' WHERE id = ?1",
        params![emp_user.id],
    )
    .expect("Disable user");

    // 1. Challenge issuance must fail for disabled user
    let chal_res = cloud_service.request_auth_challenge(
        &conn,
        &merchant.id,
        &device.id,
        &emp_user.id,
    );
    assert!(
        chal_res.is_err(),
        "Challenge request for disabled user must fail"
    );
    match chal_res.unwrap_err() {
        CloudError::Forbidden(msg) | CloudError::UserInactive(msg) => assert!(msg.contains("active") || msg.contains("disabled")),
        other => panic!("Expected Forbidden or UserInactive, got: {:?}", other),
    }

    // 2. If user is disabled AFTER challenge issuance:
    // Re-enable temporarily to obtain challenge
    conn.execute(
        "UPDATE cloud_business_users SET status = 'ACTIVE' WHERE id = ?1",
        params![emp_user.id],
    )
    .expect("Re-enable user");

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &emp_user.id)
        .expect("Challenge succeeds when active");

    // Now disable user before verification
    conn.execute(
        "UPDATE cloud_business_users SET status = 'DISABLED' WHERE id = ?1",
        params![emp_user.id],
    )
    .expect("Disable user before verify");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &emp_user.id,
        &chal.challenge,
        &now,
    )
    .expect("Canonical payload");
    let sig = sign_payload(&signing_key, &canonical_payload);

    let verify_res = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            challenge: chal.challenge.clone(),
            timestamp: now,
            signature: sig,
            user_id: emp_user.id.clone(),
                password: Some("SecureStaffPassword123!".to_string()),
        },
        None,
    );

    assert!(
        verify_res.is_err(),
        "Verification must fail when user becomes inactive"
    );
    match verify_res.unwrap_err() {
        CloudError::Forbidden(msg) | CloudError::UserInactive(msg) => assert!(msg.contains("active") || msg.contains("disabled")),
        other => panic!("Expected Forbidden or UserInactive, got: {:?}", other),
    }

    // Verify challenge was NOT consumed because transaction rolled back
    let chal_status: String = conn
        .query_row(
            "SELECT status FROM cloud_auth_challenges WHERE challenge = ?1",
            params![chal.challenge],
            |r| r.get(0),
        )
        .expect("Query challenge status");
    assert_ne!(
        chal_status, "CONSUMED",
        "Challenge must not remain consumed on transaction failure"
    );
}

#[test]
fn test_transactional_rollback_preserves_challenge_state_on_failure() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "tx_rollback");

    let initial_sessions: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_sessions WHERE device_id = ?1",
            params![device.id],
            |r| r.get(0),
        )
        .expect("Query initial sessions");

    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &user.id)
        .expect("Request challenge");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &chal.challenge,
        &now,
    )
    .expect("Canonical payload");
    let sig = sign_payload(&signing_key, &canonical_payload);

    // Suspend merchant right before verification
    conn.execute(
        "UPDATE cloud_merchant_accounts SET status = 'SUSPENDED' WHERE id = ?1",
        params![merchant.id],
    )
    .expect("Suspend merchant");

    let verify_res = cloud_service.authenticate_with_challenge(
        &conn,
        CloudVerifyChallengeInput {
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            challenge: chal.challenge.clone(),
            timestamp: now,
            signature: sig,
            
                user_id: user.id.clone(),
            password: Some("SecureOwnerPassword123!".to_string()),
        },
        None,
    );

    assert!(verify_res.is_err(), "Verification on suspended merchant must fail");

    // Verify challenge status was rolled back and is not CONSUMED
    let chal_status: String = conn
        .query_row(
            "SELECT status FROM cloud_auth_challenges WHERE challenge = ?1",
            params![chal.challenge],
            |r| r.get(0),
        )
        .expect("Query challenge status");
    assert_ne!(
        chal_status, "CONSUMED",
        "Failed transaction must roll back challenge status"
    );

    // Verify zero new sessions created
    let session_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cloud_sessions WHERE device_id = ?1",
            params![device.id],
            |r| r.get(0),
        )
        .expect("Query session count");
    assert_eq!(session_count, initial_sessions, "No session should be created on rollback");
}

#[test]
fn test_http_api_requires_user_id_in_challenge_and_verify() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, user, device, signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "http_uid");

    // 1. Missing userId in challenge request -> 400
    let req_no_uid = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/auth/challenge".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "merchantAccountId": merchant.id,
            "deviceId": device.id,
    })),
        client_ip: None,
    };
    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req_no_uid);
    assert_eq!(resp.status_code, 400, "Missing userId must return 400 Bad Request");

    // 2. Empty userId in challenge request -> 400
    let req_empty_uid = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/auth/challenge".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "merchantAccountId": merchant.id,
            "deviceId": device.id,
            "userId": "",
    })),
        client_ip: None,
    };
    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req_empty_uid);
    assert_eq!(resp.status_code, 400, "Empty userId must return 400 Bad Request");

    // 3. Valid challenge request via HTTP
    let req_valid_chal = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/auth/challenge".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "merchantAccountId": merchant.id,
            "deviceId": device.id,
            "userId": user.id,
            "password": "SecureOwnerPassword123!",
    })),
        client_ip: None,
    };
    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req_valid_chal);
    assert_eq!(resp.status_code, 200, "Valid challenge request must return 200 OK");
    let challenge_val = resp.data.as_ref().unwrap()["challenge"].as_str().unwrap().to_string();

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &user.id,
        &challenge_val,
        &now,
    )
    .expect("Payload");
    let sig = sign_payload(&signing_key, &canonical_payload);

    // 4. Missing userId in verify request -> 400
    let req_verify_no_uid = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/auth/verify-challenge".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "merchantAccountId": merchant.id,
            "deviceId": device.id,
            "challenge": challenge_val,
            "timestamp": now,
            "signature": sig,
    })),
        client_ip: None,
    };
    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req_verify_no_uid);
    assert_eq!(resp.status_code, 400, "Missing userId in verify must return 400 Bad Request");

    // 5. Valid HTTP verification
    let req_verify_valid = CloudApiRequest {
        method: "POST".to_string(),
        path: "/api/v1/auth/verify-challenge".to_string(),
        token: None,
        body: Some(serde_json::json!({
            "merchantAccountId": merchant.id,
            "deviceId": device.id,
            "challenge": challenge_val,
            "timestamp": now,
            "signature": sig,
            "userId": user.id,
            "password": "SecureOwnerPassword123!",
    })),
        client_ip: None,
    };
    let resp = CloudApiRouter::dispatch(&conn, &cloud_service, &req_verify_valid);
    assert_eq!(resp.status_code, 200, "Valid verify request must return 200 OK");
    assert!(resp.data.as_ref().unwrap().get("token").is_some());
}


#[test]
fn test_paired_secondary_device_via_normal_pairing_cannot_obtain_owner_session() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, owner_user, _primary_device, owner_token, _) =
        provision_merchant_with_device_and_token(&conn, &admin_service, &cloud_service, "paired_fail_closed");

    // Pair a secondary device through the normal production pairing flow
    let pair_resp = cloud_service
        .request_device_pairing(
            &conn,
            CloudPairingRequestInput {
                merchant_account_id: merchant.id.clone(),
                device_name: "Checkout Register 2".to_string(),
                device_type: Some(CloudDeviceType::Desktop),
            },
            None,
        )
        .expect("Request pairing");

    let owner_ctx = cloud_service.validate_session(&conn, &owner_token).expect("Validate owner session");
    cloud_service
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

    let (secondary_signing_key, secondary_pub_key) = crypto::generate_ed25519_keypair();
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
        .expect("Claim pairing");

    let secondary_device = claim_res.device;

    // Verify persisted role on the paired secondary device is explicitly EMPLOYEE
    assert_eq!(
        secondary_device.device_role,
        Some(CloudUserRole::Employee),
        "Newly paired secondary devices must automatically receive device_role = EMPLOYEE"
    );

    // 1. Paired secondary device attempts to request challenge for OWNER -> rejected with 403 Forbidden
    let challenge_attempt = cloud_service.request_auth_challenge(
        &conn,
        &merchant.id,
        &secondary_device.id,
        &owner_user.id,
    );
    assert!(
        challenge_attempt.is_err(),
        "Paired secondary device must NOT be allowed to request an OWNER challenge"
    );
    match challenge_attempt.unwrap_err() {
        CloudError::Forbidden(msg) => {
            assert!(msg.contains("Owner") || msg.contains("authorized"), "Got: {}", msg);
        }
        other => panic!("Expected Forbidden, got: {:?}", other),
    }

    // 2. Create an employee user
    let emp_user = cloud_service
        .create_business_user_with_password(
            &conn,
            "cbu_staff_paired",
            &merchant.id,
            &business.id,
            "staff_paired",
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
            "SecureStaffPassword123!",
        )
        .expect("Create employee user");

    // 3. Paired secondary device authenticates active employee -> SUCCEEDS with EMPLOYEE role
    let chal_emp = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &secondary_device.id, &emp_user.id)
        .expect("Paired device requesting challenge for employee user must succeed");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &secondary_device.id,
        &emp_user.id,
        &chal_emp.challenge,
        &now,
    )
    .expect("Canonical payload");
    let sig = sign_payload(&secondary_signing_key, &canonical_payload);

    let auth_resp = cloud_service
        .authenticate_with_challenge(
            &conn,
            CloudVerifyChallengeInput {
                merchant_account_id: merchant.id.clone(),
                device_id: secondary_device.id.clone(),
                challenge: chal_emp.challenge.clone(),
                timestamp: now,
                signature: sig,
                user_id: emp_user.id.clone(),
                password: Some("SecureStaffPassword123!".to_string()),
            },
            None,
        )
        .expect("Employee authentication on paired device must succeed");

    assert_eq!(auth_resp.session.role, CloudUserRole::Employee);
    assert_eq!(auth_resp.user.role, CloudUserRole::Employee);
}

#[test]
fn test_null_role_device_cannot_obtain_owner_session() {
    let (conn, admin_service, cloud_service, repo) = setup_test_db();
    let (merchant, _business, owner_user, device, _signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "null_role_test");

    // Manually set device_role = NULL to simulate a legacy device enrolled before migration 0012
    conn.execute(
        "UPDATE cloud_devices SET device_role = NULL WHERE id = ?1",
        params![device.id],
    )
    .expect("Set device role to NULL");

    // 1. Preflight check: Device with NULL role cannot request challenge for Owner
    let challenge_attempt = cloud_service.request_auth_challenge(
        &conn,
        &merchant.id,
        &device.id,
        &owner_user.id,
    );
    assert!(
        challenge_attempt.is_err(),
        "Device with device_role = NULL must NOT be allowed to request an OWNER challenge"
    );
    match challenge_attempt.unwrap_err() {
        CloudError::Forbidden(msg) => {
            assert!(msg.contains("Owner") || msg.contains("authorized"), "Got: {}", msg);
        }
        other => panic!("Expected Forbidden, got: {:?}", other),
    }

    // 2. Transactional check: Even if a challenge existed for Owner, authenticate_with_challenge_atomic rejects device_role = NULL
    let nonce = crypto::generate_auth_challenge_nonce();
    let now = crypto::now_iso();
    let expires = crypto::expires_at_iso(300);
    repo.create_auth_challenge(
        &conn,
        &CloudAuthChallenge {
            id: crypto::generate_entity_id("cach"),
            challenge: nonce.clone(),
            merchant_account_id: merchant.id.clone(),
            device_id: device.id.clone(),
            user_id: owner_user.id.clone(),
            status: CloudAuthChallengeStatus::Pending,
            expires_at: expires,
            consumed_at: None,
            created_at: now.clone(),
        },
    )
    .expect("Seed pending challenge");

    let atomic_res = repo.authenticate_with_challenge_atomic(
        &conn,
        &merchant.id,
        &device.id,
        &nonce,
        &owner_user.id,
        Some("SecureOwnerPassword123!"),
        Some("127.0.0.1"),
        &now,
    );
    assert!(
        atomic_res.is_err(),
        "authenticate_with_challenge_atomic must reject OWNER sessions for device_role = NULL"
    );
    match atomic_res.unwrap_err() {
        CloudError::Forbidden(msg) => {
            assert!(msg.contains("Owner") || msg.contains("authorized"), "Got: {}", msg);
        }
        other => panic!("Expected Forbidden, got: {:?}", other),
    }
}

#[test]
fn test_null_role_device_can_authenticate_active_employee() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, _owner_user, device, signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "null_emp_test");

    // Simulate legacy device with device_role = NULL
    conn.execute(
        "UPDATE cloud_devices SET device_role = NULL WHERE id = ?1",
        params![device.id],
    )
    .expect("Set device role to NULL");

    let emp_user = cloud_service
        .create_business_user_with_password(
            &conn,
            "cbu_staff_null_dev",
            &merchant.id,
            &business.id,
            "staff_null_dev",
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
            "SecureStaffPassword123!",
        )
        .expect("Create employee user");

    // NULL-role device requests challenge for active Employee -> SUCCEEDS
    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &device.id, &emp_user.id)
        .expect("Device with NULL role must be allowed to authenticate an active employee");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &device.id,
        &emp_user.id,
        &chal.challenge,
        &now,
    )
    .expect("Canonical payload");
    let sig = sign_payload(&signing_key, &canonical_payload);

    let auth_resp = cloud_service
        .authenticate_with_challenge(
            &conn,
            CloudVerifyChallengeInput {
                merchant_account_id: merchant.id.clone(),
                device_id: device.id.clone(),
                challenge: chal.challenge.clone(),
                timestamp: now,
                signature: sig,
                
                user_id: emp_user.id.clone(),
                password: Some("SecureStaffPassword123!".to_string()),
            },
            None,
        )
        .expect("Employee authentication on NULL-role device must succeed");

    assert_eq!(auth_resp.session.role, CloudUserRole::Employee);
    assert_eq!(auth_resp.user.role, CloudUserRole::Employee);
}

#[test]
fn test_owner_device_cannot_elevate_employee_to_owner() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, business, _owner_user, owner_device, owner_signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "owner_no_elevate");

    // Verify owner_device has device_role = OWNER
    let dev_role: Option<String> = conn
        .query_row(
            "SELECT device_role FROM cloud_devices WHERE id = ?1",
            params![owner_device.id],
            |r| r.get(0),
        )
        .expect("Query device role");
    assert_eq!(dev_role.as_deref(), Some("OWNER"));

    let emp_user = cloud_service
        .create_business_user_with_password(
            &conn,
            "cbu_staff_owner_dev",
            &merchant.id,
            &business.id,
            "staff_owner_dev",
            CloudUserRole::Employee,
            CloudBusinessUserStatus::Active,
            "SecureStaffPassword123!",
        )
        .expect("Create employee user");

    // An employee logs in from the owner's primary device
    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &owner_device.id, &emp_user.id)
        .expect("Owner device requesting challenge for employee user must succeed");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &owner_device.id,
        &emp_user.id,
        &chal.challenge,
        &now,
    )
    .expect("Canonical payload");
    let sig = sign_payload(&owner_signing_key, &canonical_payload);

    let auth_resp = cloud_service
        .authenticate_with_challenge(
            &conn,
            CloudVerifyChallengeInput {
                merchant_account_id: merchant.id.clone(),
                device_id: owner_device.id.clone(),
                challenge: chal.challenge.clone(),
                timestamp: now,
                signature: sig,
                
                user_id: emp_user.id.clone(),
                password: Some("SecureStaffPassword123!".to_string()),
            },
            None,
        )
        .expect("Employee authentication on owner device must succeed");

    // The session role MUST remain EMPLOYEE; the device's OWNER authorization must not elevate the user!
    assert_eq!(
        auth_resp.session.role,
        CloudUserRole::Employee,
        "Authoritative user role must NOT be elevated by an OWNER device"
    );
    assert_eq!(auth_resp.user.role, CloudUserRole::Employee);
}

#[test]
fn test_bootstrap_owner_device_can_authenticate_authorized_owner() {
    let (conn, admin_service, cloud_service, _) = setup_test_db();
    let (merchant, _, owner_user, owner_device, owner_signing_key) =
        provision_merchant_with_device(&conn, &admin_service, &cloud_service, "boot_owner_auth");

    // Bootstrap device has device_role = OWNER and user is Owner
    let chal = cloud_service
        .request_auth_challenge(&conn, &merchant.id, &owner_device.id, &owner_user.id)
        .expect("Bootstrap owner device requesting challenge for owner must succeed");

    let now = crypto::now_iso();
    let canonical_payload = crypto::build_canonical_device_auth_payload(
        &merchant.id,
        &owner_device.id,
        &owner_user.id,
        &chal.challenge,
        &now,
    )
    .expect("Canonical payload");
    let sig = sign_payload(&owner_signing_key, &canonical_payload);

    let auth_resp = cloud_service
        .authenticate_with_challenge(
            &conn,
            CloudVerifyChallengeInput {
                merchant_account_id: merchant.id.clone(),
                device_id: owner_device.id.clone(),
                challenge: chal.challenge.clone(),
                timestamp: now,
                signature: sig,
                
                user_id: owner_user.id.clone(),
            password: Some("SecureOwnerPassword123!".to_string()),
            },
            None,
        )
        .expect("Bootstrap owner authentication must succeed");

    assert_eq!(auth_resp.session.role, CloudUserRole::Owner);
    assert_eq!(auth_resp.user.role, CloudUserRole::Owner);
}
