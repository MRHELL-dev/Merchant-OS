use argon2::password_hash::rand_core::{OsRng, RngCore};
use desktop_lib::auth::{hash_password, AuthService, AuthenticatedIdentity};
use desktop_lib::auth_session::error::AuthSessionError;
use desktop_lib::auth_session::models::AuthConfig;
use desktop_lib::auth_session::service::AuthSessionService;
use desktop_lib::backup::BackupService;
use desktop_lib::commands::{
    create_manual_backup_inner, get_backup_status_inner, restore_backup_inner,
    restore_backup_inner_with_paths, toggle_auto_backup_inner, trigger_auto_backup_inner,
    validate_backup_inner, validate_backup_inner_with_paths, AuthSession, CreateManualBackupPayload,
    RestoreBackupPayload, ToggleAutoBackupPayload, TriggerAutoBackupPayload, ValidateBackupPayload,
};
use desktop_lib::db::DatabaseManager;
use desktop_lib::device_auth::error::DeviceAuthError;
use desktop_lib::device_auth::models::{
    DeviceAccessEntitlement, DeviceEntitlementSource, DeviceEntitlementState,
};
use desktop_lib::device_auth::repository::DeviceAuthRepository;
use desktop_lib::identity::models::{BusinessUserRole, DeviceType};
use desktop_lib::identity::service::IdentityService;
use desktop_lib::license::commands::{
    license_activate_device_inner, license_import_inner, license_revoke_inner,
    require_owner_or_admin_session as require_license_owner_or_admin,
    require_trusted_desktop_admin_license_context,
};
use desktop_lib::license::crypto::{build_canonical_payload, sign_canonical_payload_with_key};
use desktop_lib::license::error::LicenseError;
use desktop_lib::license::models::{
    now_iso as lic_now_iso, ActivateLicenseInput, ImportLicenseInput, ImportLicenseTokenPayload,
    RevokeLicenseInput,
};
use desktop_lib::license::service::LicenseService;
use desktop_lib::subscription::commands::{
    require_owner_or_admin_session as require_sub_owner_or_admin,
    require_trusted_desktop_admin_context, subscription_activate_inner, subscription_cancel_inner,
    subscription_create_inner, subscription_evaluate_access_inner, subscription_start_trial_inner,
    ActivateSubscriptionInput, CancelSubscriptionInput, CreateSubscriptionInput,
    EvaluateAccessInput, StartTrialInput,
};
use desktop_lib::subscription::error::SubscriptionError;
use desktop_lib::subscription::models::now_timestamp;
use desktop_lib::subscription::service::SubscriptionService;
use ed25519_dalek::SigningKey;
use rusqlite::Connection;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

fn setup_isolated_backup_env(prefix: &str) -> (DatabaseManager, PathBuf, PathBuf) {
    let seq = TEST_SEQ.fetch_add(1, Ordering::SeqCst);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let temp_dir = std::env::temp_dir().join(format!("mos_wave6_{}_{}_{}", prefix, nanos, seq));
    let _ = fs::create_dir_all(&temp_dir);
    let db_path = temp_dir.join("test_merchant_os.db");
    let backup_dir = temp_dir.join("backups");
    let _ = fs::create_dir_all(&backup_dir);

    let db = DatabaseManager::open(&db_path).expect("Failed to open temp test DB");
    let now = "2026-12-09T12:00:00Z".to_string();
    let admin_hash = hash_password("admin123").expect("hash admin");
    let emp_hash = hash_password("emp123").expect("hash emp");

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO users (id, username, password_hash, role, is_active, created_at, updated_at)
             VALUES ('user_admin_w6', 'admin', ?1, 'ADMIN', 1, ?2, ?2)",
            rusqlite::params![admin_hash, now],
        )?;
        conn.execute(
            "INSERT INTO users (id, username, password_hash, role, is_active, created_at, updated_at)
             VALUES ('user_emp_w6', 'cashier1', ?1, 'EMPLOYEE', 1, ?2, ?2)",
            rusqlite::params![emp_hash, now],
        )?;
        conn.execute(
            "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
             VALUES ('biz_w6', 'Wave 6 Store', '+919876543210', 'Market St', ?1, ?1)",
            rusqlite::params![now],
        )?;
        Ok(())
    })
    .expect("Failed to seed backup test env");

    (db, temp_dir, backup_dir)
}

fn auth_admin(db: &DatabaseManager) -> AuthenticatedIdentity {
    db.with_connection(|conn| {
        AuthService::authenticate(conn, "admin", "admin123")
            .map_err(|e| desktop_lib::db::operations::BusinessError::DatabaseError(e.to_string()))
    })
    .expect("admin login")
}

#[test]
fn stab_be_02_backup_path_traversal_and_containment_enforced() {
    let (db, temp_dir, backup_dir) = setup_isolated_backup_env("path_traversal");
    let admin = auth_admin(&db);
    let session = AuthSession::default();
    session.set_identity(Some(admin.clone()));

    // 1. Create a legitimate backup inside backup_dir
    let meta = BackupService::create_backup(&db, &admin, "MANUAL", Some("legit"), Some(&backup_dir))
        .expect("Failed to create valid backup");
    let valid_path = backup_dir.join(&meta.file_name);
    assert!(valid_path.exists());

    // 2. Copy valid backup OUTSIDE backup_dir (in temp_dir parent and nested sub/) to prove attacker cannot target real external files
    let outside_name = "outside_secret.mosbackup";
    let outside_path = temp_dir.join(outside_name);
    fs::copy(&valid_path, &outside_path).expect("copy outside");

    let nested_dir = backup_dir.join("sub");
    fs::create_dir_all(&nested_dir).expect("mkdir sub");
    let nested_file = nested_dir.join(&meta.file_name);
    fs::copy(&valid_path, &nested_file).expect("copy nested");

    // 3. Valid basename passes validate_backup_inner and restore_backup_inner
    let val_ok = validate_backup_inner(
        &db,
        &session,
        ValidateBackupPayload {
            file_name: meta.file_name.clone(),
        },
    )
    .expect("Valid basename must pass validation");
    assert!(val_ok.is_valid);

    let rst_ok = restore_backup_inner(
        &db,
        &session,
        RestoreBackupPayload {
            file_name: meta.file_name.clone(),
        },
    )
    .expect("Valid basename must restore cleanly");
    assert!(rst_ok.success);

    // 4. Reject traversal, nested paths, absolute paths, drive-relative paths, UNC paths, whitespace, empty, missing
    let outside_abs = outside_path.to_string_lossy().to_string();
    let temp_dir_str = temp_dir.to_string_lossy().to_string();
    let backup_dir_str = backup_dir.to_string_lossy().to_string();

    let malicious_inputs = vec![
        "".to_string(),
        "   ".to_string(),
        format!(" {} ", meta.file_name),
        ".".to_string(),
        "..".to_string(),
        format!("../{}", outside_name),
        format!("..\\{}", outside_name),
        format!("sub/{}", meta.file_name),
        format!("sub\\{}", meta.file_name),
        format!("./{}", meta.file_name),
        outside_abs.clone(),
        "/etc/passwd".to_string(),
        "C:\\Windows\\win.ini".to_string(),
        "C:outside.mosbackup".to_string(),
        "\\\\127.0.0.1\\c$\\outside.mosbackup".to_string(),
        "//server/share/outside.mosbackup".to_string(),
        format!("..\\backups\\{}", meta.file_name),
        "nonexistent_backup_12345.mosbackup".to_string(),
    ];

    for payload in malicious_inputs {
        let v_err = validate_backup_inner(
            &db,
            &session,
            ValidateBackupPayload {
                file_name: payload.clone(),
            },
        )
        .expect_err(&format!("validate_backup must reject {:?}", payload));
        assert!(
            !v_err.contains(&temp_dir_str) && !v_err.contains(&backup_dir_str),
            "validate error leaked internal filesystem path for {:?}: {}",
            payload,
            v_err
        );

        let r_err = restore_backup_inner(
            &db,
            &session,
            RestoreBackupPayload {
                file_name: payload.clone(),
            },
        )
        .expect_err(&format!("restore_backup must reject {:?}", payload));
        assert!(
            !r_err.contains(&temp_dir_str) && !r_err.contains(&backup_dir_str),
            "restore error leaked internal filesystem path for {:?}: {}",
            payload,
            r_err
        );
    }

    // 5. Symlink escape attempt (runtime check + explicit OS privilege reporting on Windows)
    let symlink_path = backup_dir.join("symlink_escape.mosbackup");
    #[cfg(windows)]
    let sym_res = std::os::windows::fs::symlink_file(&outside_path, &symlink_path);
    #[cfg(unix)]
    let sym_res = std::os::unix::fs::symlink(&outside_path, &symlink_path);

    match sym_res {
        Ok(()) => {
            assert!(
                BackupService::resolve_backup_path(&backup_dir, "symlink_escape.mosbackup").is_err(),
                "resolve_backup_path must reject file symlink"
            );

            let sym_val = validate_backup_inner(
                &db,
                &session,
                ValidateBackupPayload {
                    file_name: "symlink_escape.mosbackup".to_string(),
                },
            );
            assert!(sym_val.is_err(), "Symlink backup file must be rejected by validate_backup");

            let sym_rst = restore_backup_inner(
                &db,
                &session,
                RestoreBackupPayload {
                    file_name: "symlink_escape.mosbackup".to_string(),
                },
            );
            assert!(sym_rst.is_err(), "Symlink backup file must be rejected by restore_backup");

            assert!(
                BackupService::validate_backup_file(&symlink_path).is_err(),
                "Direct validate_backup_file must reject symlink"
            );
            assert!(
                BackupService::restore_backup_file(&db, &admin, &symlink_path).is_err(),
                "Direct restore_backup_file must reject symlink"
            );
        }
        #[cfg(windows)]
        Err(ref e) if e.raw_os_error() == Some(1314) => {
            println!(
                "[NOT_VERIFIED_OS_PRIVILEGE_1314] Windows symlink_file requires SeCreateSymbolicLinkPrivilege or Developer Mode (os error 1314); unprivileged NTFS reparse junction check runs next."
            );
        }
        Err(e) => {
            panic!("Unexpected error creating symlink fixture: {:?}", e);
        }
    }

    // 6. Unprivileged Windows NTFS directory junction reparse-point containment test
    #[cfg(windows)]
    {
        let junction_target_dir = temp_dir.join("external_junction_target");
        fs::create_dir_all(&junction_target_dir).expect("create external junction target dir");
        fs::copy(&valid_path, junction_target_dir.join("escaped.mosbackup"))
            .expect("seed external target file");
        let junction_path = backup_dir.join("junction_escape");
        let mklink_out = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &junction_path.to_string_lossy(),
                &junction_target_dir.to_string_lossy(),
            ])
            .output()
            .expect("invoke mklink /J");
        assert!(
            mklink_out.status.success(),
            "Expected unprivileged NTFS directory junction creation to succeed: {}",
            String::from_utf8_lossy(&mklink_out.stderr)
        );

        assert!(
            BackupService::resolve_backup_path(&backup_dir, "junction_escape").is_err(),
            "resolve_backup_path must reject NTFS junction entry"
        );
        assert!(
            BackupService::resolve_backup_path(&backup_dir, "junction_escape/escaped.mosbackup")
                .is_err(),
            "resolve_backup_path must reject nested path through NTFS junction"
        );
        assert!(
            BackupService::validate_backup_file(&junction_path).is_err(),
            "Direct validate_backup_file must reject NTFS reparse point"
        );
        assert!(
            BackupService::restore_backup_file(&db, &admin, &junction_path).is_err(),
            "Direct restore_backup_file must reject NTFS reparse point"
        );
        assert!(
            validate_backup_inner(
                &db,
                &session,
                ValidateBackupPayload {
                    file_name: "junction_escape".to_string(),
                },
            )
            .is_err(),
            "validate_backup_inner must reject NTFS junction"
        );
        assert!(
            restore_backup_inner(
                &db,
                &session,
                RestoreBackupPayload {
                    file_name: "junction_escape".to_string(),
                },
            )
            .is_err(),
            "restore_backup_inner must reject NTFS junction"
        );
        println!(
            "[VERIFIED_WINDOWS_REPARSE_JUNCTION] NTFS directory junction reparse point rejected across resolve/validate/restore paths."
        );

        // Remove junction entry cleanly before cleaning up temp_dir
        let _ = fs::remove_dir(&junction_path);
    }

    let _ = fs::remove_dir_all(&temp_dir);
}

fn setup_sub_license_session_env() -> (
    Connection,
    LicenseService,
    SubscriptionService,
    IdentityService,
    AuthSessionService,
    SigningKey,
) {
    let mut conn = Connection::open_in_memory().expect("Open in-memory DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    let mut key_bytes = [0u8; 32];
    OsRng.fill_bytes(&mut key_bytes);
    let signing_key = SigningKey::from_bytes(&key_bytes);
    let verifying_key = signing_key.verifying_key();

    let identity_service = IdentityService::new();
    let auth_service = AuthSessionService::with_config(AuthConfig {
        otp_expiry_seconds: 300,
        otp_max_attempts: 5,
        otp_cooldown_seconds: 0,
        session_expiry_seconds: 86_400,
        is_test_mode: true,
    });
    let subscription_service = SubscriptionService::new();
    let license_service = LicenseService::with_verifying_key(verifying_key);
    license_service
        .ensure_schema(&mut conn)
        .expect("Schema setup failed");

    (
        conn,
        license_service,
        subscription_service,
        identity_service,
        auth_service,
        signing_key,
    )
}

fn seed_merchant_with_sessions(
    conn: &mut Connection,
    identity_service: &IdentityService,
    auth_service: &AuthSessionService,
    mobile: &str,
) -> (String, String, String, String, String, String) {
    let acct = identity_service
        .create_merchant_account(conn, None, mobile, None)
        .expect("Create account");
    let biz = identity_service
        .create_business(conn, None, &acct.id, "Wave6 Store", mobile, "Market", None)
        .expect("Create business");

    let admin_user_id = match AuthService::create_initial_admin(
        conn,
        &format!("admin_{}", mobile.replace('+', "")),
        "AdminSecret123!",
        "AdminSecret123!",
        "Security Question?",
        "SecurityAnswer",
    ) {
        Ok(u) => u.user_id().to_string(),
        Err(_) => {
            let now = now_timestamp();
            let uid = format!("usr_adm_{}", mobile.replace('+', ""));
            conn.execute(
                "INSERT INTO users (id, username, password_hash, role, is_active, created_at, updated_at)
                 VALUES (?1, ?2, 'hash_adm', 'ADMIN', 1, ?3, ?3)",
                rusqlite::params![uid, format!("adm_{}", mobile.replace('+', "")), now],
            )
            .expect("Insert admin");
            uid
        }
    };

    identity_service
        .assign_business_user(conn, None, &biz.id, &admin_user_id, BusinessUserRole::Owner)
        .expect("Assign owner");

    let dev = identity_service
        .register_device(conn, None, &acct.id, DeviceType::Desktop, "POS-1", None)
        .expect("Register device");

    let dev_auth_repo = DeviceAuthRepository::new();
    let now = lic_now_iso();
    let _ = dev_auth_repo.create_entitlement(
        conn,
        &DeviceAccessEntitlement {
            id: format!("ent_{}", dev.id),
            merchant_account_id: acct.id.clone(),
            device_id: dev.id.clone(),
            state: DeviceEntitlementState::Active,
            source: DeviceEntitlementSource::DeviceAuthorization,
            issued_at: now.clone(),
            expires_at: None,
            revoked_at: None,
            created_at: now.clone(),
            updated_at: now.clone(),
        },
    );

    let req = auth_service
        .request_otp(conn, mobile, None, Some(&dev.id))
        .expect("Request admin OTP");
    let admin_ctx = auth_service
        .verify_otp(conn, mobile, req.test_otp.as_deref().unwrap(), &dev.id, Some(&admin_user_id))
        .expect("Verify admin OTP");

    // Seed employee and active employee session
    let emp_id = format!("usr_emp_{}", mobile.replace('+', ""));
    let emp_hash = hash_password("EmpSecret123!").expect("hash emp");
    let emp_uname = format!("emp_{}", mobile.replace('+', ""));
    conn.execute(
        "INSERT INTO users (id, username, password_hash, role, is_active, created_at, updated_at)
         VALUES (?1, ?2, ?3, 'EMPLOYEE', 1, ?4, ?4)",
        rusqlite::params![emp_id, emp_uname, emp_hash, now],
    )
    .expect("Insert employee");
    identity_service
        .assign_business_user(conn, None, &biz.id, &emp_id, BusinessUserRole::Employee)
        .expect("Assign employee");

    let emp_req = auth_service
        .request_otp(conn, mobile, None, Some(&dev.id))
        .expect("Request emp OTP");
    let emp_ctx = auth_service
        .verify_otp(
            conn,
            mobile,
            emp_req.test_otp.as_deref().unwrap(),
            &dev.id,
            Some(&emp_id),
        )
        .expect("Verify emp OTP");

    (
        acct.id,
        dev.id,
        admin_user_id,
        admin_ctx.session_token,
        emp_id,
        emp_ctx.session_token,
    )
}

fn sign_test_license_json(
    signing_key: &SigningKey,
    license_id: &str,
    account_id: &str,
    sub_id: &str,
) -> String {
    let valid_from = "2026-01-01T00:00:00Z";
    let expires_at = Some("2028-01-01T00:00:00Z");
    let canonical = build_canonical_payload(
        license_id,
        account_id,
        sub_id,
        "PRO",
        valid_from,
        expires_at,
        3,
        "ACCOUNT_LEVEL",
        1,
    );
    let signature = sign_canonical_payload_with_key(signing_key, &canonical);
    serde_json::to_string(&ImportLicenseTokenPayload {
        license_id: license_id.to_string(),
        merchant_account_id: account_id.to_string(),
        subscription_id: sub_id.to_string(),
        plan_code: "PRO".to_string(),
        issued_at: valid_from.to_string(),
        valid_from: valid_from.to_string(),
        expires_at: expires_at.map(ToString::to_string),
        device_limit: 3,
        device_binding_mode: "ACCOUNT_LEVEL".to_string(),
        license_version: 1,
        signature,
    })
    .unwrap()
}

#[test]
fn stab_be_03_strict_session_validation_rejects_empty_and_invalid_tokens() {
    let (mut conn, license_service, sub_service, id_service, auth_service, signing_key) =
        setup_sub_license_session_env();

    let (acct_id, dev_id, admin_id, admin_token, _emp_id, emp_token) =
        seed_merchant_with_sessions(&mut conn, &id_service, &auth_service, "+919811100011");
    let (acct_other, _, _, other_admin_token, _, _) =
        seed_merchant_with_sessions(&mut conn, &id_service, &auth_service, "+919822200022");

    // Note: even with an ADMIN row in DB and NO active session, empty/missing/whitespace tokens MUST fail!
    // 1. Empty token & whitespace token rejected on Subscription commands
    for bad_token in ["", "   ", "\t\n"] {
        let sub_helper = require_sub_owner_or_admin(&conn, &auth_service, bad_token, None);
        assert!(
            matches!(sub_helper, Err(SubscriptionError::SubscriptionUnauthorized(_))),
            "Subscription helper must reject empty/whitespace token {:?}",
            bad_token
        );
        let sub_act = subscription_activate_inner(
            &conn,
            &auth_service,
            ActivateSubscriptionInput {
                session_token: bad_token.to_string(),
                merchant_account_id: None,
                plan_code_or_id: "PRO".to_string(),
                duration_days: Some(30),
            },
        );
        assert!(sub_act.is_err());

        let sub_trial = subscription_start_trial_inner(
            &conn,
            &auth_service,
            StartTrialInput {
                session_token: bad_token.to_string(),
                merchant_account_id: None,
                duration_days: Some(14),
            },
        );
        assert!(sub_trial.is_err());

        let sub_create = subscription_create_inner(
            &conn,
            &auth_service,
            CreateSubscriptionInput {
                session_token: bad_token.to_string(),
                merchant_account_id: None,
                plan_code_or_id: "PRO".to_string(),
                duration_days: Some(30),
            },
        );
        assert!(sub_create.is_err());

        let sub_cancel = subscription_cancel_inner(
            &conn,
            &auth_service,
            CancelSubscriptionInput {
                session_token: bad_token.to_string(),
                merchant_account_id: None,
                reason: Some("attack".to_string()),
            },
        );
        assert!(sub_cancel.is_err());
    }

    // 2. Missing, empty, whitespace tokens rejected on License helper & commands
    for bad_opt in [None, Some(""), Some("   "), Some("\t")] {
        let lic_helper = require_license_owner_or_admin(&conn, &auth_service, bad_opt, None);
        assert_eq!(lic_helper.unwrap_err(), LicenseError::LicenseUnauthorized);

        let lic_imp = license_import_inner(
            &conn,
            &license_service,
            &auth_service,
            ImportLicenseInput {
                session_token: bad_opt.map(ToString::to_string),
                license_token_or_json: "{}".to_string(),
            },
        );
        assert_eq!(lic_imp.unwrap_err(), LicenseError::LicenseUnauthorized);

        let lic_act = license_activate_device_inner(
            &conn,
            &license_service,
            &auth_service,
            ActivateLicenseInput {
                session_token: bad_opt.map(ToString::to_string),
                license_grant_id: None,
                device_id: Some(dev_id.clone()),
            },
        );
        assert_eq!(lic_act.unwrap_err(), LicenseError::LicenseUnauthorized);

        let lic_rev = license_revoke_inner(
            &conn,
            &license_service,
            &auth_service,
            RevokeLicenseInput {
                session_token: bad_opt.map(ToString::to_string),
                license_grant_id: "lic_none".to_string(),
                reason: None,
            },
        );
        assert_eq!(lic_rev.unwrap_err(), LicenseError::LicenseUnauthorized);
    }

    // 3. Invalid forged token rejected & NEVER reflected in error messages
    let bogus = "tok_secret_attacker_probe_99999";
    let sub_invalid = require_sub_owner_or_admin(&conn, &auth_service, bogus, None).unwrap_err();
    assert!(matches!(sub_invalid, SubscriptionError::SubscriptionUnauthorized(_)));
    assert!(
        !sub_invalid.to_string().contains(bogus),
        "Error message must not expose supplied session token: {}",
        sub_invalid
    );

    let lic_invalid =
        require_license_owner_or_admin(&conn, &auth_service, Some(bogus), None).unwrap_err();
    assert_eq!(lic_invalid, LicenseError::LicenseUnauthorized);
    assert!(!lic_invalid.to_string().contains(bogus));

    // 4. Valid employee session strictly rejected
    let sub_emp = require_sub_owner_or_admin(&conn, &auth_service, &emp_token, None).unwrap_err();
    assert!(matches!(sub_emp, SubscriptionError::UnauthorizedRole(_)));

    let lic_emp =
        require_license_owner_or_admin(&conn, &auth_service, Some(&emp_token), None).unwrap_err();
    assert_eq!(lic_emp, LicenseError::LicenseUnauthorized);

    // 5. Cross-account identity mismatch strictly rejected
    let sub_mismatch =
        require_sub_owner_or_admin(&conn, &auth_service, &other_admin_token, Some(&acct_id))
            .unwrap_err();
    assert_eq!(sub_mismatch, SubscriptionError::MerchantAccountMismatch);

    let lic_mismatch = require_license_owner_or_admin(
        &conn,
        &auth_service,
        Some(&other_admin_token),
        Some(&acct_id),
    )
    .unwrap_err();
    assert_eq!(lic_mismatch, LicenseError::MerchantAccountMismatch);
    let _ = acct_other;

    // 6. Valid administrator session succeeds across Subscription & License flows
    let sub_res = subscription_activate_inner(
        &conn,
        &auth_service,
        ActivateSubscriptionInput {
            session_token: admin_token.clone(),
            merchant_account_id: Some(acct_id.clone()),
            plan_code_or_id: "PRO".to_string(),
            duration_days: Some(365),
        },
    )
    .expect("Valid admin session activates subscription");
    assert_eq!(sub_res.merchant_account_id, acct_id);

    let signed_json = sign_test_license_json(&signing_key, "lic_w6_ok", &acct_id, &sub_res.id);
    let grant = license_import_inner(
        &conn,
        &license_service,
        &auth_service,
        ImportLicenseInput {
            session_token: Some(admin_token.clone()),
            license_token_or_json: signed_json,
        },
    )
    .expect("Valid admin session imports license");
    assert_eq!(grant.id, "lic_w6_ok");

    // 7. Inactive / Revoked session strictly rejected
    let admin_req2 = auth_service
        .request_otp(&conn, "+919811100011", None, Some(&dev_id))
        .unwrap();
    let admin_ctx2 = auth_service
        .verify_otp(
            &conn,
            "+919811100011",
            admin_req2.test_otp.as_deref().unwrap(),
            &dev_id,
            Some(&admin_id),
        )
        .unwrap();
    let rev_tok = admin_ctx2.session_token;
    auth_service
        .revoke_session(&conn, &admin_ctx2.session_id, Some(&admin_id))
        .expect("revoke session");

    assert!(matches!(
        require_sub_owner_or_admin(&conn, &auth_service, &rev_tok, None),
        Err(SubscriptionError::SessionRevoked)
    ));
    assert_eq!(
        require_license_owner_or_admin(&conn, &auth_service, Some(&rev_tok), None).unwrap_err(),
        LicenseError::LicenseUnauthorized
    );

    // 8. Expired session strictly rejected
    let admin_req3 = auth_service
        .request_otp(&conn, "+919811100011", None, Some(&dev_id))
        .unwrap();
    let admin_ctx3 = auth_service
        .verify_otp(
            &conn,
            "+919811100011",
            admin_req3.test_otp.as_deref().unwrap(),
            &dev_id,
            Some(&admin_id),
        )
        .unwrap();
    conn.execute(
        "UPDATE auth_sessions SET expires_at = '2025-01-01T00:00:00Z' WHERE id = ?1",
        rusqlite::params![admin_ctx3.session_id],
    )
    .unwrap();
    assert!(matches!(
        require_sub_owner_or_admin(&conn, &auth_service, &admin_ctx3.session_token, None),
        Err(SubscriptionError::SessionExpired)
    ));
    assert_eq!(
        require_license_owner_or_admin(
            &conn,
            &auth_service,
            Some(&admin_ctx3.session_token),
            None
        )
        .unwrap_err(),
        LicenseError::LicenseUnauthorized
    );

    // 9. Revoking ALL active sessions (no active admin session in auth_sessions) still rejects empty token
    conn.execute("UPDATE auth_sessions SET status = 'REVOKED'", [])
        .unwrap();
    assert!(require_sub_owner_or_admin(&conn, &auth_service, "", None).is_err());
    assert!(require_license_owner_or_admin(&conn, &auth_service, None, None).is_err());

    // 10. Trusted desktop-admin context rejects empty & employee AuthSession, accepts verified DB ADMIN AuthSession
    let empty_desktop_session = AuthSession::default();
    assert!(require_trusted_desktop_admin_context(&conn, &empty_desktop_session, None).is_err());
    assert!(require_trusted_desktop_admin_license_context(&conn, &empty_desktop_session).is_err());

    let emp_ident = AuthService::authenticate(&conn, "emp_919811100011", "EmpSecret123!")
        .expect("Authenticate employee");
    let emp_desktop_session = AuthSession::default();
    emp_desktop_session.set_identity(Some(emp_ident));
    assert!(require_trusted_desktop_admin_context(&conn, &emp_desktop_session, None).is_err());
    assert!(require_trusted_desktop_admin_license_context(&conn, &emp_desktop_session).is_err());

    let adm_ident = AuthService::authenticate(&conn, "admin_919811100011", "AdminSecret123!")
        .expect("Authenticate admin");
    let adm_desktop_session = AuthSession::default();
    adm_desktop_session.set_identity(Some(adm_ident));
    let (resolved_acct, resolved_uid) =
        require_trusted_desktop_admin_context(&conn, &adm_desktop_session, None)
            .expect("Verified desktop admin AuthSession accepted");
    assert_eq!(resolved_acct, acct_id);
    assert_eq!(resolved_uid.as_deref(), Some(admin_id.as_str()));

    let (lic_acct, lic_uid) =
        require_trusted_desktop_admin_license_context(&conn, &adm_desktop_session)
            .expect("Verified desktop admin AuthSession accepted for license");
    assert_eq!(lic_acct, acct_id);
    assert_eq!(lic_uid.as_deref(), Some(admin_id.as_str()));
    let _ = sub_service;
}

#[test]
fn stab_be_01_backup_rbac_and_trusted_scheduler_enforced() {
    let (db, temp_dir, backup_dir) = setup_isolated_backup_env("rbac_policy");
    let admin = auth_admin(&db);
    let emp = db
        .with_connection(|conn| {
            AuthService::authenticate(conn, "cashier1", "emp123")
                .map_err(|e| desktop_lib::db::operations::BusinessError::DatabaseError(e.to_string()))
        })
        .expect("employee login");

    let unauth_session = AuthSession::default();
    let admin_session = AuthSession::default();
    admin_session.set_identity(Some(admin.clone()));
    let emp_session = AuthSession::default();
    emp_session.set_identity(Some(emp.clone()));

    // 1. Admin creates a manual backup
    let admin_meta = create_manual_backup_inner(
        &db,
        &admin_session,
        CreateManualBackupPayload {
            note: Some("Admin backup".to_string()),
        },
    )
    .expect("Admin must be able to create manual backup");
    assert_eq!(admin_meta.backup_type, "MANUAL");

    // 2. Unauthenticated caller denied across ALL privileged backup operations
    assert!(get_backup_status_inner(&db, &unauth_session).is_err());
    assert!(toggle_auto_backup_inner(
        &db,
        &unauth_session,
        ToggleAutoBackupPayload { enabled: true }
    )
    .is_err());
    assert!(create_manual_backup_inner(
        &db,
        &unauth_session,
        CreateManualBackupPayload { note: None }
    )
    .is_err());
    assert!(trigger_auto_backup_inner(
        &db,
        &unauth_session,
        TriggerAutoBackupPayload {
            is_internet_available: Some(true)
        }
    )
    .is_err());
    assert!(validate_backup_inner(
        &db,
        &unauth_session,
        ValidateBackupPayload {
            file_name: admin_meta.file_name.clone()
        }
    )
    .is_err());
    assert!(restore_backup_inner(
        &db,
        &unauth_session,
        RestoreBackupPayload {
            file_name: admin_meta.file_name.clone()
        }
    )
    .is_err());

    // 3. Unauthorized employee (no BACKUP_RESTORE permission) denied across all IPC & AUTO bypasses
    let before_count = BackupService::list_backups(&backup_dir).unwrap().len();
    assert!(get_backup_status_inner(&db, &emp_session).is_err());
    assert!(toggle_auto_backup_inner(
        &db,
        &emp_session,
        ToggleAutoBackupPayload { enabled: true }
    )
    .is_err());
    assert!(create_manual_backup_inner(
        &db,
        &emp_session,
        CreateManualBackupPayload { note: None }
    )
    .is_err());
    assert!(trigger_auto_backup_inner(
        &db,
        &emp_session,
        TriggerAutoBackupPayload {
            is_internet_available: Some(true)
        }
    )
    .is_err());
    assert!(validate_backup_inner(
        &db,
        &emp_session,
        ValidateBackupPayload {
            file_name: admin_meta.file_name.clone()
        }
    )
    .is_err());
    assert!(restore_backup_inner(
        &db,
        &emp_session,
        RestoreBackupPayload {
            file_name: admin_meta.file_name.clone()
        }
    )
    .is_err());
    // Direct BackupService AUTO call by unauthorized employee must ALSO fail
    assert!(BackupService::create_backup(&db, &emp, "AUTO", None, Some(&backup_dir)).is_err());
    assert!(BackupService::trigger_auto_backup(&db, &emp, true, Some(&backup_dir)).is_err());
    assert_eq!(
        BackupService::list_backups(&backup_dir).unwrap().len(),
        before_count,
        "Denied operations must not create partial backup files"
    );

    // 4. Grant explicit BACKUP_RESTORE permission to employee -> follows existing policy
    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO permissions (id, user_id, feature_key, is_enabled, updated_at)
             VALUES ('perm_w6_backup', ?1, 'BACKUP_RESTORE', 1, '2026-12-09T12:00:00Z')",
            rusqlite::params![emp.user_id()],
        )?;
        Ok(())
    })
    .expect("Grant BACKUP_RESTORE permission");

    assert!(get_backup_status_inner(&db, &emp_session).is_ok());
    let emp_manual_meta = create_manual_backup_inner(
        &db,
        &emp_session,
        CreateManualBackupPayload {
            note: Some("Permitted employee manual backup".to_string()),
        },
    )
    .expect("Employee with BACKUP_RESTORE permission can create manual backup");
    let emp_val = validate_backup_inner(
        &db,
        &emp_session,
        ValidateBackupPayload {
            file_name: emp_manual_meta.file_name.clone(),
        },
    )
    .expect("Employee with BACKUP_RESTORE permission can inspect/validate backup");
    assert!(emp_val.is_valid);

    // Restore and auto-backup settings/trigger remain strictly Admin-only even with BACKUP_RESTORE
    assert!(restore_backup_inner(
        &db,
        &emp_session,
        RestoreBackupPayload {
            file_name: emp_manual_meta.file_name.clone(),
        }
    )
    .is_err());
    assert!(toggle_auto_backup_inner(
        &db,
        &emp_session,
        ToggleAutoBackupPayload { enabled: true }
    )
    .is_err());
    assert!(trigger_auto_backup_inner(
        &db,
        &emp_session,
        TriggerAutoBackupPayload {
            is_internet_available: Some(true)
        }
    )
    .is_err());

    // 5. Admin validates & restores valid backup cleanly
    let admin_val = validate_backup_inner(
        &db,
        &admin_session,
        ValidateBackupPayload {
            file_name: admin_meta.file_name.clone(),
        },
    )
    .expect("Admin validates backup");
    assert!(admin_val.is_valid);
    let admin_rst = restore_backup_inner(
        &db,
        &admin_session,
        RestoreBackupPayload {
            file_name: admin_meta.file_name.clone(),
        },
    )
    .expect("Admin restores backup");
    assert!(admin_rst.success);
    assert!(
        admin_rst.session_invalidated,
        "Restore must invalidate the active in-memory session (Phase 7.9 B-01)"
    );
    assert!(
        admin_session.get_identity().is_err(),
        "Pre-restore session must require re-authentication after restore"
    );

    // Re-authenticate as Admin after restore before continuing privileged operations
    admin_session.set_identity(Some(auth_admin(&db)));

    // 6. Trusted internal scheduler works without user identity spoofing when enabled & online
    let sched_disabled =
        BackupService::run_scheduled_auto_backup(&db, true, Some(&backup_dir))
            .expect("Disabled scheduler must not error");
    assert!(sched_disabled.is_none());

    toggle_auto_backup_inner(
        &db,
        &admin_session,
        ToggleAutoBackupPayload { enabled: true },
    )
    .expect("Admin enables auto backup");

    let sched_offline =
        BackupService::run_scheduled_auto_backup(&db, false, Some(&backup_dir))
            .expect("Offline scheduler skips cleanly");
    assert!(sched_offline.is_none());

    let sched_ok = BackupService::run_scheduled_auto_backup(&db, true, Some(&backup_dir))
        .expect("Trusted internal scheduler succeeds when enabled and online")
        .expect("Scheduled auto backup metadata created");
    assert_eq!(sched_ok.backup_type, "AUTO");
    assert!(backup_dir.join(&sched_ok.file_name).exists());

    // Duplicate same-day trigger is safely skipped (Phase 7.9 B-06)
    let admin_trig_dup = trigger_auto_backup_inner(
        &db,
        &admin_session,
        TriggerAutoBackupPayload {
            is_internet_available: Some(true),
        },
    )
    .expect("Admin auto-backup trigger must succeed cleanly");
    assert!(
        admin_trig_dup.is_none(),
        "Same-day duplicate auto backup trigger must be skipped"
    );

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn stab_be_02_backup_restore_single_read_prevents_toctou_and_rejects_corruption() {
    let (db, temp_dir, backup_dir) = setup_isolated_backup_env("restore_toctou");
    let admin = auth_admin(&db);

    // Seed an identifiable business record that must survive failed restores and return on valid restore
    db.with_connection(|conn| {
        conn.execute(
            "UPDATE businesses SET name = 'ValidatedBaselineStore' WHERE id = 'biz_w6'",
            [],
        )
        .map_err(|e| desktop_lib::db::operations::BusinessError::DatabaseError(e.to_string()))?;
        Ok(())
    })
    .expect("seed validated business");

    let valid_meta =
        BackupService::create_backup(&db, &admin, "MANUAL", Some("baseline"), Some(&backup_dir))
            .expect("create valid baseline backup");
    let valid_path = backup_dir.join(&valid_meta.file_name);
    let original_package_json = fs::read_to_string(&valid_path).expect("read backup json");

    // 1. Corrupted JSON package is rejected and preserves active DB state
    let corrupt_path = backup_dir.join("corrupted.mosbackup");
    fs::write(&corrupt_path, "{ not valid json payload").expect("write corrupted file");
    let corrupt_res = BackupService::restore_backup_file(&db, &admin, &corrupt_path);
    assert!(corrupt_res.is_err(), "Corrupted backup must be rejected");

    // 2. Tampered SHA-256 checksum is rejected
    let mut tampered_json: serde_json::Value =
        serde_json::from_str(&original_package_json).expect("parse backup json");
    tampered_json["manifest"]["checksum_sha256"] =
        serde_json::Value::String("0".repeat(64));
    let bad_checksum_path = backup_dir.join("bad_checksum.mosbackup");
    fs::write(
        &bad_checksum_path,
        serde_json::to_string(&tampered_json).expect("serialize tampered"),
    )
    .expect("write bad checksum file");
    let checksum_val =
        BackupService::validate_backup_file(&bad_checksum_path).expect("validate returns report");
    assert!(!checksum_val.is_valid, "Tampered checksum must fail validation");
    let checksum_rst = BackupService::restore_backup_file(&db, &admin, &bad_checksum_path);
    assert!(
        checksum_rst.is_err(),
        "Restore with tampered checksum must be rejected"
    );

    // 3. Mutate active DB after baseline, then ensure post-validation file replacement cannot swap restored bytes
    db.with_connection(|conn| {
        conn.execute(
            "UPDATE businesses SET name = 'MutatedLiveStore' WHERE id = 'biz_w6'",
            [],
        )
        .map_err(|e| desktop_lib::db::operations::BusinessError::DatabaseError(e.to_string()))?;
        Ok(())
    })
    .expect("mutate active db");

    // Simulate an attacker swapping/corrupting the file on disk immediately AFTER validation succeeds
    // and BEFORE snapshot extraction: single-read restore MUST only write the already-validated bytes.
    let hook_target = valid_path.clone();
    let restore_res = BackupService::restore_backup_file_with_post_validation_hook(
        &db,
        &admin,
        &valid_path,
        move || {
            // Overwrite the backup file with corrupted unvalidated content right before step 3
            fs::write(&hook_target, "{ \"corrupted_after_validation\": true }")
                .expect("overwrite file in hook");
        },
    )
    .expect("Single-read restore must complete using the already-validated bytes");
    assert!(restore_res.success);

    let restored_name: String = db
        .with_connection(|conn| {
            conn.query_row(
                "SELECT name FROM businesses WHERE id = 'biz_w6'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| desktop_lib::db::operations::BusinessError::DatabaseError(e.to_string()))
        })
        .expect("query restored business");
    assert_eq!(
        restored_name, "ValidatedBaselineStore",
        "Restored database must match exact pre-validated bytes rather than post-validation disk swap"
    );

    // 4. Subsequent restore after the malicious overwrite (new read) must fail validation rather than blindly trusting stale filename
    let post_tamper_restore = BackupService::restore_backup_file(&db, &admin, &valid_path);
    assert!(
        post_tamper_restore.is_err(),
        "Fresh restore against tampered file must be rejected"
    );

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn stab_be_03_auth_error_sanitization_prevents_token_leakage() {
    let (mut conn, _license_service, _sub_service, id_service, auth_service, _signing_key) =
        setup_sub_license_session_env();
    let (_acct_id, dev_id, _admin_uid, admin_token, _emp_uid, _emp_token) =
        seed_merchant_with_sessions(&mut conn, &id_service, &auth_service, "+919876543288");

    let forged_bearer = "tok_super_secret_leaked_token_w62";
    let forged_raw_id = "sess_raw_secret_identifier_w62";

    // 1. validate_session must reject empty, whitespace, and forged tokens without echoing any token substring
    for bad_token in ["", "   ", forged_bearer, forged_raw_id] {
        let err = auth_service
            .validate_session(&conn, bad_token)
            .expect_err("Invalid token must fail validate_session");
        let rendered = err.to_string();
        assert!(
            !rendered.contains(forged_bearer) && !rendered.contains(forged_raw_id),
            "validate_session error leaked credential material: {}",
            rendered
        );
        if let AuthSessionError::SessionNotFound(ref inner_label) = err {
            assert_eq!(inner_label, "unrecognized_session");
        } else {
            panic!("Expected SessionNotFound for unrecognized token, got {:?}", err);
        }
    }

    // 2. revoke_session must not echo unrecognized bearer tokens either
    let revoke_err = auth_service
        .revoke_session(&conn, forged_bearer, None)
        .expect_err("Forged token must fail revoke_session");
    assert!(
        !revoke_err.to_string().contains(forged_bearer),
        "revoke_session error leaked bearer token: {}",
        revoke_err
    );

    // 3. subscription_evaluate_access_inner must reject empty/whitespace/invalid tokens cleanly without leaking tokens
    let empty_eval = subscription_evaluate_access_inner(
        &conn,
        &auth_service,
        EvaluateAccessInput {
            session_token: "".to_string(),
            device_id: Some(dev_id.clone()),
        },
    )
    .expect_err("Empty token must be rejected by subscription_evaluate_access_inner");
    assert_eq!(
        empty_eval,
        SubscriptionError::SubscriptionUnauthorized(
            "Authenticated session token is required".to_string()
        )
    );

    let ws_eval = subscription_evaluate_access_inner(
        &conn,
        &auth_service,
        EvaluateAccessInput {
            session_token: "   \t\n ".to_string(),
            device_id: Some(dev_id.clone()),
        },
    )
    .expect_err("Whitespace token must be rejected");
    assert_eq!(
        ws_eval,
        SubscriptionError::SubscriptionUnauthorized(
            "Authenticated session token is required".to_string()
        )
    );

    let forged_eval = subscription_evaluate_access_inner(
        &conn,
        &auth_service,
        EvaluateAccessInput {
            session_token: forged_bearer.to_string(),
            device_id: Some(dev_id.clone()),
        },
    )
    .expect_err("Forged token must fail subscription_evaluate_access_inner");
    let forged_eval_msg = forged_eval.to_string();
    assert!(
        !forged_eval_msg.contains(forged_bearer),
        "subscription_evaluate_access_inner leaked token: {}",
        forged_eval_msg
    );
    assert_eq!(
        forged_eval,
        SubscriptionError::SubscriptionUnauthorized("Invalid or inactive session".to_string())
    );

    // 4. DeviceAuthError conversion of SessionNotFound must also avoid reflecting raw token text
    let device_err = DeviceAuthError::from(AuthSessionError::SessionNotFound(
        forged_bearer.to_string(),
    ));
    assert!(
        !device_err.to_string().contains(forged_bearer),
        "DeviceAuthError leaked SessionNotFound payload: {}",
        device_err
    );

    // 5. Revoked and expired session behavior remain preserved cleanly without leaking live token
    auth_service
        .revoke_session(&conn, &admin_token, None)
        .expect("Revoke valid admin session");
    let revoked_eval = subscription_evaluate_access_inner(
        &conn,
        &auth_service,
        EvaluateAccessInput {
            session_token: admin_token.clone(),
            device_id: Some(dev_id),
        },
    )
    .expect_err("Revoked token must be rejected");
    assert_eq!(revoked_eval, SubscriptionError::SessionRevoked);
    assert!(!revoked_eval.to_string().contains(&admin_token));

    // 6. Verify audit tables never stored the raw forged bearer token
    let audit_hits: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM auth_audit_logs WHERE details LIKE ?1 OR target_id LIKE ?1",
            rusqlite::params![format!("%{}%", forged_bearer)],
            |r| r.get(0),
        )
        .unwrap_or(0);
    assert_eq!(audit_hits, 0, "Audit log must never record raw forged token");
}

#[test]
fn phase_72b_backup_uses_managed_scratch_dir_and_cleans_up() {
    let (db, temp_dir, _backup_dir) = setup_isolated_backup_env("managed_scratch");
    let custom_scratch = temp_dir.join("app_cache_scratch");
    fs::create_dir_all(&custom_scratch).expect("create custom scratch dir");

    // 1. Verify scratch directory resolution prefers Tauri-managed app cache path,
    //    and falls back to sibling `.backup_scratch` for file-backed DBs instead of OS temp_dir.
    assert_eq!(
        BackupService::resolve_backup_scratch_dir(Some(&custom_scratch), Some(&db)),
        custom_scratch
    );
    let db_sibling_scratch = db
        .db_path()
        .expect("file-backed test db")
        .parent()
        .expect("parent dir")
        .join(".backup_scratch");
    assert_eq!(
        BackupService::resolve_backup_scratch_dir(None, Some(&db)),
        db_sibling_scratch
    );

    let admin_session = AuthSession::default();
    admin_session.set_identity(Some(auth_admin(&db)));

    db.with_connection(|conn| {
        conn.execute(
            "UPDATE businesses SET name = 'ManagedScratchBaseline' WHERE id = 'biz_w6'",
            [],
        )
        .map_err(|e| desktop_lib::db::operations::BusinessError::DatabaseError(e.to_string()))?;
        Ok(())
    })
    .expect("seed business name");

    let created = create_manual_backup_inner(
        &db,
        &admin_session,
        CreateManualBackupPayload {
            note: Some("scratch-dir-test".to_string()),
        },
    )
    .expect("create manual backup");

    // Copy into a distinct managed backup_dir so `*_with_paths` operates strictly on explicit app paths
    let managed_backup_dir = temp_dir.join("managed_app_backups");
    fs::create_dir_all(&managed_backup_dir).expect("create managed backup dir");
    let default_file = BackupService::get_default_backup_dir(&db).join(&created.file_name);
    let managed_file = managed_backup_dir.join(&created.file_name);
    fs::copy(&default_file, &managed_file).expect("copy backup to managed backup_dir");

    // 2. Validate through managed paths and confirm scratch dir is completely cleaned up
    let report = validate_backup_inner_with_paths(
        &db,
        &admin_session,
        &managed_backup_dir,
        &custom_scratch,
        ValidateBackupPayload {
            file_name: created.file_name.clone(),
        },
    )
    .expect("validate_backup_inner_with_paths should succeed");
    assert!(report.is_valid, "Validation report should be valid");
    let remaining_after_val: Vec<_> = fs::read_dir(&custom_scratch)
        .expect("read custom scratch dir")
        .collect();
    assert!(
        remaining_after_val.is_empty(),
        "Scratch directory must contain zero leftover files after validation"
    );

    // 3. Mutate DB, then restore through managed paths and confirm DB state + clean scratch dir
    db.with_connection(|conn| {
        conn.execute(
            "UPDATE businesses SET name = 'MutatedBeforeManagedRestore' WHERE id = 'biz_w6'",
            [],
        )
        .map_err(|e| desktop_lib::db::operations::BusinessError::DatabaseError(e.to_string()))?;
        Ok(())
    })
    .expect("mutate business name");

    let restore = restore_backup_inner_with_paths(
        &db,
        &admin_session,
        &managed_backup_dir,
        &custom_scratch,
        RestoreBackupPayload {
            file_name: created.file_name,
        },
    )
    .expect("restore_backup_inner_with_paths should succeed");
    assert!(restore.success);

    let restored_name: String = db
        .with_connection(|conn| {
            conn.query_row(
                "SELECT name FROM businesses WHERE id = 'biz_w6'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| desktop_lib::db::operations::BusinessError::DatabaseError(e.to_string()))
        })
        .expect("query restored name");
    assert_eq!(restored_name, "ManagedScratchBaseline");

    let remaining_after_restore: Vec<_> = fs::read_dir(&custom_scratch)
        .expect("read custom scratch dir after restore")
        .collect();
    assert!(
        remaining_after_restore.is_empty(),
        "Scratch directory must contain zero leftover files after restore"
    );

    let _ = fs::remove_dir_all(&temp_dir);
}
