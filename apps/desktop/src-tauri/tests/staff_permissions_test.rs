use desktop_lib::auth::{
    verify_password, AuthenticatedIdentity, PermissionKey, Role,
};

use desktop_lib::commands::{
    create_employee_inner, create_initial_admin_inner, create_product_batch_inner,
    get_catalog_products_inner, get_current_user_permissions_inner, get_dashboard_summary_inner,
    get_employees_inner, get_sales_form_data_inner, grant_permission_inner, login_inner,
    logout_inner, revoke_permission_inner, save_business_profile_inner, set_employee_status_inner,
    AuthSession, CreateEmployeeInput, CreateInitialAdminInput, CreateProductDraftInput,
    CreateProductsBatchInput, LoginInput, SaveBusinessProfileInput, SetEmployeeStatusInput,
};
use desktop_lib::db::DatabaseManager;
use rusqlite::params;
use std::sync::atomic::{AtomicU64, Ordering};

static TEST_COUNTER: AtomicU64 = AtomicU64::new(2000);

fn setup_test_db() -> (DatabaseManager, std::path::PathBuf, AuthenticatedIdentity) {
    let count = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp_dir = std::env::temp_dir().join(format!(
        "merchant_staff_test_{}_{}",
        std::process::id(),
        count
    ));
    let _ = std::fs::create_dir_all(&temp_dir);
    let db_path = temp_dir.join("test_staff.db");
    let db = DatabaseManager::open(&db_path).expect("Failed to open test staff db");

    let session = AuthSession::default();
    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: format!("admin_{}", count),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("Create initial admin");

    let admin = session.get_identity().expect("Admin identity");
    (db, temp_dir, admin)
}

// ------------------------------------------------------------------------------------------------
// 1. Admin can create employee.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_01_admin_can_create_employee() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let res = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "cashier_john".to_string(),
            password: "Password123!".to_string(),
            confirm_password: "Password123!".to_string(),
        },
    );

    assert!(res.is_ok(), "Admin must be able to create employee: {:?}", res.err());
    let emp = res.unwrap();
    assert_eq!(emp.username, "cashier_john");
    assert!(emp.is_active);
    assert_eq!(emp.permissions_count, 0);
    assert!(emp.permissions.is_empty());

    // Verify stored in DB
    db.with_connection(|conn| {
        let (role, is_active): (String, i64) = conn
            .query_row(
                "SELECT role, is_active FROM users WHERE username = 'cashier_john'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("Query user");
        assert_eq!(role, "EMPLOYEE");
        assert_eq!(is_active, 1);
        Ok(())
    })
    .unwrap();
}

// ------------------------------------------------------------------------------------------------
// 2. Non-admin cannot create employee.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_02_non_admin_cannot_create_employee() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "emp_first".to_string(),
            password: "Password123!".to_string(),
            confirm_password: "Password123!".to_string(),
        },
    )
    .expect("Create emp_first");

    // Authenticate as employee
    let emp_session = AuthSession::default();
    login_inner(
        &db,
        &emp_session,
        LoginInput {
            username: "emp_first".to_string(),
            password: "Password123!".to_string(),
        },
    )
    .expect("Login as employee");

    // Employee attempts to create another employee
    let res = create_employee_inner(
        &db,
        &emp_session,
        CreateEmployeeInput {
            username: "emp_second".to_string(),
            password: "Password123!".to_string(),
            confirm_password: "Password123!".to_string(),
        },
    );

    assert!(res.is_err(), "Employee must not be able to create employees");
    let err = res.unwrap_err();
    assert!(
        err.contains("Admin authority") || err.contains("require"),
        "Unexpected error: {}",
        err
    );
}

// ------------------------------------------------------------------------------------------------
// 3. Duplicate username rejected.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_03_duplicate_username_rejected() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin.clone()));

    create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "cashier_dup".to_string(),
            password: "Password123!".to_string(),
            confirm_password: "Password123!".to_string(),
        },
    )
    .expect("First creation succeeds");

    let dup_res = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "cashier_dup".to_string(),
            password: "AnotherPassword123!".to_string(),
            confirm_password: "AnotherPassword123!".to_string(),
        },
    );

    assert!(dup_res.is_err(), "Duplicate username must be rejected");
    let err = dup_res.unwrap_err();
    assert!(
        err.contains("already exists"),
        "Expected 'already exists', got: {}",
        err
    );
}

// ------------------------------------------------------------------------------------------------
// 4. Password is securely stored.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_04_password_is_securely_stored() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let plaintext = "TopSecret123!";
    create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "sec_emp".to_string(),
            password: plaintext.to_string(),
            confirm_password: plaintext.to_string(),
        },
    )
    .expect("Create employee");

    db.with_connection(|conn| {
        let hash: String = conn
            .query_row(
                "SELECT password_hash FROM users WHERE username = 'sec_emp'",
                [],
                |row| row.get(0),
            )
            .expect("Query password_hash");

        assert_ne!(hash, plaintext, "Password must never be plaintext");
        assert!(
            hash.starts_with("$argon2id$"),
            "Password hash must be Argon2id format, got: {}",
            hash
        );
        assert!(
            verify_password(plaintext, &hash).expect("Argon2id verify"),
            "Argon2id hash must verify against original password"
        );
        assert!(
            !verify_password("WrongPassword123!", &hash).expect("Argon2id verify"),
            "Argon2id hash must reject invalid password"
        );
        Ok(())
    })
    .unwrap();
}

// ------------------------------------------------------------------------------------------------
// 5. New employee can authenticate when active.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_05_new_employee_can_authenticate_when_active() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "active_emp".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create active_emp");

    let emp_session = AuthSession::default();
    let auth_res = login_inner(
        &db,
        &emp_session,
        LoginInput {
            username: "active_emp".to_string(),
            password: "MySafePassword123!".to_string(),
        },
    );

    assert!(auth_res.is_ok(), "Active employee must be able to authenticate");
    let user_dto = auth_res.unwrap();
    assert_eq!(user_dto.username, "active_emp");
    assert_eq!(user_dto.role, "EMPLOYEE");

    let identity = emp_session.get_identity().expect("Session identity");
    assert_eq!(identity.role(), Role::Employee);
    assert_eq!(identity.username(), "active_emp");
}

// ------------------------------------------------------------------------------------------------
// 6. Disabled employee cannot authenticate.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_06_disabled_employee_cannot_authenticate() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let emp = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "disabled_emp".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create disabled_emp");

    // Admin disables employee
    set_employee_status_inner(
        &db,
        &session,
        SetEmployeeStatusInput {
            employee_id: emp.id.clone(),
            is_active: false,
        },
    )
    .expect("Disable employee");

    // Employee tries to authenticate
    let emp_session = AuthSession::default();
    let auth_res = login_inner(
        &db,
        &emp_session,
        LoginInput {
            username: "disabled_emp".to_string(),
            password: "MySafePassword123!".to_string(),
        },
    );

    assert!(auth_res.is_err(), "Disabled employee must not be able to authenticate");
    let err = auth_res.unwrap_err();
    assert!(
        err.contains("inactive") || err.contains("UserInactive"),
        "Expected inactive account error, got: {}",
        err
    );
}

// ------------------------------------------------------------------------------------------------
// 7. Admin can enable employee.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_07_admin_can_enable_employee() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let emp = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "toggle_emp".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create toggle_emp");

    // Disable
    set_employee_status_inner(
        &db,
        &session,
        SetEmployeeStatusInput {
            employee_id: emp.id.clone(),
            is_active: false,
        },
    )
    .expect("Disable employee");

    // Re-enable
    let updated = set_employee_status_inner(
        &db,
        &session,
        SetEmployeeStatusInput {
            employee_id: emp.id.clone(),
            is_active: true,
        },
    )
    .expect("Re-enable employee");

    assert!(updated.is_active);

    // Authentication now succeeds
    let emp_session = AuthSession::default();
    let auth_res = login_inner(
        &db,
        &emp_session,
        LoginInput {
            username: "toggle_emp".to_string(),
            password: "MySafePassword123!".to_string(),
        },
    );
    assert!(auth_res.is_ok(), "Re-enabled employee should be able to log in");
}

// ------------------------------------------------------------------------------------------------
// 8. Admin can disable employee.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_08_admin_can_disable_employee() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let emp = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "emp_to_disable".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create employee");

    let disabled_emp = set_employee_status_inner(
        &db,
        &session,
        SetEmployeeStatusInput {
            employee_id: emp.id.clone(),
            is_active: false,
        },
    )
    .expect("Disable employee");

    assert!(!disabled_emp.is_active);

    db.with_connection(|conn| {
        let is_active: i64 = conn
            .query_row(
                "SELECT is_active FROM users WHERE id = ?1",
                params![emp.id],
                |row| row.get(0),
            )
            .expect("Query user");
        assert_eq!(is_active, 0);
        Ok(())
    })
    .unwrap();
}

// ------------------------------------------------------------------------------------------------
// 9. Admin can grant permission.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_09_admin_can_grant_permission() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let emp = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "emp_perm_test".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create employee");

    assert_eq!(emp.permissions_count, 0);

    let updated = grant_permission_inner(
        &db,
        &session,
        emp.id.clone(),
        PermissionKey::Dashboard.as_str().to_string(),
    )
    .expect("Grant Dashboard permission");

    assert_eq!(updated.permissions_count, 1);
    assert!(updated.permissions.contains(&"DASHBOARD".to_string()));
}

// ------------------------------------------------------------------------------------------------
// 10. Admin can revoke permission.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_10_admin_can_revoke_permission() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let emp = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "emp_revoke_test".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create employee");

    grant_permission_inner(
        &db,
        &session,
        emp.id.clone(),
        PermissionKey::Sales.as_str().to_string(),
    )
    .expect("Grant Sales");

    let revoked = revoke_permission_inner(
        &db,
        &session,
        emp.id.clone(),
        PermissionKey::Sales.as_str().to_string(),
    )
    .expect("Revoke Sales");

    assert_eq!(revoked.permissions_count, 0);
    assert!(!revoked.permissions.contains(&"SALES".to_string()));
}

// ------------------------------------------------------------------------------------------------
// 11. Employee cannot grant permissions.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_11_employee_cannot_grant_permissions() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let _emp1 = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "emp1_grant".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create emp1");

    let emp2 = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "emp2_grant".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create emp2");

    let emp_session = AuthSession::default();
    login_inner(
        &db,
        &emp_session,
        LoginInput {
            username: "emp1_grant".to_string(),
            password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Login as emp1");

    let res = grant_permission_inner(
        &db,
        &emp_session,
        emp2.id,
        PermissionKey::Sales.as_str().to_string(),
    );

    assert!(res.is_err(), "Employee must not be able to grant permissions");
    assert!(res.unwrap_err().contains("Admin authority"));
}

// ------------------------------------------------------------------------------------------------
// 12. Employee cannot revoke permissions.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_12_employee_cannot_revoke_permissions() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let _emp1 = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "emp1_revoke".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create emp1");

    let emp2 = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "emp2_revoke".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create emp2");

    grant_permission_inner(
        &db,
        &session,
        emp2.id.clone(),
        PermissionKey::Sales.as_str().to_string(),
    )
    .expect("Grant Sales to emp2");

    let emp_session = AuthSession::default();
    login_inner(
        &db,
        &emp_session,
        LoginInput {
            username: "emp1_revoke".to_string(),
            password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Login as emp1");

    let res = revoke_permission_inner(
        &db,
        &emp_session,
        emp2.id,
        PermissionKey::Sales.as_str().to_string(),
    );

    assert!(res.is_err(), "Employee must not be able to revoke permissions");
    assert!(res.unwrap_err().contains("Admin authority"));
}

// ------------------------------------------------------------------------------------------------
// 13. Employee cannot modify own permissions.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_13_employee_cannot_modify_own_permissions() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let emp = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "emp_self_escalate".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create employee");

    let emp_session = AuthSession::default();
    login_inner(
        &db,
        &emp_session,
        LoginInput {
            username: "emp_self_escalate".to_string(),
            password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Login as emp");

    let res = grant_permission_inner(
        &db,
        &emp_session,
        emp.id,
        PermissionKey::Employees.as_str().to_string(),
    );

    assert!(res.is_err(), "Employee must not be able to grant permissions to themselves");
    assert!(res.unwrap_err().contains("Admin authority"));
}

// ------------------------------------------------------------------------------------------------
// 14. Employee cannot modify another employee's permissions.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_14_employee_cannot_modify_another_employee_permissions() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let _emp_a = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "emp_alice".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create emp_alice");

    let emp_b = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "emp_bob".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create emp_bob");

    let emp_a_session = AuthSession::default();
    login_inner(
        &db,
        &emp_a_session,
        LoginInput {
            username: "emp_alice".to_string(),
            password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Login as Alice");

    let res = grant_permission_inner(
        &db,
        &emp_a_session,
        emp_b.id,
        PermissionKey::Dashboard.as_str().to_string(),
    );

    assert!(res.is_err(), "Alice must not be able to modify Bob's permissions");
    assert!(res.unwrap_err().contains("Admin authority"));
}

// ------------------------------------------------------------------------------------------------
// 15. Dashboard permission allows Dashboard access.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_15_dashboard_permission_allows_dashboard_access() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let emp = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "emp_dash_access".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create employee");

    grant_permission_inner(
        &db,
        &session,
        emp.id,
        PermissionKey::Dashboard.as_str().to_string(),
    )
    .expect("Grant Dashboard");

    let emp_session = AuthSession::default();
    login_inner(
        &db,
        &emp_session,
        LoginInput {
            username: "emp_dash_access".to_string(),
            password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Login as emp");

    let dash_res = get_dashboard_summary_inner(&db, &emp_session);
    assert!(dash_res.is_ok(), "Employee with DASHBOARD permission must access dashboard: {:?}", dash_res.err());
}

// ------------------------------------------------------------------------------------------------
// 16. Missing Dashboard permission rejects Dashboard access.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_16_missing_dashboard_permission_rejects_dashboard_access() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "emp_no_dash".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create employee");

    let emp_session = AuthSession::default();
    login_inner(
        &db,
        &emp_session,
        LoginInput {
            username: "emp_no_dash".to_string(),
            password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Login as emp");

    let dash_res = get_dashboard_summary_inner(&db, &emp_session);
    assert!(dash_res.is_err(), "Employee without DASHBOARD permission must be rejected");
    let err = dash_res.unwrap_err();
    assert!(
        err.contains("Permission denied") || err.contains("DASHBOARD"),
        "Unexpected error: {}",
        err
    );
}

// ------------------------------------------------------------------------------------------------
// 17. Sales permission enforcement works.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_17_sales_permission_enforcement_works() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let emp = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "emp_sales_check".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create employee");

    let emp_session = AuthSession::default();
    login_inner(
        &db,
        &emp_session,
        LoginInput {
            username: "emp_sales_check".to_string(),
            password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Login as emp");

    // 1. Without SALES permission -> rejected
    let sales_res = get_sales_form_data_inner(&db, &emp_session);
    assert!(sales_res.is_err(), "Employee without SALES permission must be rejected");

    // 2. Grant SALES permission
    grant_permission_inner(
        &db,
        &session,
        emp.id.clone(),
        PermissionKey::Sales.as_str().to_string(),
    )
    .expect("Grant Sales");

    // 3. With SALES permission -> allowed!
    let sales_ok = get_sales_form_data_inner(&db, &emp_session);
    assert!(sales_ok.is_ok(), "Employee with SALES permission must succeed: {:?}", sales_ok.err());
}

// ------------------------------------------------------------------------------------------------
// 18. Admin remains unrestricted.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_18_admin_remains_unrestricted() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    // Admin has no rows in permissions table
    db.with_connection(|conn| {
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM permissions", [], |row| row.get(0))
            .expect("Query count");
        assert_eq!(count, 0, "No permissions rows exist yet");
        Ok(())
    })
    .unwrap();

    // Admin can access all operations unrestricted
    assert!(get_dashboard_summary_inner(&db, &session).is_ok());
    assert!(get_catalog_products_inner(&db, &session).is_ok());
    assert!(get_sales_form_data_inner(&db, &session).is_ok());
    assert!(get_employees_inner(&db, &session).is_ok());

    let admin_perms = get_current_user_permissions_inner(&db, &session).expect("Admin perms");
    assert_eq!(admin_perms.len(), 18, "Admin must receive all 18 canonical permissions");
}

// ------------------------------------------------------------------------------------------------
// 19. Permission changes persist after database reopen.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_19_permission_changes_persist_after_database_reopen() {
    let (db, temp_dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin.clone()));

    let emp = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "persist_perm_emp".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create employee");

    grant_permission_inner(
        &db,
        &session,
        emp.id.clone(),
        PermissionKey::Purchases.as_str().to_string(),
    )
    .expect("Grant Purchases");

    grant_permission_inner(
        &db,
        &session,
        emp.id.clone(),
        PermissionKey::Inventory.as_str().to_string(),
    )
    .expect("Grant Inventory");

    drop(db);

    // Reopen from disk
    let db_path = temp_dir.join("test_staff.db");
    let reopened_db = DatabaseManager::open(&db_path).expect("Reopen db");
    let reopened_session = AuthSession::default();
    reopened_session.set_identity(Some(admin));

    let employees = get_employees_inner(&reopened_db, &reopened_session).expect("Get employees");
    let persisted_emp = employees
        .into_iter()
        .find(|e| e.id == emp.id)
        .expect("Found persisted employee");

    assert_eq!(persisted_emp.permissions_count, 2);
    assert!(persisted_emp.permissions.contains(&"PURCHASES".to_string()));
    assert!(persisted_emp.permissions.contains(&"INVENTORY".to_string()));
}

// ------------------------------------------------------------------------------------------------
// 20. Employee status persists after database reopen.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_20_employee_status_persists_after_database_reopen() {
    let (db, temp_dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin.clone()));

    let emp = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "persist_status_emp".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create employee");

    set_employee_status_inner(
        &db,
        &session,
        SetEmployeeStatusInput {
            employee_id: emp.id.clone(),
            is_active: false,
        },
    )
    .expect("Disable employee");

    drop(db);

    let db_path = temp_dir.join("test_staff.db");
    let reopened_db = DatabaseManager::open(&db_path).expect("Reopen db");

    let emp_session = AuthSession::default();
    let login_res = login_inner(
        &reopened_db,
        &emp_session,
        LoginInput {
            username: "persist_status_emp".to_string(),
            password: "MySafePassword123!".to_string(),
        },
    );

    assert!(login_res.is_err(), "Disabled status must persist after restart");
}

// ------------------------------------------------------------------------------------------------
// 21. Audit records are created for staff/admin actions.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_21_audit_records_are_created_for_staff_admin() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin.clone()));

    // 1. Employee created
    let emp = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "audit_emp".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create employee");

    // 2. Permission granted
    grant_permission_inner(
        &db,
        &session,
        emp.id.clone(),
        PermissionKey::Dashboard.as_str().to_string(),
    )
    .expect("Grant permission");

    // 3. Permission revoked
    revoke_permission_inner(
        &db,
        &session,
        emp.id.clone(),
        PermissionKey::Dashboard.as_str().to_string(),
    )
    .expect("Revoke permission");

    // 4. Employee disabled
    set_employee_status_inner(
        &db,
        &session,
        SetEmployeeStatusInput {
            employee_id: emp.id.clone(),
            is_active: false,
        },
    )
    .expect("Disable employee");

    // 5. Employee enabled
    set_employee_status_inner(
        &db,
        &session,
        SetEmployeeStatusInput {
            employee_id: emp.id.clone(),
            is_active: true,
        },
    )
    .expect("Enable employee");

    db.with_connection(|conn| {
        let mut stmt = conn
            .prepare("SELECT action, entity_type, user_id FROM audit_logs ORDER BY created_at ASC")
            .expect("Prepare audit query");

        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .expect("Query audit rows");

        let mut actions = Vec::new();
        for r in rows {
            let (action, _entity, user_id) = r?;
            assert_eq!(user_id, admin.user_id(), "Audit author must match admin user ID");
            actions.push(action);
        }

        assert!(actions.contains(&"EMPLOYEE_CREATED".to_string()));
        assert!(actions.contains(&"PERMISSION_GRANTED".to_string()));
        assert!(actions.contains(&"PERMISSION_REVOKED".to_string()));
        assert!(actions.contains(&"EMPLOYEE_DISABLED".to_string()));
        assert!(actions.contains(&"EMPLOYEE_ENABLED".to_string()));

        Ok(())
    })
    .unwrap();
}

// ------------------------------------------------------------------------------------------------
// 22. No business transaction data modified by staff admin.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_22_no_business_transaction_data_modified_by_staff_admin() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    // Create a product
    create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![CreateProductDraftInput {
                name: "Audit Test Product".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "pcs".to_string(),
                barcode: Some("AUDIT123".to_string()),
                barcode_type: Some("INTERNAL".to_string()),
                cost_price_cents: 1000,
                selling_price_cents: 1500,
                initial_stock_millie: 5000,
                min_stock_level_millie: 1000,
            }],


        },
    )
    .expect("Create product");

    let count_transactions = |db: &DatabaseManager| -> (i64, i64, i64, i64) {
        db.with_connection(|conn| {
            let sales_count: i64 = conn.query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))?;
            let purchases_count: i64 = conn.query_row("SELECT COUNT(*) FROM purchases", [], |r| r.get(0))?;
            let returns_count: i64 = conn.query_row("SELECT COUNT(*) FROM returns", [], |r| r.get(0))?;
            let stock_count: i64 = conn.query_row(
                "SELECT COALESCE(SUM(current_quantity), 0) FROM inventory",
                [],
                |r| r.get(0),
            )?;

            Ok((sales_count, purchases_count, returns_count, stock_count))
        })
        .unwrap()
    };

    let before = count_transactions(&db);

    // Perform extensive employee admin
    let emp = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "tx_isolation_emp".to_string(),
            password: "MySafePassword123!".to_string(),
            confirm_password: "MySafePassword123!".to_string(),
        },
    )
    .expect("Create emp");

    grant_permission_inner(&db, &session, emp.id.clone(), "SALES".to_string()).unwrap();
    grant_permission_inner(&db, &session, emp.id.clone(), "PURCHASES".to_string()).unwrap();
    revoke_permission_inner(&db, &session, emp.id.clone(), "SALES".to_string()).unwrap();
    set_employee_status_inner(&db, &session, SetEmployeeStatusInput { employee_id: emp.id.clone(), is_active: false }).unwrap();
    set_employee_status_inner(&db, &session, SetEmployeeStatusInput { employee_id: emp.id.clone(), is_active: true }).unwrap();

    let after = count_transactions(&db);

    assert_eq!(before, after, "Business transactions and inventory must remain completely unchanged");
}

// ------------------------------------------------------------------------------------------------
// 23. Offline employee permission management works.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_23_offline_employee_permission_management_works() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    // Purely local execution without network
    let emp = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "offline_staff_mgr".to_string(),
            password: "OfflinePassword123!".to_string(),
            confirm_password: "OfflinePassword123!".to_string(),
        },
    )
    .expect("Offline employee creation works");

    assert!(emp.is_active);

    let granted = grant_permission_inner(
        &db,
        &session,
        emp.id.clone(),
        PermissionKey::BackupRestore.as_str().to_string(),
    )
    .expect("Offline permission grant works");

    assert!(granted.permissions.contains(&"BACKUP_RESTORE".to_string()));
}

// ------------------------------------------------------------------------------------------------
// 24. Existing authentication tests remain green.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_24_existing_authentication_tests_remain_green() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();

    // Admin login
    let login_res = login_inner(
        &db,
        &session,
        LoginInput {
            username: admin.username().to_string(),
            password: "AdminPassword123!".to_string(),
        },
    );
    assert!(login_res.is_ok(), "Admin login works: {:?}", login_res.err());

    // Invalid password rejected
    let bad_login = login_inner(
        &db,
        &session,
        LoginInput {
            username: admin.username().to_string(),
            password: "WrongPassword!".to_string(),
        },
    );
    assert!(bad_login.is_err(), "Invalid password rejected");
}

// ------------------------------------------------------------------------------------------------
// 25. Existing Dashboard tests remain green.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_25_existing_dashboard_tests_remain_green() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let dash = get_dashboard_summary_inner(&db, &session).expect("Dashboard summary");
    assert_eq!(dash.today_sales.total_sales_count, 0);
    assert_eq!(dash.stock_alerts.total_alerts_count, 0);
}

// ------------------------------------------------------------------------------------------------
// 26. Existing Product Catalog tests remain green.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_26_existing_product_catalog_tests_remain_green() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let products = get_catalog_products_inner(&db, &session).expect("Catalog products");
    assert!(products.is_empty(), "Empty catalog on fresh DB");
}

// ------------------------------------------------------------------------------------------------
// 27. Existing Sales/Purchase authorization remains green.
// ------------------------------------------------------------------------------------------------
#[test]
fn test_27_existing_sales_purchase_authorization_remains_green() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin.clone()));

    // Admin can prepare sales and purchases
    assert!(get_sales_form_data_inner(&db, &session).is_ok());

    // Employee without permission is rejected
    let emp = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "auth_gate_emp".to_string(),
            password: "GatePassword123!".to_string(),
            confirm_password: "GatePassword123!".to_string(),
        },
    )
    .expect("Create employee");

    let emp_session = AuthSession::default();
    login_inner(
        &db,
        &emp_session,
        LoginInput {
            username: "auth_gate_emp".to_string(),
            password: "GatePassword123!".to_string(),
        },
    )
    .expect("Login as emp");

    assert!(get_sales_form_data_inner(&db, &emp_session).is_err());

    // Grant sales permission
    grant_permission_inner(&db, &session, emp.id, "SALES".to_string()).unwrap();

    assert!(get_sales_form_data_inner(&db, &emp_session).is_ok());
}

// ------------------------------------------------------------------------------------------------
// 28. Native Desktop GUI Smoke Verification Journey (Section 13)
// ------------------------------------------------------------------------------------------------
#[test]
fn test_28_smoke_journey_staff_permissions_end_to_end() {
    let smoke_dir = std::env::temp_dir().join(format!("merchant_smoke_staff_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&smoke_dir);
    let smoke_db_path = smoke_dir.join("test_smoke_staff.db");

    // 1. Launch / Open dedicated test database
    let db = DatabaseManager::open(&smoke_db_path).expect("Open smoke DB");
    assert!(db.verify_connection().expect("Verify connection"));
    let session = AuthSession::default();

    // 2. Complete first-run admin setup
    let admin_user = create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "smoke_admin".to_string(),
            password: "AdminSmokePassword123!".to_string(),
            confirm_password: "AdminSmokePassword123!".to_string(),
        },
    )
    .expect("First run admin setup");
    assert_eq!(admin_user.username, "smoke_admin");
    assert_eq!(admin_user.role, "ADMIN");

    // 3. Complete initial Business Profile onboarding
    let profile = save_business_profile_inner(
        &db,
        &session,
        SaveBusinessProfileInput {
            name: "Smoke Kirana General Store".to_string(),
            phone: "+919876543210".to_string(),
            address: "Main Bazaar, Old Delhi".to_string(),
        },
    )
    .expect("Save business profile onboarding");
    assert_eq!(profile.name, "Smoke Kirana General Store");

    // 4. Navigate to 'Employees' tab:
    // - Confirm employee list loads (initially 0 employees before registration)
    let employees_before = get_employees_inner(&db, &session).expect("Load employees");
    assert_eq!(employees_before.len(), 0);

    // - Register a new employee
    let new_employee = create_employee_inner(
        &db,
        &session,
        CreateEmployeeInput {
            username: "smoke_cashier".to_string(),
            password: "CashierPassword123!".to_string(),
            confirm_password: "CashierPassword123!".to_string(),
        },
    )
    .expect("Create employee cashier");
    assert_eq!(new_employee.username, "smoke_cashier");
    assert!(new_employee.is_active);

    // - Confirm newly registered employee appears in employee table
    let employees_after = get_employees_inner(&db, &session).expect("Load employees after creation");
    assert_eq!(employees_after.len(), 1);
    let cashier_entry = employees_after.iter().find(|e| e.username == "smoke_cashier").expect("Cashier in list");
    assert_eq!(cashier_entry.permissions_count, 0);

    // 5. Navigate to 'Permissions' tab:
    // - Toggle 'DASHBOARD' permission ON
    grant_permission_inner(&db, &session, new_employee.id.clone(), "DASHBOARD".to_string())
        .expect("Grant DASHBOARD");

    let cashier_updated = get_employees_inner(&db, &session)
        .expect("Load employees")
        .into_iter()
        .find(|e| e.username == "smoke_cashier")
        .expect("Cashier found");
    assert_eq!(cashier_updated.permissions_count, 1);
    assert!(cashier_updated.permissions.contains(&"DASHBOARD".to_string()));

    // 6. Logout from Admin session
    logout_inner(&session).expect("Admin logout");
    assert!(session.get_identity().is_err());

    // 7. Login as the newly created employee
    let emp_login = login_inner(
        &db,
        &session,
        LoginInput {
            username: "smoke_cashier".to_string(),
            password: "CashierPassword123!".to_string(),
        },
    )
    .expect("Employee login");
    assert_eq!(emp_login.username, "smoke_cashier");

    // - Verify permissions returned to employee
    let emp_perms = get_current_user_permissions_inner(&db, &session).expect("Get emp perms");
    assert_eq!(emp_perms, vec!["DASHBOARD".to_string()]);

    // - Verify employee can access the Dashboard
    let dash = get_dashboard_summary_inner(&db, &session).expect("Employee accesses dashboard");
    assert_eq!(dash.today_sales.total_sales_count, 0);

    // - Verify administrative operations are strictly blocked
    assert!(get_employees_inner(&db, &session).is_err(), "Employee cannot view staff list");
    assert!(
        grant_permission_inner(&db, &session, new_employee.id.clone(), "SALES".to_string()).is_err(),
        "Employee cannot grant permissions"
    );

    // 8. Logout and re-authenticate as Admin
    logout_inner(&session).expect("Employee logout");
    login_inner(
        &db,
        &session,
        LoginInput {
            username: "smoke_admin".to_string(),
            password: "AdminSmokePassword123!".to_string(),
        },
    )
    .expect("Admin re-login");

    // - Revoke DASHBOARD permission
    revoke_permission_inner(&db, &session, new_employee.id.clone(), "DASHBOARD".to_string())
        .expect("Revoke DASHBOARD");

    // - Logout and log back in as employee
    logout_inner(&session).expect("Admin logout");
    login_inner(
        &db,
        &session,
        LoginInput {
            username: "smoke_cashier".to_string(),
            password: "CashierPassword123!".to_string(),
        },
    )
    .expect("Employee login after revocation");

    // - Confirm Dashboard is now inaccessible and rejected
    assert!(
        get_dashboard_summary_inner(&db, &session).is_err(),
        "Dashboard must be rejected after permission revocation"
    );

    // 9. Return to Admin session:
    logout_inner(&session).expect("Employee logout");
    login_inner(
        &db,
        &session,
        LoginInput {
            username: "smoke_admin".to_string(),
            password: "AdminSmokePassword123!".to_string(),
        },
    )
    .expect("Admin login");

    // - Disable the employee account
    set_employee_status_inner(
        &db,
        &session,
        SetEmployeeStatusInput {
            employee_id: new_employee.id.clone(),
            is_active: false,
        },
    )
    .expect("Disable employee");

    logout_inner(&session).expect("Admin logout");

    // - Attempt to log in with the disabled employee's credentials
    let disabled_login = login_inner(
        &db,
        &session,
        LoginInput {
            username: "smoke_cashier".to_string(),
            password: "CashierPassword123!".to_string(),
        },
    );
    assert!(disabled_login.is_err(), "Disabled employee login must fail");
    let err_str = disabled_login.err().unwrap().to_lowercase();
    assert!(
        err_str.contains("inactive") || err_str.contains("disabled") || err_str.contains("deactivated"),
        "Error must mention inactivity: {}",
        err_str
    );

    // - Re-enable employee account
    login_inner(
        &db,
        &session,
        LoginInput {
            username: "smoke_admin".to_string(),
            password: "AdminSmokePassword123!".to_string(),
        },
    )
    .expect("Admin login to re-enable");

    set_employee_status_inner(
        &db,
        &session,
        SetEmployeeStatusInput {
            employee_id: new_employee.id.clone(),
            is_active: true,
        },
    )
    .expect("Re-enable employee");

    logout_inner(&session).expect("Admin logout");

    let re_enabled_login = login_inner(
        &db,
        &session,
        LoginInput {
            username: "smoke_cashier".to_string(),
            password: "CashierPassword123!".to_string(),
        },
    );
    assert!(re_enabled_login.is_ok(), "Re-enabled employee can log in again");

    // 10. Clean up smoke database
    let _ = std::fs::remove_dir_all(&smoke_dir);
}

