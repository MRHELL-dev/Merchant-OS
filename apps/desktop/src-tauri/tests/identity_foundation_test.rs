use desktop_lib::auth::AuthService;
use desktop_lib::commands::AuthSession;
use desktop_lib::db::migration::{self, run_identity_migrations, run_migrations};
use desktop_lib::db::DatabaseManager;
use desktop_lib::identity::{
    create_business_inner, create_merchant_account_inner, normalize_mobile_number,
    register_device_inner, AccountStatus, BusinessStatus, BusinessUserRole, BusinessUserStatus,
    CreateBusinessIdentityInput, CreateMerchantAccountInput, DeviceStatus, DeviceType,
    IdentityError, IdentityService, RegisterDeviceInput,
};
use rusqlite::Connection;

/// Helper to set up an in-memory database with baseline migrations and identity foundation schema applied.
fn setup_identity_db() -> Connection {
    let mut conn = Connection::open_in_memory().expect("Failed to open in-memory SQLite DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    run_identity_migrations(&mut conn).expect("Failed to run identity migrations");
    conn
}

/// Helper to seed an existing admin and employee in users table.
fn seed_users(conn: &mut Connection) -> (String, String) {
    let admin = AuthService::create_initial_admin(
        conn,
        "identity_admin",
        "AdminSecret123!",
        "AdminSecret123!",
        "Favorite color?",
        "Blue",
    )
    .expect("Failed to create admin");

    let emp = AuthService::create_employee(conn, &admin, "identity_emp", "EmpSecret123!")
        .expect("Failed to create employee");

    (admin.user_id().to_string(), emp)
}

// ================================================================================================
// 1. MERCHANT ACCOUNT TESTS
// ================================================================================================

#[test]
fn test_01_create_merchant_account_and_stable_id() {
    let conn = setup_identity_db();
    let service = IdentityService::new();

    let account = service
        .create_merchant_account(&conn, None, "+91 98765-43210", None)
        .expect("Should create merchant account");

    assert!(!account.id.is_empty(), "Account ID must not be empty");
    assert!(account.id.starts_with("acct_"), "Account ID should use project convention 'acct_'");
    assert_eq!(account.mobile_number, "+919876543210", "Mobile number must be normalized");
    assert_eq!(account.mobile_verified, false, "mobile_verified must default to false");
    assert_eq!(account.status, AccountStatus::Active, "Default status must be ACTIVE");
    assert!(!account.created_at.is_empty());
    assert_eq!(account.created_at, account.updated_at);

    // Verify retrieval by ID
    let retrieved = service.get_merchant_account(&conn, &account.id).expect("Should find account");
    assert_eq!(retrieved, account);

    // Verify retrieval by normalized mobile
    let retrieved_by_mobile = service
        .get_merchant_account_by_mobile(&conn, "9876543210")
        .expect("Should find account by mobile");
    assert_eq!(retrieved_by_mobile, account);
}

#[test]
fn test_02_mobile_normalization_rules() {
    // Standard Indian 10 digits without prefix -> normalized to +91
    assert_eq!(normalize_mobile_number("9876543210").unwrap(), "+919876543210");
    // Standard with leading 0 -> normalized to +91
    assert_eq!(normalize_mobile_number("09876543210").unwrap(), "+919876543210");
    // Standard with spaces, hyphens, parentheses
    assert_eq!(normalize_mobile_number("+91 (987) 654-3210").unwrap(), "+919876543210");
    // International standard E.164
    assert_eq!(normalize_mobile_number("+1-415-5552671").unwrap(), "+14155552671");
    assert_eq!(normalize_mobile_number("+44 7911 123456").unwrap(), "+447911123456");

    // Invalid mobile numbers rejected
    assert!(normalize_mobile_number("").is_err());
    assert!(normalize_mobile_number("   ").is_err());
    assert!(normalize_mobile_number("12345").is_err(), "Too short");
    assert!(normalize_mobile_number("abcdefghij").is_err(), "Alphabets rejected");
    assert!(normalize_mobile_number("+9198765abcde").is_err(), "Mixed characters rejected");
    assert!(normalize_mobile_number("+12345678901234567").is_err(), "Too long > 15 digits");
}

#[test]
fn test_03_reject_duplicate_normalized_mobile() {
    let conn = setup_identity_db();
    let service = IdentityService::new();

    service
        .create_merchant_account(&conn, None, "+91 98765 00001", None)
        .expect("First account creation should succeed");

    // Attempt creating second account with same mobile formatted differently
    let err = service
        .create_merchant_account(&conn, None, "9876500001", None)
        .expect_err("Duplicate normalized mobile must be rejected");

    match err {
        IdentityError::DuplicateMobileNumber(num) => {
            assert_eq!(num, "+919876500001");
        }
        other => panic!("Expected DuplicateMobileNumber error, got: {:?}", other),
    }
}

#[test]
fn test_04_account_lifecycle_states() {
    let conn = setup_identity_db();
    let service = IdentityService::new();

    let account = service
        .create_merchant_account(&conn, None, "+919876500002", None)
        .expect("Create account");
    assert_eq!(account.status, AccountStatus::Active);

    // Transition ACTIVE -> SUSPENDED
    let suspended = service
        .update_account_status(&conn, None, &account.id, AccountStatus::Suspended)
        .expect("Suspend account");
    assert_eq!(suspended.status, AccountStatus::Suspended);

    // Transition SUSPENDED -> CLOSED
    let closed = service
        .update_account_status(&conn, None, &account.id, AccountStatus::Closed)
        .expect("Close account");
    assert_eq!(closed.status, AccountStatus::Closed);

    // Test enum parsing validation
    assert_eq!(AccountStatus::from_str("ACTIVE").unwrap(), AccountStatus::Active);
    assert_eq!(AccountStatus::from_str("SUSPENDED").unwrap(), AccountStatus::Suspended);
    assert_eq!(AccountStatus::from_str("CLOSED").unwrap(), AccountStatus::Closed);
    assert!(AccountStatus::from_str("DELETED").is_err(), "Account deletion not supported");
    assert!(AccountStatus::from_str("PENDING").is_err(), "Invalid status rejected");
}

// ================================================================================================
// 2. BUSINESS TESTS
// ================================================================================================

#[test]
fn test_05_create_business_belongs_to_merchant_account() {
    let conn = setup_identity_db();
    let service = IdentityService::new();

    let account = service
        .create_merchant_account(&conn, None, "+919876500003", None)
        .expect("Create account");

    let biz1 = service
        .create_business(
            &conn,
            None,
            &account.id,
            "Ramesh Superstore",
            "+919876500003",
            "Shop 1, Connaught Place, New Delhi",
            None,
        )
        .expect("Create business 1");

    assert_eq!(biz1.merchant_account_id, account.id);
    assert_eq!(biz1.name, "Ramesh Superstore");
    assert_eq!(biz1.status, BusinessStatus::Active);
    assert!(biz1.id.starts_with("biz_"));

    // MerchantAccount 1 -> N Business: Create second business under same account
    let biz2 = service
        .create_business(
            &conn,
            None,
            &account.id,
            "Ramesh Grocery Branch 2",
            "+919876500004",
            "Shop 12, Karol Bagh, New Delhi",
            None,
        )
        .expect("Create business 2");

    assert_eq!(biz2.merchant_account_id, account.id);

    let businesses = service
        .list_businesses_for_account(&conn, &account.id)
        .expect("List businesses");
    assert_eq!(businesses.len(), 2, "Account must support multiple businesses");
}

#[test]
fn test_06_business_invalid_merchant_account_rejected_no_orphans() {
    let conn = setup_identity_db();
    let service = IdentityService::new();

    let err = service
        .create_business(
            &conn,
            None,
            "acct_non_existent",
            "Ghost Store",
            "+919876500099",
            "Nowhere",
            None,
        )
        .expect_err("Creating business with non-existent account must be rejected");

    match err {
        IdentityError::MerchantAccountNotFound(id) => {
            assert_eq!(id, "acct_non_existent");
        }
        other => panic!("Expected MerchantAccountNotFound, got: {:?}", other),
    }
}

#[test]
fn test_07_business_status_and_lifecycle() {
    let conn = setup_identity_db();
    let service = IdentityService::new();

    let account = service
        .create_merchant_account(&conn, None, "+919876500005", None)
        .expect("Create account");

    let biz = service
        .create_business(
            &conn,
            None,
            &account.id,
            "Apex Mart",
            "+919876500005",
            "Main Market",
            None,
        )
        .expect("Create business");
    assert_eq!(biz.status, BusinessStatus::Active);

    // Transition to ARCHIVED
    let archived = service
        .update_business_status(&conn, None, &biz.id, BusinessStatus::Archived)
        .expect("Archive business");
    assert_eq!(archived.status, BusinessStatus::Archived);

    // Test validation of invalid status
    assert_eq!(BusinessStatus::from_str("ACTIVE").unwrap(), BusinessStatus::Active);
    assert_eq!(BusinessStatus::from_str("ARCHIVED").unwrap(), BusinessStatus::Archived);
    assert!(BusinessStatus::from_str("DELETED").is_err(), "Deletion not allowed");
    assert!(BusinessStatus::from_str("DISABLED").is_err(), "Invalid status rejected");
}

// ================================================================================================
// 3. BUSINESS USER TESTS
// ================================================================================================

#[test]
fn test_08_create_owner_and_employee_relationships() {
    let mut conn = setup_identity_db();
    let (admin_id, emp_id) = seed_users(&mut conn);
    let service = IdentityService::new();

    let account = service
        .create_merchant_account(&conn, None, "+919876500006", None)
        .expect("Create account");

    let biz = service
        .create_business(
            &conn,
            None,
            &account.id,
            "Heritage Retail",
            "+919876500006",
            "Sector 15, Gurgaon",
            None,
        )
        .expect("Create business");

    // Assign owner
    let owner_rel = service
        .assign_business_user(&conn, None, &biz.id, &admin_id, BusinessUserRole::Owner)
        .expect("Assign owner");
    assert_eq!(owner_rel.role, BusinessUserRole::Owner);
    assert_eq!(owner_rel.status, BusinessUserStatus::Active);
    assert_eq!(owner_rel.business_id, biz.id);
    assert_eq!(owner_rel.user_id, admin_id);

    // Assign employee
    let emp_rel = service
        .assign_business_user(&conn, None, &biz.id, &emp_id, BusinessUserRole::Employee)
        .expect("Assign employee");
    assert_eq!(emp_rel.role, BusinessUserRole::Employee);
    assert_eq!(emp_rel.status, BusinessUserStatus::Active);
    assert_eq!(emp_rel.business_id, biz.id);
    assert_eq!(emp_rel.user_id, emp_id);

    // List users in business
    let users = service.list_business_users(&conn, &biz.id).expect("List users");
    assert_eq!(users.len(), 2);
}

#[test]
fn test_09_business_user_referential_integrity_and_duplicate_rejection() {
    let mut conn = setup_identity_db();
    let (admin_id, _) = seed_users(&mut conn);
    let service = IdentityService::new();

    let account = service
        .create_merchant_account(&conn, None, "+919876500007", None)
        .expect("Create account");

    let biz = service
        .create_business(
            &conn,
            None,
            &account.id,
            "Metro Stores",
            "+919876500007",
            "Metro Station, Delhi",
            None,
        )
        .expect("Create business");

    // 1. Invalid business rejected
    let err_biz = service
        .assign_business_user(&conn, None, "biz_nonexistent", &admin_id, BusinessUserRole::Owner)
        .expect_err("Should reject invalid business");
    match err_biz {
        IdentityError::BusinessNotFound(id) => assert_eq!(id, "biz_nonexistent"),
        other => panic!("Expected BusinessNotFound, got: {:?}", other),
    }

    // 2. Invalid user rejected
    let err_user = service
        .assign_business_user(&conn, None, &biz.id, "usr_ghost", BusinessUserRole::Employee)
        .expect_err("Should reject non-existent user");
    match err_user {
        IdentityError::UserNotFound(id) => assert_eq!(id, "usr_ghost"),
        other => panic!("Expected UserNotFound, got: {:?}", other),
    }

    // 3. Assign user once -> success
    service
        .assign_business_user(&conn, None, &biz.id, &admin_id, BusinessUserRole::Owner)
        .expect("First assignment");

    // 4. Duplicate assignment to same business rejected
    let err_dup = service
        .assign_business_user(&conn, None, &biz.id, &admin_id, BusinessUserRole::Employee)
        .expect_err("Duplicate assignment must be rejected");
    match err_dup {
        IdentityError::DuplicateBusinessUser(_) => {}
        other => panic!("Expected DuplicateBusinessUser, got: {:?}", other),
    }
}

#[test]
fn test_10_business_user_active_disabled_lifecycle() {
    let mut conn = setup_identity_db();
    let (admin_id, _) = seed_users(&mut conn);
    let service = IdentityService::new();

    let account = service
        .create_merchant_account(&conn, None, "+919876500008", None)
        .expect("Create account");

    let biz = service
        .create_business(&conn, None, &account.id, "Plaza Store", "+919876500008", "Plaza", None)
        .expect("Create business");

    service
        .assign_business_user(&conn, None, &biz.id, &admin_id, BusinessUserRole::Owner)
        .expect("Assign owner");

    // Disable business user
    let disabled = service
        .update_business_user_status(&conn, None, &biz.id, &admin_id, BusinessUserStatus::Disabled)
        .expect("Disable user");
    assert_eq!(disabled.status, BusinessUserStatus::Disabled);

    // Re-enable business user
    let active = service
        .update_business_user_status(&conn, None, &biz.id, &admin_id, BusinessUserStatus::Active)
        .expect("Re-enable user");
    assert_eq!(active.status, BusinessUserStatus::Active);

    // Validate enum parsing
    assert_eq!(BusinessUserStatus::from_str("ACTIVE").unwrap(), BusinessUserStatus::Active);
    assert_eq!(BusinessUserStatus::from_str("DISABLED").unwrap(), BusinessUserStatus::Disabled);
    assert!(BusinessUserStatus::from_str("REMOVED").is_err());
}

// ================================================================================================
// 4. DEVICE TESTS
// ================================================================================================

#[test]
fn test_11_create_device_and_merchant_account_ownership() {
    let conn = setup_identity_db();
    let service = IdentityService::new();

    let account = service
        .create_merchant_account(&conn, None, "+919876500009", None)
        .expect("Create account");

    // Register Desktop Device
    let dev1 = service
        .register_device(
            &conn,
            None,
            &account.id,
            DeviceType::Desktop,
            "Cash Counter POS Machine #1",
            None,
        )
        .expect("Register desktop device");

    assert_eq!(dev1.merchant_account_id, account.id);
    assert_eq!(dev1.device_type, DeviceType::Desktop);
    assert_eq!(dev1.status, DeviceStatus::Active);
    assert!(dev1.id.starts_with("dev_"));
    assert_eq!(dev1.registered_at, dev1.last_seen_at);

    // Register Mobile Device under same MerchantAccount
    let dev2 = service
        .register_device(
            &conn,
            None,
            &account.id,
            DeviceType::Mobile,
            "Store Manager Pixel 8",
            None,
        )
        .expect("Register mobile device");

    assert_eq!(dev2.device_type, DeviceType::Mobile);

    // Register Tablet Device
    let dev3 = service
        .register_device(
            &conn,
            None,
            &account.id,
            DeviceType::Tablet,
            "Floor Inventory Tablet",
            None,
        )
        .expect("Register tablet device");

    assert_eq!(dev3.device_type, DeviceType::Tablet);

    // List devices for account
    let devices = service
        .list_devices_for_account(&conn, &account.id)
        .expect("List devices");
    assert_eq!(devices.len(), 3);
}

#[test]
fn test_12_device_invalid_account_rejected_and_unique_id() {
    let conn = setup_identity_db();
    let service = IdentityService::new();

    // 1. Invalid MerchantAccount rejected
    let err_acc = service
        .register_device(
            &conn,
            None,
            "acct_invalid_id",
            DeviceType::Desktop,
            "Orphan Counter",
            None,
        )
        .expect_err("Orphan device must be rejected");

    match err_acc {
        IdentityError::MerchantAccountNotFound(id) => assert_eq!(id, "acct_invalid_id"),
        other => panic!("Expected MerchantAccountNotFound, got: {:?}", other),
    }

    // 2. Duplicate device ID rejected
    let account = service
        .create_merchant_account(&conn, None, "+919876500010", None)
        .expect("Create account");

    service
        .register_device(
            &conn,
            None,
            &account.id,
            DeviceType::Desktop,
            "Counter 1",
            Some("dev_fixed_001"),
        )
        .expect("Register with custom ID");

    let err_dup = service
        .register_device(
            &conn,
            None,
            &account.id,
            DeviceType::Desktop,
            "Counter 2 Duplicate ID",
            Some("dev_fixed_001"),
        )
        .expect_err("Duplicate device ID must be rejected");

    match err_dup {
        IdentityError::DuplicateDeviceId(id) => assert_eq!(id, "dev_fixed_001"),
        other => panic!("Expected DuplicateDeviceId, got: {:?}", other),
    }
}

#[test]
fn test_13_device_status_revoked_and_last_seen() {
    let conn = setup_identity_db();
    let service = IdentityService::new();

    let account = service
        .create_merchant_account(&conn, None, "+919876500011", None)
        .expect("Create account");

    let dev = service
        .register_device(
            &conn,
            None,
            &account.id,
            DeviceType::Mobile,
            "Lost Employee Phone",
            None,
        )
        .expect("Register device");
    assert_eq!(dev.status, DeviceStatus::Active);

    // Revoke device
    let revoked = service
        .update_device_status(&conn, None, &dev.id, DeviceStatus::Revoked)
        .expect("Revoke device");
    assert_eq!(revoked.status, DeviceStatus::Revoked);

    // Update last seen
    let updated = service
        .update_device_last_seen(&conn, &dev.id)
        .expect("Update last seen");
    assert_eq!(updated.id, dev.id);

    // Test enum parsing
    assert_eq!(DeviceType::from_str("DESKTOP").unwrap(), DeviceType::Desktop);
    assert_eq!(DeviceType::from_str("MOBILE").unwrap(), DeviceType::Mobile);
    assert_eq!(DeviceType::from_str("TABLET").unwrap(), DeviceType::Tablet);
    assert!(DeviceType::from_str("SMARTWATCH").is_err());

    assert_eq!(DeviceStatus::from_str("ACTIVE").unwrap(), DeviceStatus::Active);
    assert_eq!(DeviceStatus::from_str("REVOKED").unwrap(), DeviceStatus::Revoked);
    assert!(DeviceStatus::from_str("SUSPENDED").is_err());
}

// ================================================================================================
// 5. RELATIONSHIP & INTEGRITY HIERARCHY
// ================================================================================================

#[test]
fn test_14_complete_identity_hierarchy_and_foreign_keys() {
    let mut conn = setup_identity_db();
    let (admin_id, emp_id) = seed_users(&mut conn);
    let service = IdentityService::new();

    // 1. MerchantAccount
    let account = service
        .create_merchant_account(&conn, Some(&admin_id), "+919876500012", None)
        .expect("Create MerchantAccount");

    // 2. Business
    let biz = service
        .create_business(
            &conn,
            Some(&admin_id),
            &account.id,
            "Sunrise Kirana",
            "+919876500012",
            "Main Road, Jaipur",
            None,
        )
        .expect("Create Business");

    // 3. BusinessUser (Owner and Employee)
    let owner = service
        .assign_business_user(
            &conn,
            Some(&admin_id),
            &biz.id,
            &admin_id,
            BusinessUserRole::Owner,
        )
        .expect("Assign Owner");
    let employee = service
        .assign_business_user(
            &conn,
            Some(&admin_id),
            &biz.id,
            &emp_id,
            BusinessUserRole::Employee,
        )
        .expect("Assign Employee");

    // 4. Devices
    let device1 = service
        .register_device(
            &conn,
            Some(&admin_id),
            &account.id,
            DeviceType::Desktop,
            "Billing Counter PC",
            None,
        )
        .expect("Register Device 1");

    let device2 = service
        .register_device(
            &conn,
            Some(&admin_id),
            &account.id,
            DeviceType::Mobile,
            "Floor Scanner Phone",
            None,
        )
        .expect("Register Device 2");

    // Verify all relationships
    assert_eq!(biz.merchant_account_id, account.id);
    assert_eq!(owner.business_id, biz.id);
    assert_eq!(employee.business_id, biz.id);
    assert_eq!(device1.merchant_account_id, account.id);
    assert_eq!(device2.merchant_account_id, account.id);

    // Verify SQLite foreign key check passes with zero violations
    let fk_check: Vec<String> = conn
        .prepare("PRAGMA foreign_key_check")
        .unwrap()
        .query_map([], |r| {
            let table: String = r.get(0)?;
            let rowid: i64 = r.get(1)?;
            Ok(format!("{}:{}", table, rowid))
        })
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert!(
        fk_check.is_empty(),
        "PRAGMA foreign_key_check must return zero violations across identity hierarchy: {:?}",
        fk_check
    );
}

// ================================================================================================
// 6. AUDIT ARCHITECTURE INTEGRATION
// ================================================================================================

#[test]
fn test_15_audit_logs_record_who_what_when_for_identity_events() {
    let mut conn = setup_identity_db();
    let (admin_id, emp_id) = seed_users(&mut conn);
    let service = IdentityService::new();

    // 1. Create account with actor
    let account = service
        .create_merchant_account(&conn, Some(&admin_id), "+919876500013", None)
        .expect("Create account");

    // 2. Create business with actor
    let biz = service
        .create_business(
            &conn,
            Some(&admin_id),
            &account.id,
            "Audit Tested Store",
            "+919876500013",
            "Delhi",
            None,
        )
        .expect("Create business");

    // 3. Assign user with actor
    let _bu = service
        .assign_business_user(
            &conn,
            Some(&admin_id),
            &biz.id,
            &emp_id,
            BusinessUserRole::Employee,
        )
        .expect("Assign user");

    // 4. Register device with actor
    let dev = service
        .register_device(
            &conn,
            Some(&admin_id),
            &account.id,
            DeviceType::Desktop,
            "Audited POS",
            None,
        )
        .expect("Register device");

    // 5. Update device status with actor
    service
        .update_device_status(&conn, Some(&admin_id), &dev.id, DeviceStatus::Revoked)
        .expect("Revoke device");

    // Verify audit logs in SQLite
    let mut stmt = conn
        .prepare("SELECT user_id, action, entity_type, entity_id, created_at FROM audit_logs WHERE action LIKE '%MERCHANT%' OR action LIKE '%BUSINESS%' OR action LIKE '%DEVICE%' ORDER BY id ASC")
        .unwrap();

    let logs: Vec<(String, String, String, String, String)> = stmt
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
            ))
        })
        .unwrap()
        .map(|r| r.unwrap())
        .collect();

    assert!(
        logs.len() >= 5,
        "Audit logs must record all identity events (expected at least 5, got {})",
        logs.len()
    );

    // Verify WHO: actor is recorded as admin_id
    for (user_id, _, _, _, _) in &logs {
        assert_eq!(user_id, &admin_id, "Audit entry WHO must record authoritative actor");
    }

    // Verify WHAT actions are present
    let actions: Vec<String> = logs.iter().map(|l| l.1.clone()).collect();
    assert!(actions.contains(&"MERCHANT_ACCOUNT_CREATED".to_string()));
    assert!(actions.contains(&"BUSINESS_CREATED".to_string()));
    assert!(actions.contains(&"BUSINESS_USER_ASSIGNED".to_string()));
    assert!(actions.contains(&"DEVICE_REGISTERED".to_string()));
    assert!(actions.contains(&"DEVICE_STATUS_CHANGED".to_string()));

    // Verify WHEN timestamps are present and valid
    for log in &logs {
        assert!(!log.4.is_empty(), "Audit entry WHEN must record timestamp");
    }
}

// ================================================================================================
// 7. MIGRATION COMPATIBILITY & IDEMPOTENCY
// ================================================================================================

#[test]
fn test_16_migration_compatibility_with_existing_v1_database() {
    let mut conn = Connection::open_in_memory().expect("Open in-memory DB");
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();

    // 1. Run V1 & V2 baseline migrations
    run_migrations(&mut conn).expect("V1 baseline migrations must succeed");

    // 2. Insert existing V1 business profile and admin user
    conn.execute(
        "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
         VALUES ('biz_v1_legacy', 'V1 Legacy Kirana Store', '+919876543210', 'Old Bazaar, Delhi', '2026-09-13T10:00:00Z', '2026-09-13T10:00:00Z')",
        [],
    )
    .expect("Insert V1 legacy business");

    conn.execute(
        "INSERT INTO users (id, username, password_hash, role, is_active, created_at, updated_at)
         VALUES ('usr_v1_admin', 'v1_admin', 'hash_admin', 'ADMIN', 1, '2026-09-13T10:00:00Z', '2026-09-13T10:00:00Z')",
        [],
    )
    .expect("Insert V1 legacy user");

    // 3. Apply V3 Identity Foundation migration on top of existing V1 data
    run_identity_migrations(&mut conn).expect("Identity Foundation migration must succeed on existing V1 DB");

    // 4. Verify existing V1 business record is preserved exactly
    let (name, phone, address): (String, String, String) = conn
        .query_row(
            "SELECT name, phone, address FROM businesses WHERE id = 'biz_v1_legacy'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .expect("Legacy business record must be intact");
    assert_eq!(name, "V1 Legacy Kirana Store");
    assert_eq!(phone, "+919876543210");
    assert_eq!(address, "Old Bazaar, Delhi");

    // 5. Verify businesses table now has status column with default ACTIVE
    let status: String = conn
        .query_row(
            "SELECT status FROM businesses WHERE id = 'biz_v1_legacy'",
            [],
            |r| r.get(0),
        )
        .expect("Legacy business must have default status ACTIVE");
    assert_eq!(status, "ACTIVE");

    // 6. Verify new identity tables exist
    let all_tables = migration::get_all_tables(&conn).expect("List tables");
    assert!(all_tables.contains(&"merchant_accounts".to_string()));
    assert!(all_tables.contains(&"devices".to_string()));
    assert!(all_tables.contains(&"business_users".to_string()));

    // 7. Verify migration ledger records V3
    let v3_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM schema_migrations WHERE version = '0002_build01_identity_foundation'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(v3_count, 1, "0002_build01_identity_foundation must be recorded in schema_migrations");

    // 8. Run identity migration a second time -> fully idempotent
    run_identity_migrations(&mut conn).expect("Subsequent identity migration must succeed idempotently");
}

// ================================================================================================
// 8. IPC INNER FUNCTIONS INTEGRATION
// ================================================================================================

#[test]
fn test_17_identity_ipc_commands_end_to_end() {
    let db = DatabaseManager::open_in_memory().expect("Open DB");
    let session = AuthSession::default();

    // 1. Create Merchant Account via IPC inner
    let acct = create_merchant_account_inner(
        &db,
        &session,
        CreateMerchantAccountInput {
            mobile_number: "+91 99887-76655".to_string(),
            account_id: None,
        },
    )
    .expect("create_merchant_account_inner");
    assert_eq!(acct.mobile_number, "+919988776655");

    // 2. Create Business via IPC inner
    let biz = create_business_inner(
        &db,
        &session,
        CreateBusinessIdentityInput {
            merchant_account_id: acct.id.clone(),
            name: "IPC Grocery Mart".to_string(),
            phone: "+919988776655".to_string(),
            address: "Highway Mall, Delhi".to_string(),
            business_id: None,
        },
    )
    .expect("create_business_inner");
    assert_eq!(biz.name, "IPC Grocery Mart");
    assert_eq!(biz.merchant_account_id, acct.id);

    // 3. Register Device via IPC inner
    let dev = register_device_inner(
        &db,
        &session,
        RegisterDeviceInput {
            merchant_account_id: acct.id.clone(),
            device_type: "DESKTOP".to_string(),
            device_name: "Front Desk PC".to_string(),
            device_id: None,
        },
    )
    .expect("register_device_inner");
    assert_eq!(dev.device_name, "Front Desk PC");
    assert_eq!(dev.device_type, DeviceType::Desktop);
}
