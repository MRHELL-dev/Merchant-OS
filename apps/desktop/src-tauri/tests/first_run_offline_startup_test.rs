use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use desktop_lib::auth::AuthService;
use desktop_lib::auth_session::commands::{
    auth_request_otp_with_service_inner, OtpRequestInput,
};
use desktop_lib::commands::{
    confirm_sale_inner, create_initial_admin_inner, create_product_batch_inner,
    get_auth_state_inner, login_inner, logout_inner, prepare_sale_inner,
    save_business_profile_inner, AuthSession, ConfirmSaleIpcInput, CreateInitialAdminInput,
    CreateProductDraftInput, CreateProductsBatchInput, LoginInput, PrepareSaleIpcInput,
    PreparedSaleCache, SaleItemIpcInput, SaveBusinessProfileInput,
};
use desktop_lib::db::migration::{
    get_all_tables, AUTH_SESSION_TABLES, BASELINE_TABLES, DEVICE_AUTH_TABLES, IDENTITY_TABLES,
    LICENSE_TABLES, SUBSCRIPTION_TABLES,
};
use desktop_lib::db::DatabaseManager;
use desktop_lib::keystore::DeviceKeystore;
use desktop_lib::subscription::commands::{
    subscription_activate_desktop_inner, subscription_activate_inner,
    subscription_get_overview_inner, subscription_list_plans_inner,
    subscription_start_trial_desktop_inner, ActivateSubscriptionInput, StartTrialInput,
};
use desktop_lib::subscription::error::SubscriptionError;
use desktop_lib::subscription::service::SubscriptionService;
use desktop_lib::{build_managed_auth_session_service, open_app_database, open_app_database_with_mode};

fn make_temp_dir(label: &str) -> (PathBuf, PathBuf) {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "merchant_os_first_run_offline_{}_{}_{}",
        label,
        std::process::id(),
        nanos
    ));
    let _ = fs::create_dir_all(&dir);
    let db_path = dir.join("merchant_os.db");
    (dir, db_path)
}

#[test]
fn test_01_fresh_desktop_startup_initializes_all_required_tables() {
    let (dir, db_path) = make_temp_dir("fresh_schema");
    let db = open_app_database(&db_path).expect("Desktop startup DB open must succeed");

    let tables = db.get_table_names().expect("List tables");

    for &tbl in BASELINE_TABLES {
        assert!(tables.contains(&tbl.to_string()), "Missing baseline table: {}", tbl);
    }
    for &tbl in IDENTITY_TABLES {
        assert!(tables.contains(&tbl.to_string()), "Missing identity table: {}", tbl);
    }
    for &tbl in AUTH_SESSION_TABLES {
        assert!(tables.contains(&tbl.to_string()), "Missing auth session table: {}", tbl);
    }
    for &tbl in DEVICE_AUTH_TABLES {
        assert!(tables.contains(&tbl.to_string()), "Missing device auth table: {}", tbl);
    }
    for &tbl in SUBSCRIPTION_TABLES {
        assert!(tables.contains(&tbl.to_string()), "Missing subscription table: {}", tbl);
    }
    for &tbl in LICENSE_TABLES {
        assert!(tables.contains(&tbl.to_string()), "Missing license table: {}", tbl);
    }
    assert!(tables.contains(&"notifications".to_string()));

    // Verify seeded subscription plans are immediately queryable
    let plans = db
        .with_connection(|conn| {
            Ok(subscription_list_plans_inner(conn, true))
        })
        .unwrap()
        .expect("Plan listing must succeed on fresh desktop DB");
    assert!(plans.iter().any(|p| p.code == "FREE"));
    assert!(plans.iter().any(|p| p.code == "TRIAL"));

    // Verify fresh DB does NOT pre-seed any merchant account or grant unearned entitlement
    let overview = db
        .with_connection(|conn| Ok(subscription_get_overview_inner(conn, "")))
        .unwrap()
        .expect("Overview query on empty DB must return unentitled state cleanly");
    assert!(!overview.can_access, "Fresh unconfigured DB must not grant access prematurely");
    assert_eq!(overview.effective_subscription_status, "NONE");

    drop(db);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_02_complete_first_run_onboarding_password_login_restart_and_offline_sale() {
    let (dir, db_path) = make_temp_dir("full_e2e_offline");
    let keystore_dir = dir.join("keystore");
    let device_keystore = Arc::new(DeviceKeystore::default_for_platform(keystore_dir));
    let auth_service = build_managed_auth_session_service(device_keystore);

    // 1. Fresh Launch -> Admin Setup -> Password Login -> Business Profile -> Free Offline Tier
    {
        let db = open_app_database(&db_path).expect("Open fresh desktop DB");
        let session = AuthSession::default();

        let initial_state = get_auth_state_inner(&db, &session).expect("Initial auth state");
        assert_eq!(initial_state.status, "FIRST_RUN_ADMIN_SETUP");

        // Create initial admin
        let admin = create_initial_admin_inner(
            &db,
            &session,
            CreateInitialAdminInput {
                username: "shop_owner".to_string(),
                password: "KiranaOwner#2026".to_string(),
                confirm_password: "KiranaOwner#2026".to_string(),
            },
        )
        .expect("Initial admin creation");
        assert_eq!(admin.role, "ADMIN");

        // Verify password-first login rejects wrong password and succeeds with right password
        logout_inner(&session).expect("Logout");
        assert!(login_inner(
            &db,
            &session,
            LoginInput {
                username: "shop_owner".to_string(),
                password: "WrongPassword!".to_string(),
            },
        )
        .is_err());

        let logged_in = login_inner(
            &db,
            &session,
            LoginInput {
                username: "shop_owner".to_string(),
                password: "KiranaOwner#2026".to_string(),
            },
        )
        .expect("Password login must succeed offline");
        assert_eq!(logged_in.username, "shop_owner");

        // Save business profile -> must create merchant_account + business_users bridge
        let profile = save_business_profile_inner(
            &db,
            &session,
            SaveBusinessProfileInput {
                name: "Shree Ganesh Kirana".to_string(),
                phone: "+919876543210".to_string(),
                address: "Main Bazaar, Jaipur".to_string(),
            },
        )
        .expect("Save business profile");
        assert_eq!(profile.name, "Shree Ganesh Kirana");

        let pre_sub_overview = db
            .with_connection(|conn| Ok(subscription_get_overview_inner(conn, "")))
            .unwrap()
            .expect("Overview before plan selection");
        assert!(
            !pre_sub_overview.merchant_account_id.is_empty(),
            "save_business_profile must create an active merchant_account"
        );
        assert!(
            !pre_sub_overview.can_access,
            "Access must stay locked until a valid plan or trial is selected"
        );

        // Activate FREE offline plan via explicit authenticated desktop-admin path
        let sub = db
            .with_connection(|conn| {
                Ok(subscription_activate_desktop_inner(
                    conn,
                    &session,
                    ActivateSubscriptionInput {
                        session_token: String::new(),
                        merchant_account_id: None,
                        plan_code_or_id: "FREE".to_string(),
                        duration_days: None,
                    },
                ))
            })
            .unwrap()
            .expect("Activating FREE offline plan must succeed with authenticated desktop AuthSession");
        assert_eq!(sub.status, "ACTIVE");

        let unlocked_overview = db
            .with_connection(|conn| Ok(subscription_get_overview_inner(conn, "")))
            .unwrap()
            .expect("Overview after FREE plan activation");
        assert!(unlocked_overview.can_access, "Workspace must unlock once FREE plan is active");
    }

    // 2. Simulate Full App Restart + Offline Operation (new DatabaseManager & new AuthSession)
    {
        let db = open_app_database(&db_path).expect("Reopen desktop DB after restart");
        let session = AuthSession::default();
        let sale_cache = PreparedSaleCache::default();

        let state_before_login = get_auth_state_inner(&db, &session).expect("Auth state after restart");
        assert_eq!(state_before_login.status, "UNAUTHENTICATED");
        assert!(state_before_login.business.is_some());

        login_inner(
            &db,
            &session,
            LoginInput {
                username: "shop_owner".to_string(),
                password: "KiranaOwner#2026".to_string(),
            },
        )
        .expect("Existing admin password login after restart");

        let overview = db
            .with_connection(|conn| Ok(subscription_get_overview_inner(conn, "")))
            .unwrap()
            .expect("Offline entitlement check after restart");
        assert!(overview.can_access, "Valid local FREE tier must keep workspace unlocked offline");

        // Perform core shop operation offline: add product + complete cash sale
        let created = create_product_batch_inner(
            &db,
            &session,
            CreateProductsBatchInput {
                products: vec![CreateProductDraftInput {
                    name: "Tata Salt 1kg".to_string(),
                    product_type: "PACKAGED".to_string(),
                    unit: "pcs".to_string(),
                    barcode: None,
                    barcode_type: None,
                    cost_price_cents: 2200,
                    selling_price_cents: 2800,
                    initial_stock_millie: 10_000,
                    min_stock_level_millie: 2_000,
                }],
            },
        )
        .expect("Offline product creation");
        let prod_id = created[0].id.clone();

        let quote = prepare_sale_inner(
            &db,
            &session,
            &sale_cache,
            PrepareSaleIpcInput {
                customer_id: None,
                settlement_mode: "PAID".to_string(),
                payment_method: Some("CASH".to_string()),
                items: vec![SaleItemIpcInput {
                    product_id: prod_id,
                    quantity: 2_000,
                }],
            },
        )
        .expect("Offline prepare sale");

        let receipt = confirm_sale_inner(
            &db,
            &session,
            &sale_cache,
            ConfirmSaleIpcInput {
                preparation_token: quote.preparation_token,
            },
        )
        .expect("Offline confirm sale");
        assert_eq!(receipt.total_amount_cents, 5600);
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_03_managed_auth_session_service_works_across_otp_and_trial_activation() {
    let (dir, db_path) = make_temp_dir("managed_auth_service");
    let keystore_dir = dir.join("keystore");
    let device_keystore = Arc::new(DeviceKeystore::default_for_platform(keystore_dir));
    let auth_service = build_managed_auth_session_service(device_keystore);

    let db = open_app_database(&db_path).expect("Open desktop DB");
    let session = AuthSession::default();

    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "trial_admin".to_string(),
            password: "StrongPassword#1".to_string(),
            confirm_password: "StrongPassword#1".to_string(),
        },
    )
    .expect("Admin creation");

    save_business_profile_inner(
        &db,
        &session,
        SaveBusinessProfileInput {
            name: "Trial Mart".to_string(),
            phone: "+919800001122".to_string(),
            address: "Pune".to_string(),
        },
    )
    .expect("Business profile");

    // Verify OTP request works through the shared managed AuthSessionService
    let otp_res = auth_request_otp_with_service_inner(
        &db,
        &session,
        &auth_service,
        OtpRequestInput {
            mobile_number: "+919800001122".to_string(),
            device_id: None,
        },
    )
    .expect("OTP request using managed AuthSessionService must succeed");
    assert!(!otp_res.challenge_id.is_empty());

    // Verify Trial activation works via explicit authenticated desktop-admin path
    let trial = db
        .with_connection(|conn| {
            Ok(subscription_start_trial_desktop_inner(
                conn,
                &session,
                StartTrialInput {
                    session_token: String::new(),
                    merchant_account_id: None,
                    duration_days: Some(14),
                },
            ))
        })
        .unwrap()
        .expect("14-day trial activation must succeed");
    assert_eq!(trial.status, "TRIAL");

    let overview = db
        .with_connection(|conn| Ok(subscription_get_overview_inner(conn, "")))
        .unwrap()
        .expect("Overview");
    assert!(overview.can_access);
    assert!(!overview.is_trial_eligible);

    drop(db);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_04_missing_or_corrupted_schema_and_expired_entitlements_fail_closed() {
    let (dir, db_path) = make_temp_dir("fail_closed");
    let keystore_dir = dir.join("keystore");
    let device_keystore = Arc::new(DeviceKeystore::default_for_platform(keystore_dir));
    let auth_service = build_managed_auth_session_service(device_keystore);

    // 1. Release mode DB initialization failure must return Err rather than silent fallback
    let invalid_path = std::env::temp_dir();
    assert!(
        open_app_database_with_mode(&invalid_path, true).is_err(),
        "Invalid DB path in release mode must return error"
    );

    // 2. Unmigrated/missing schema on subscription overview must return DatabaseError, NOT silent false
    {
        let raw_db = DatabaseManager::open_in_memory().expect("Open baseline-only DB");
        let err = raw_db
            .with_connection(|conn| Ok(subscription_get_overview_inner(conn, "")))
            .unwrap()
            .expect_err("Missing merchant_accounts table must surface an explicit error");
        assert!(
            err.to_string().contains("merchant_accounts")
                || err.to_string().contains("DATABASE_ERROR"),
            "Expected schema/database error, got: {}",
            err
        );
    }

    // 3. Expired entitlement stays blocked offline and cannot elevate without valid renewal
    let db = open_app_database(&db_path).expect("Open desktop DB");
    let session = AuthSession::default();
    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "exp_admin".to_string(),
            password: "StrongPassword#2".to_string(),
            confirm_password: "StrongPassword#2".to_string(),
        },
    )
    .unwrap();
    save_business_profile_inner(
        &db,
        &session,
        SaveBusinessProfileInput {
            name: "Expiry Store".to_string(),
            phone: "+919811112233".to_string(),
            address: "Surat".to_string(),
        },
    )
    .unwrap();

    db.with_connection(|conn| {
        Ok(subscription_start_trial_desktop_inner(
            conn,
            &session,
            StartTrialInput {
                session_token: String::new(),
                merchant_account_id: None,
                duration_days: Some(14),
            },
        ))
    })
    .unwrap()
    .unwrap();

    // Expire both subscription and account entitlement in DB
    db.with_connection(|conn| {
        conn.execute(
            "UPDATE subscriptions SET expires_at = '2020-01-01T00:00:00.000Z'",
            [],
        )?;
        conn.execute(
            "UPDATE merchant_account_entitlements SET expires_at = '2020-01-01T00:00:00.000Z'",
            [],
        )?;
        Ok(())
    })
    .unwrap();

    let expired_overview = db
        .with_connection(|conn| Ok(subscription_get_overview_inner(conn, "")))
        .unwrap()
        .unwrap();
    assert!(!expired_overview.can_access, "Expired entitlement must be denied offline");
    assert_eq!(expired_overview.effective_subscription_status, "EXPIRED");

    // Sub-check: Active EMPLOYEE OTP session cannot elevate via empty session_token
    let admin_ident = session.get_identity().expect("Admin session active");
    db.with_connection(|conn| {
        let emp_id = AuthService::create_employee(conn, &admin_ident, "cashier1", "Cashier#123")
            .map_err(|e| desktop_lib::db::operations::BusinessError::DatabaseError(e.to_string()))?;
        let acct_id: String = conn.query_row("SELECT id FROM merchant_accounts LIMIT 1", [], |r| r.get(0))?;
        let biz_id: String = conn.query_row("SELECT id FROM businesses LIMIT 1", [], |r| r.get(0))?;
        conn.execute(
            "INSERT INTO devices (id, merchant_account_id, device_type, device_name, status, registered_at, last_seen_at)
             VALUES ('dev_emp_test', ?1, 'DESKTOP', 'POS 2', 'ACTIVE', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            rusqlite::params![acct_id],
        )?;
        conn.execute(
            "INSERT INTO business_users (id, user_id, business_id, role, status, created_at, updated_at)
             VALUES ('bu_emp1', ?1, ?2, 'EMPLOYEE', 'ACTIVE', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            rusqlite::params![emp_id, biz_id],
        )?;
        conn.execute(
            "INSERT INTO auth_sessions (id, session_token_hash, merchant_account_id, device_id, business_user_id, user_id, status, created_at, expires_at, last_activity_at)
             VALUES ('sess_emp1', 'hash_emp1', ?1, 'dev_emp_test', 'bu_emp1', ?2, 'ACTIVE', '2026-01-01T00:00:00Z', '2099-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            rusqlite::params![acct_id, emp_id],
        )?;
        let err = subscription_activate_inner(
            conn,
            &auth_service,
            ActivateSubscriptionInput {
                session_token: String::new(),
                merchant_account_id: None,
                plan_code_or_id: "FREE".to_string(),
                duration_days: None,
            },
        )
        .expect_err("Empty token must always be rejected without admin fallback");
        assert!(matches!(err, SubscriptionError::SubscriptionUnauthorized(_)));

        // And an authenticated Employee desktop AuthSession must also be rejected with UnauthorizedRole
        let emp_ident = AuthService::authenticate(conn, "cashier1", "Cashier#123")
            .map_err(|e| desktop_lib::db::operations::BusinessError::DatabaseError(e.to_string()))?;
        let emp_session = AuthSession::default();
        emp_session.set_identity(Some(emp_ident));
        let emp_err = subscription_activate_desktop_inner(
            conn,
            &emp_session,
            ActivateSubscriptionInput {
                session_token: String::new(),
                merchant_account_id: None,
                plan_code_or_id: "FREE".to_string(),
                duration_days: None,
            },
        )
        .expect_err("Employee desktop AuthSession must be rejected");
        assert_eq!(emp_err, SubscriptionError::UnauthorizedRole("EMPLOYEE".to_string()));
        Ok(())
    })
    .unwrap();

    drop(db);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_05_existing_pre_identity_database_upgrades_safely_and_preserves_data() {
    let (dir, db_path) = make_temp_dir("legacy_upgrade");

    // 1. Simulate an existing V1/V2 merchant DB created before identity/subscription migrations
    {
        let legacy_db = DatabaseManager::open(&db_path).expect("Create pre-identity DB");
        let legacy_session = AuthSession::default();

        create_initial_admin_inner(
            &legacy_db,
            &legacy_session,
            CreateInitialAdminInput {
                username: "legacy_owner".to_string(),
                password: "LegacyPassword#9".to_string(),
                confirm_password: "LegacyPassword#9".to_string(),
            },
        )
        .unwrap();

        save_business_profile_inner(
            &legacy_db,
            &legacy_session,
            SaveBusinessProfileInput {
                name: "Old Heritage Store".to_string(),
                phone: "+919899001122".to_string(),
                address: "Chandni Chowk, Delhi".to_string(),
            },
        )
        .unwrap();

        create_product_batch_inner(
            &legacy_db,
            &legacy_session,
            CreateProductsBatchInput {
                products: vec![CreateProductDraftInput {
                    name: "Heritage Tea 500g".to_string(),
                    product_type: "PACKAGED".to_string(),
                    unit: "pcs".to_string(),
                    barcode: None,
                    barcode_type: None,
                    cost_price_cents: 12000,
                    selling_price_cents: 15000,
                    initial_stock_millie: 25_000,
                    min_stock_level_millie: 5_000,
                }],
            },
        )
        .unwrap();

        // Confirm merchant_accounts didn't exist yet on legacy DB
        let tables = legacy_db.get_table_names().unwrap();
        assert!(!tables.contains(&"merchant_accounts".to_string()));
    }

    // 2. Reopen via desktop startup opener -> upgrades schema & bridges legacy shop cleanly
    {
        let upgraded_db = open_app_database(&db_path).expect("Upgrade legacy DB cleanly");
        let session = AuthSession::default();

        upgraded_db
            .with_connection(|conn| {
                let tables = get_all_tables(conn)?;
                assert!(tables.contains(&"merchant_accounts".to_string()));
                assert!(tables.contains(&"subscriptions".to_string()));
                assert!(tables.contains(&"subscription_plans".to_string()));

                // Verify existing product data was preserved verbatim
                let prod_name: String = conn.query_row(
                    "SELECT name FROM products WHERE name = 'Heritage Tea 500g'",
                    [],
                    |r| r.get(0),
                )?;
                assert_eq!(prod_name, "Heritage Tea 500g");

                // Verify legacy business was bridged to LEGACY_ACCESS offline access
                let overview = subscription_get_overview_inner(conn, "")
                    .map_err(|e| desktop_lib::db::operations::BusinessError::DatabaseError(e.to_string()))?;
                assert!(overview.can_access, "Existing legacy shop must keep access on upgrade");
                assert_eq!(overview.effective_subscription_status, "ACTIVE");
                assert_eq!(
                    overview.plan.as_ref().map(|p| p.code.as_str()),
                    Some("LEGACY_ACCESS")
                );

                Ok(())
            })
            .unwrap();

        // Password login with existing credentials must continue working
        let user = login_inner(
            &upgraded_db,
            &session,
            LoginInput {
                username: "legacy_owner".to_string(),
                password: "LegacyPassword#9".to_string(),
            },
        )
        .expect("Legacy admin password login after upgrade");
        assert_eq!(user.username, "legacy_owner");

        // Re-opening a second time must remain completely idempotent
        drop(upgraded_db);
        let reopened_again = open_app_database(&db_path).expect("Second desktop open idempotent");
        let sub_svc = SubscriptionService::new();
        reopened_again
            .with_connection(|conn| {
                let acct_count: i64 = conn.query_row("SELECT COUNT(*) FROM merchant_accounts", [], |r| r.get(0))?;
                assert_eq!(acct_count, 1);
                let acct_id: String = conn.query_row("SELECT id FROM merchant_accounts LIMIT 1", [], |r| r.get(0))?;
                let ov = sub_svc
                    .get_subscription_overview(conn, &acct_id)
                    .map_err(|e| desktop_lib::db::operations::BusinessError::DatabaseError(e.to_string()))?;
                assert!(ov.can_access);
                Ok(())
            })
            .unwrap();
    }

    let _ = fs::remove_dir_all(&dir);
}
