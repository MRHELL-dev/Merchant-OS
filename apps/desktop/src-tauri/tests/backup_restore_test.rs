use base64::Engine;
use desktop_lib::auth::{hash_password, AuthService, AuthenticatedIdentity};
use desktop_lib::backup::{
    BackupPackage, BackupService, CURRENT_APP_VERSION, CURRENT_BACKUP_FORMAT_VERSION,
};
use desktop_lib::db::DatabaseManager;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

/// Helper to set up an isolated test database with admin and sample business data.
fn setup_test_db(test_name: &str) -> (DatabaseManager, PathBuf, PathBuf) {
    let temp_dir = std::env::temp_dir().join(format!(
        "mos_test_{}_{}",
        test_name,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    ));
    let _ = fs::create_dir_all(&temp_dir);
    let db_path = temp_dir.join("test_merchant_os.db");
    let backup_dir = temp_dir.join("backups");
    let _ = fs::create_dir_all(&backup_dir);

    let db = DatabaseManager::open(&db_path).expect("Failed to open test file database");

    // Seed admin user, employee, and sample product, category, customer, and supplier
    let now = format!("{:?}", std::time::SystemTime::now());
    let admin_hash = hash_password("admin123").expect("Failed to hash admin password");
    let emp_hash = hash_password("emp123").expect("Failed to hash employee password");

    db.with_connection(|conn| {
        // Admin
        conn.execute(
            "INSERT INTO users (id, username, password_hash, role, is_active, created_at, updated_at)
             VALUES ('user_admin_1', 'admin', ?1, 'ADMIN', 1, ?2, ?2)
             ON CONFLICT(id) DO NOTHING",
            rusqlite::params![admin_hash, now],
        )?;

        // Employee
        conn.execute(
            "INSERT INTO users (id, username, password_hash, role, is_active, created_at, updated_at)
             VALUES ('user_emp_1', 'cashier1', ?1, 'EMPLOYEE', 1, ?2, ?2)
             ON CONFLICT(id) DO NOTHING",
            rusqlite::params![emp_hash, now],
        )?;

        // Business
        conn.execute(
            "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
             VALUES ('biz_default', 'Test Store', '+919876543210', 'Market St', ?1, ?1)
             ON CONFLICT(id) DO NOTHING",
            rusqlite::params![now],
        )?;

        // Category
        conn.execute(
            "INSERT INTO categories (id, name, slug, created_at)
             VALUES ('cat_1', 'Groceries', 'groceries', ?1)
             ON CONFLICT(id) DO NOTHING",
            rusqlite::params![now],
        )?;

        // Product
        conn.execute(
            "INSERT INTO products (id, business_id, name, category_id, unit, product_type, min_stock_level, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
             VALUES ('prod_rice_1', 'biz_default', 'Basmati Rice 1kg', 'cat_1', 'kg', 'PACKAGED', 5000, 10000, 15000, 1, ?1, ?1)
             ON CONFLICT(id) DO NOTHING",
            rusqlite::params![now],
        )?;

        // Inventory
        conn.execute(
            "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at)
             VALUES ('inv_rice_1', 'prod_rice_1', 25000, ?1)
             ON CONFLICT(product_id) DO NOTHING",
            rusqlite::params![now],
        )?;

        // Customer
        conn.execute(
            "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
             VALUES ('cust_1', 'Ramesh Kumar', '9876543210', 'Market Street', 0, 1, ?1, ?1)
             ON CONFLICT(id) DO NOTHING",
            rusqlite::params![now],
        )?;

        // Supplier
        conn.execute(
            "INSERT INTO suppliers (id, name, phone, address, current_outstanding_cents, is_active, created_at, updated_at)
             VALUES ('supp_1', 'Apex Wholesale', '9123456780', 'Grain Market', 0, 1, ?1, ?1)
             ON CONFLICT(id) DO NOTHING",
            rusqlite::params![now],
        )?;

        Ok(())
    })
    .expect("Failed to seed sample test data");

    (db, temp_dir, backup_dir)
}

fn get_admin(db: &DatabaseManager) -> AuthenticatedIdentity {
    db.with_connection(|conn| {
        AuthService::authenticate(conn, "admin", "admin123")
            .map_err(|e| desktop_lib::db::operations::BusinessError::DatabaseError(e.to_string()))
    })
    .expect("Admin authentication failed")
}

fn get_employee(db: &DatabaseManager) -> AuthenticatedIdentity {
    db.with_connection(|conn| {
        AuthService::authenticate(conn, "cashier1", "emp123")
            .map_err(|e| desktop_lib::db::operations::BusinessError::DatabaseError(e.to_string()))
    })
    .expect("Employee authentication failed")
}

// ==============================================================================================
// 1. OFFLINE VERIFICATION (GUARDRAIL 4)
// ==============================================================================================

#[test]
fn test_01_offline_operations_uninterrupted() {
    let (db, _temp_dir, backup_dir) = setup_test_db("offline");
    let admin = get_admin(&db);

    // 1. Core business operations function without any network
    let now = format!("{:?}", std::time::SystemTime::now());
    let sale_res = db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_off_1', 'INV-OFF-01', 'cust_1', 15000, 15000, 0, 'PAID', 'user_admin_1', ?1, ?1)",
            rusqlite::params![now],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('item_off_1', 'sale_off_1', 'prod_rice_1', 1000, 15000, 10000, 15000)",
            [],
        )?;
        conn.execute(
            "UPDATE inventory SET current_quantity = current_quantity - 1000 WHERE product_id = 'prod_rice_1'",
            [],
        )?;
        Ok(())
    });
    assert!(sale_res.is_ok(), "Offline sale must succeed");

    // 2. Manual local backup works completely offline
    let backup_meta = BackupService::create_backup(
        &db,
        &admin,
        "MANUAL",
        Some("Offline backup"),
        Some(&backup_dir),
    )
    .expect("Manual backup must succeed completely offline");
    assert_eq!(backup_meta.backup_type, "MANUAL");
    assert!(backup_meta.total_records > 0);

    // 3. Trigger auto backup with internet = false must skip safely without error or blocking
    let auto_res = BackupService::trigger_auto_backup(&db, &admin, false, Some(&backup_dir))
        .expect("Auto backup skip must not return error");
    assert!(auto_res.is_none(), "Auto backup must be skipped when offline");
}

// ==============================================================================================
// 2. MANUAL BACKUP & LOGICAL STATE PRESERVATION (GUARDRAILS 3 & 5)
// ==============================================================================================

#[test]
fn test_02_manual_backup_creation_and_integrity() {
    let (db, _temp_dir, backup_dir) = setup_test_db("manual_backup");
    let admin = get_admin(&db);

    let backup_meta = BackupService::create_backup(
        &db,
        &admin,
        "MANUAL",
        Some("Initial state"),
        Some(&backup_dir),
    )
    .expect("Failed to create manual backup");

    assert_eq!(
        backup_meta.backup_format_version,
        CURRENT_BACKUP_FORMAT_VERSION
    );
    assert_eq!(backup_meta.app_version, CURRENT_APP_VERSION);
    assert_eq!(backup_meta.business_id, "biz_default");
    assert_eq!(
        backup_meta.checksum_sha256.len(),
        64,
        "SHA-256 must be 64 hex characters"
    );

    // Verify all 27 tables are present in table_counts
    assert_eq!(
        backup_meta.table_counts.len(),
        27,
        "Manifest must cover all 27 schema tables"
    );
    assert!(backup_meta.table_counts.contains_key("notifications"));
    assert!(backup_meta.table_counts.contains_key("products"));
    assert!(backup_meta.table_counts.contains_key("inventory"));
    assert!(backup_meta.table_counts.contains_key("users"));
    assert!(backup_meta.table_counts.contains_key("audit_logs"));

    // Verify file exists on disk
    let file_path = backup_dir.join(&backup_meta.file_name);
    assert!(file_path.exists());

    // Validate backup file
    let report =
        BackupService::validate_backup_file(&file_path).expect("Validation execution failed");
    assert!(report.is_valid, "Fresh manual backup must be 100% valid");
    assert_eq!(report.compatibility_status, "COMPATIBLE");
    assert!(report.integrity_check_passed);
    assert!(report.foreign_key_check_passed);
    assert!(report.schema_tables_passed);
    assert!(report.business_invariants_passed);
}

// ==============================================================================================
// 3. PERSISTENT ID PRESERVATION & LOGICAL EQUALITY (GUARDRAIL 3)
// ==============================================================================================

#[test]
fn test_03_identity_preservation_and_logical_state_equality() {
    let (db, _temp_dir, backup_dir) = setup_test_db("id_preservation");
    let admin = get_admin(&db);

    // 1. Create a manual backup of initial state
    let backup_meta = BackupService::create_backup(&db, &admin, "MANUAL", None, Some(&backup_dir))
        .expect("Backup creation failed");
    let file_path = backup_dir.join(&backup_meta.file_name);

    // 2. Mutate live database state drastically
    let now = format!("{:?}", std::time::SystemTime::now());
    db.with_connection(|conn| {
        // Change product price and name
        conn.execute(
            "UPDATE products SET selling_price_cents = 99999, name = 'Mutated Rice' WHERE id = 'prod_rice_1'",
            [],
        )?;
        // Add new customer
        conn.execute(
            "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
             VALUES ('cust_mutated_2', 'Temp User', '1111111111', 'Nowhere', 50000, 1, ?1, ?1)",
            rusqlite::params![now],
        )?;
        // Decrement inventory
        conn.execute(
            "UPDATE inventory SET current_quantity = 0 WHERE product_id = 'prod_rice_1'",
            [],
        )?;
        Ok(())
    })
    .expect("Mutation failed");

    // Verify live state changed
    let (mutated_price, mutated_name): (i64, String) = db
        .with_connection(|conn| {
            let p = conn.query_row(
                "SELECT selling_price_cents, name FROM products WHERE id = 'prod_rice_1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            Ok(p)
        })
        .unwrap();
    assert_eq!(mutated_price, 99999);
    assert_eq!(mutated_name, "Mutated Rice");

    // 3. Restore the original backup
    let restore_report = BackupService::restore_backup_file(&db, &admin, &file_path)
        .expect("Restore must succeed");
    assert!(restore_report.success);
    assert!(restore_report.verification_passed);
    assert!(!restore_report.rolled_back);

    // 4. Verify LOGICAL-STATE-EXACT RESTORATION (Guardrail 3)
    let (restored_price, restored_name, restored_qty): (i64, String, i64) = db
        .with_connection(|conn| {
            let (p, n): (i64, String) = conn.query_row(
                "SELECT selling_price_cents, name FROM products WHERE id = 'prod_rice_1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let q: i64 = conn.query_row(
                "SELECT current_quantity FROM inventory WHERE product_id = 'prod_rice_1'",
                [],
                |r| r.get(0),
            )?;
            Ok((p, n, q))
        })
        .unwrap();

    // Persistent IDs and business attributes remain unchanged
    assert_eq!(
        restored_price, 15000,
        "Price must be restored to original 15000 cents"
    );
    assert_eq!(
        restored_name, "Basmati Rice 1kg",
        "Name must be restored to original"
    );
    assert_eq!(
        restored_qty, 25000,
        "Inventory must be restored to original 25000 millie-units"
    );

    // Mutated customer must no longer exist
    let mutated_cust_count: i64 = db
        .with_connection(|conn| {
            let c = conn.query_row(
                "SELECT COUNT(*) FROM customers WHERE id = 'cust_mutated_2'",
                [],
                |r| r.get(0),
            )?;
            Ok(c)
        })
        .unwrap();
    assert_eq!(
        mutated_cust_count, 0,
        "Entities created after backup must be purged on restore"
    );
}

// ==============================================================================================
// 4. AUTO BACKUP RETENTION & RETENTION ISOLATION (GUARDRAIL 6 & SECTION 13)
// ==============================================================================================

#[test]
fn test_04_auto_backup_retention_and_manual_isolation() {
    let (db, _temp_dir, backup_dir) = setup_test_db("retention");
    let admin = get_admin(&db);

    // Enable auto-backup
    let _ = BackupService::update_auto_backup_setting(&db, true, &backup_dir);

    // Create 3 manual backups
    let m1 = BackupService::create_backup(
        &db,
        &admin,
        "MANUAL",
        Some("Manual 1"),
        Some(&backup_dir),
    )
    .unwrap();
    let m2 = BackupService::create_backup(
        &db,
        &admin,
        "MANUAL",
        Some("Manual 2"),
        Some(&backup_dir),
    )
    .unwrap();
    let m3 = BackupService::create_backup(
        &db,
        &admin,
        "MANUAL",
        Some("Manual 3"),
        Some(&backup_dir),
    )
    .unwrap();

    // Create 7 automatic backups
    let mut auto_metas = Vec::new();
    for i in 1..=7 {
        thread::sleep(std::time::Duration::from_millis(15));
        let auto_res = BackupService::create_backup(
            &db,
            &admin,
            "AUTO",
            Some(&format!("Auto {}", i)),
            Some(&backup_dir),
        )
        .unwrap();
        let _ = BackupService::apply_auto_retention(&backup_dir, 7);
        auto_metas.push(auto_res);
    }

    let initial_backups = BackupService::list_backups(&backup_dir).unwrap();
    let auto_count_initial = initial_backups
        .iter()
        .filter(|b| b.backup_type == "AUTO")
        .count();
    let manual_count_initial = initial_backups
        .iter()
        .filter(|b| b.backup_type == "MANUAL")
        .count();
    assert_eq!(auto_count_initial, 7, "Must have exactly 7 auto backups");
    assert_eq!(manual_count_initial, 3, "Must have exactly 3 manual backups");

    // Now create the 8th automatic backup
    thread::sleep(std::time::Duration::from_millis(15));
    let auto_8 = BackupService::create_backup(
        &db,
        &admin,
        "AUTO",
        Some("Auto 8"),
        Some(&backup_dir),
    )
    .unwrap();
    let removed_oldest = BackupService::apply_auto_retention(&backup_dir, 7).unwrap();

    assert!(
        removed_oldest.is_some(),
        "Oldest auto backup must be deleted when 8th is created"
    );
    assert_eq!(
        removed_oldest.unwrap(),
        auto_metas[0].file_name,
        "The 1st auto backup must have been deleted"
    );

    // Verify retention counts
    let final_backups = BackupService::list_backups(&backup_dir).unwrap();
    let auto_count_final = final_backups
        .iter()
        .filter(|b| b.backup_type == "AUTO")
        .count();
    let manual_count_final = final_backups
        .iter()
        .filter(|b| b.backup_type == "MANUAL")
        .count();

    assert_eq!(auto_count_final, 7, "Exactly 7 newest auto backups must remain");
    assert_eq!(
        manual_count_final, 3,
        "Manual backups must NOT be touched by auto retention"
    );

    // Verify all 3 manual backup files still exist on disk
    assert!(
        backup_dir.join(&m1.file_name).exists(),
        "Manual backup 1 must still exist"
    );
    assert!(
        backup_dir.join(&m2.file_name).exists(),
        "Manual backup 2 must still exist"
    );
    assert!(
        backup_dir.join(&m3.file_name).exists(),
        "Manual backup 3 must still exist"
    );
    assert!(
        backup_dir.join(&auto_8.file_name).exists(),
        "Auto backup 8 must exist"
    );
}

// ==============================================================================================
// 5. RESTORE ROLLBACK SAFETY ON VERIFICATION FAILURE (GUARDRAIL 1)
// ==============================================================================================

#[test]
fn test_05_restore_failure_preserves_original_state() {
    let (db, _temp_dir, backup_dir) = setup_test_db("rollback_safety");
    let admin = get_admin(&db);

    // Verify original product price
    let original_price: i64 = db
        .with_connection(|conn| {
            let p = conn.query_row(
                "SELECT selling_price_cents FROM products WHERE id = 'prod_rice_1'",
                [],
                |r| r.get(0),
            )?;
            Ok(p)
        })
        .unwrap();
    assert_eq!(original_price, 15000);

    // Create a corrupted backup package:
    // Package JSON with valid format, valid base64, but modified manifest checksum to simulate tampering
    let backup_meta = BackupService::create_backup(&db, &admin, "MANUAL", None, Some(&backup_dir))
        .unwrap();
    let valid_path = backup_dir.join(&backup_meta.file_name);
    let valid_content = fs::read_to_string(&valid_path).unwrap();
    let mut package: BackupPackage = serde_json::from_str(&valid_content).unwrap();

    // Tamper with checksum
    package.manifest.checksum_sha256 =
        "0000000000000000000000000000000000000000000000000000000000000000".to_string();
    let tampered_path = backup_dir.join("tampered_backup.mosbackup");
    fs::write(
        &tampered_path,
        serde_json::to_string_pretty(&package).unwrap(),
    )
    .unwrap();

    // Attempt restore of tampered backup
    let restore_err = BackupService::restore_backup_file(&db, &admin, &tampered_path);
    assert!(
        restore_err.is_err(),
        "Restore of tampered backup must be rejected"
    );

    // Verify live database was NEVER modified
    let current_price: i64 = db
        .with_connection(|conn| {
            let p = conn.query_row(
                "SELECT selling_price_cents FROM products WHERE id = 'prod_rice_1'",
                [],
                |r| r.get(0),
            )?;
            Ok(p)
        })
        .unwrap();
    assert_eq!(
        current_price, original_price,
        "Original live database must remain 100% intact"
    );
}

// ==============================================================================================
// 6. SNAPSHOT CONCURRENCY TEST (GUARDRAIL 2)
// ==============================================================================================

#[test]
fn test_06_snapshot_concurrency_safe_under_writes() {
    let (db, _temp_dir, backup_dir) = setup_test_db("concurrency");
    let db_arc = Arc::new(db);
    let admin = get_admin(&db_arc);

    // Spawn background thread performing rapid business writes
    let db_clone = Arc::clone(&db_arc);
    let stop_handle = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop_handle);

    let writer_thread = thread::spawn(move || {
        let mut counter = 0;
        while !stop_clone.load(std::sync::atomic::Ordering::Relaxed) {
            counter += 1;
            let now = format!("{:?}", std::time::SystemTime::now());
            let _ = db_clone.with_connection(|conn| {
                let tx = conn.transaction()?;
                tx.execute(
                    "UPDATE inventory SET current_quantity = current_quantity + 1 WHERE product_id = 'prod_rice_1'",
                    [],
                )?;
                tx.execute(
                    "INSERT INTO stock_movements (id, product_id, movement_type, quantity_change, quantity_before, quantity_after, reference_type, reference_id, created_at)
                     VALUES (?1, 'prod_rice_1', 'CORRECTION', 1, 25000, 25001, 'STOCK_CORRECTIONS', 'ref_test', ?2)",
                    rusqlite::params![format!("mov_conc_{}", counter), now],
                )?;
                tx.commit()?;
                Ok(())
            });
            thread::sleep(std::time::Duration::from_millis(2));
        }
    });

    // Create backup while concurrent writes are active
    thread::sleep(std::time::Duration::from_millis(10));
    let backup_meta = BackupService::create_backup(
        &db_arc,
        &admin,
        "MANUAL",
        Some("Concurrent write snapshot"),
        Some(&backup_dir),
    )
    .expect("Backup creation must succeed during concurrent operations");

    // Stop writer thread
    stop_handle.store(true, std::sync::atomic::Ordering::Relaxed);
    writer_thread.join().expect("Writer thread failed");

    // Verify the snapshot created under concurrency is 100% valid and consistent
    let backup_file = backup_dir.join(&backup_meta.file_name);
    let report =
        BackupService::validate_backup_file(&backup_file).expect("Validation must succeed");

    assert!(
        report.is_valid,
        "Snapshot taken during concurrent writes must be 100% valid"
    );
    assert!(
        report.integrity_check_passed,
        "PRAGMA integrity_check must pass"
    );
    assert!(
        report.foreign_key_check_passed,
        "PRAGMA foreign_key_check must pass (no dangling relations)"
    );
    assert_eq!(report.compatibility_status, "COMPATIBLE");

    // Verify coherent committed state: snapshot must never contain a partial transaction
    let snap_content = fs::read_to_string(&backup_file).unwrap();
    let pkg: BackupPackage = serde_json::from_str(&snap_content).unwrap();
    let raw_bytes = base64::engine::general_purpose::STANDARD
        .decode(&pkg.sqlite_snapshot_base64)
        .unwrap();
    let temp_snap_path = _temp_dir.join("verify_snap.db");
    fs::write(&temp_snap_path, &raw_bytes).unwrap();
    let snap_conn = rusqlite::Connection::open(&temp_snap_path).unwrap();

    let snap_inventory_qty: i64 = snap_conn
        .query_row(
            "SELECT current_quantity FROM inventory WHERE product_id = 'prod_rice_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let snap_movements_count: i64 = snap_conn
        .query_row(
            "SELECT COUNT(*) FROM stock_movements WHERE product_id = 'prod_rice_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();

    // Baseline was 25000. Each transaction atomically adds 1 to inventory and 1 row to stock_movements.
    // If a transaction was partially completed, snap_inventory_qty != 25000 + snap_movements_count.
    assert_eq!(
        snap_inventory_qty,
        25000 + snap_movements_count,
        "Snapshot must represent one coherent committed state: inventory ({}) must match baseline + movements ({})",
        snap_inventory_qty,
        25000 + snap_movements_count
    );
}

// ==============================================================================================
// 7. AUTHORIZATION ENFORCEMENT (SECTION 11)
// ==============================================================================================

#[test]
fn test_07_authorization_admin_allowed_employee_denied() {
    let (db, _temp_dir, backup_dir) = setup_test_db("auth");
    let admin = get_admin(&db);
    let employee = get_employee(&db);

    // 1. Admin creates a valid backup
    let backup_meta =
        BackupService::create_backup(&db, &admin, "MANUAL", None, Some(&backup_dir)).unwrap();
    let backup_path = backup_dir.join(&backup_meta.file_name);

    // 2. Employee without BACKUP_RESTORE permission cannot create manual backup
    let emp_backup_res =
        BackupService::create_backup(&db, &employee, "MANUAL", None, Some(&backup_dir));
    assert!(
        emp_backup_res.is_err(),
        "Unauthorized employee must be denied backup creation"
    );

    // 3. Employee attempts restore: MUST BE STRICTLY REJECTED
    let emp_restore_res = BackupService::restore_backup_file(&db, &employee, &backup_path);
    assert!(
        emp_restore_res.is_err(),
        "Unauthorized employee must be strictly denied restore"
    );

    // 4. Admin performs restore: MUST BE ALLOWED
    let admin_restore_res = BackupService::restore_backup_file(&db, &admin, &backup_path);
    assert!(
        admin_restore_res.is_ok(),
        "Admin must be authorized to restore"
    );
}

// ==============================================================================================
// 8. AUDIT LOG INTEGRITY (SECTION 12)
// ==============================================================================================

#[test]
fn test_08_audit_log_records_events() {
    let (db, _temp_dir, backup_dir) = setup_test_db("audit");
    let admin = get_admin(&db);

    // 1. Create manual backup
    let meta =
        BackupService::create_backup(&db, &admin, "MANUAL", None, Some(&backup_dir)).unwrap();
    let backup_path = backup_dir.join(&meta.file_name);

    // Verify BACKUP_MANUAL_CREATE was logged
    let backup_audit_count: i64 = db
        .with_connection(|conn| {
            let c = conn.query_row(
                "SELECT COUNT(*) FROM audit_logs WHERE action = 'BACKUP_MANUAL_CREATE' AND entity_type = 'BACKUP'",
                [],
                |r| r.get(0),
            )?;
            Ok(c)
        })
        .unwrap();
    assert!(
        backup_audit_count > 0,
        "BACKUP_MANUAL_CREATE must be recorded in audit_logs"
    );

    // 2. Perform restore
    let _ = BackupService::restore_backup_file(&db, &admin, &backup_path).unwrap();

    // Verify RESTORE_ATTEMPT and RESTORE_SUCCESS were logged
    let (attempt_count, success_count): (i64, i64) = db
        .with_connection(|conn| {
            let att: i64 = conn.query_row(
                "SELECT COUNT(*) FROM audit_logs WHERE action = 'RESTORE_ATTEMPT' AND entity_type = 'BACKUP'",
                [],
                |r| r.get(0),
            )?;
            let succ: i64 = conn.query_row(
                "SELECT COUNT(*) FROM audit_logs WHERE action = 'RESTORE_SUCCESS' AND entity_type = 'BACKUP'",
                [],
                |r| r.get(0),
            )?;
            Ok((att, succ))
        })
        .unwrap();

    assert!(
        attempt_count > 0,
        "RESTORE_ATTEMPT must be recorded in audit_logs"
    );
    assert!(
        success_count > 0,
        "RESTORE_SUCCESS must be recorded in audit_logs"
    );
}

// ==============================================================================================
// 9. FAILED-RESTORE POST-SWITCH ROLLBACK SAFETY (GUARDRAIL 1)
// ==============================================================================================

#[test]
fn test_09_failed_restore_post_switch_rollback_preserves_original_state() {
    let (db, temp_dir, _backup_dir) = setup_test_db("post_switch_rollback");

    // 1. Establish initial business state with distinct transactions, stock, and ledgers
    let now = format!("{:?}", std::time::SystemTime::now());
    db.with_connection(|conn| {
        // Create an initial sale transaction
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_orig_1', 'INV-ORIG-01', 'cust_1', 15000, 12500, 2500, 'PARTIAL', 'user_admin_1', ?1, ?1)",
            rusqlite::params![now],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('item_orig_1', 'sale_orig_1', 'prod_rice_1', 1000, 15000, 10000, 15000)",
            [],
        )?;
        // Deduct inventory (25000 - 1000 = 24000)
        conn.execute(
            "UPDATE inventory SET current_quantity = 24000 WHERE product_id = 'prod_rice_1'",
            [],
        )?;
        // Customer credit ledger updated to 2500 cents
        conn.execute(
            "UPDATE customers SET current_credit_cents = 2500 WHERE id = 'cust_1'",
            [],
        )?;
        // Supplier ledger remains 0
        conn.execute(
            "UPDATE suppliers SET current_outstanding_cents = 0 WHERE id = 'supp_1'",
            [],
        )?;
        Ok(())
    })
    .expect("Initial transaction seeding failed");

    // Capture baseline values before restore attempt
    let (orig_stock, orig_credit, orig_supplier_debt, orig_sale_count) = db
        .with_connection(|conn| {
            let stock: i64 = conn.query_row(
                "SELECT current_quantity FROM inventory WHERE product_id = 'prod_rice_1'",
                [],
                |r| r.get(0),
            )?;
            let credit: i64 = conn.query_row(
                "SELECT current_credit_cents FROM customers WHERE id = 'cust_1'",
                [],
                |r| r.get(0),
            )?;
            let supp_debt: i64 = conn.query_row(
                "SELECT current_outstanding_cents FROM suppliers WHERE id = 'supp_1'",
                [],
                |r| r.get(0),
            )?;
            let sale_cnt: i64 = conn.query_row(
                "SELECT COUNT(*) FROM sales WHERE id = 'sale_orig_1'",
                [],
                |r| r.get(0),
            )?;
            Ok((stock, credit, supp_debt, sale_cnt))
        })
        .unwrap();

    assert_eq!(orig_stock, 24000);
    assert_eq!(orig_credit, 2500);
    assert_eq!(orig_supplier_debt, 0);
    assert_eq!(orig_sale_count, 1);

    // 2. Construct a candidate database that switches into the live database but intentionally fails
    // post-switch verification (e.g., foreign key violations and deactivated admin users).
    let candidate_path = temp_dir.join("candidate_violates_post_switch.db");
    {
        // Snapshot the current database as the base candidate
        db.create_consistent_snapshot(&candidate_path)
            .expect("Failed to snapshot base candidate");
        let cand_conn =
            rusqlite::Connection::open(&candidate_path).expect("Failed to open candidate db");
        // Disable foreign keys temporarily in candidate connection to inject foreign key violation
        cand_conn
            .execute_batch(
                "PRAGMA foreign_keys = OFF;
                 INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
                 VALUES ('item_fk_violation', 'non_existent_sale_999', 'prod_rice_1', 1000, 15000, 10000, 15000);
                 UPDATE users SET is_active = 0 WHERE role = 'ADMIN';",
            )
            .expect("Failed to inject post-switch verification failures");
    }

    // 3. Directly trigger restore_from_snapshot_file to execute the page switch and verify post-switch rollback
    let restore_result = db.restore_from_snapshot_file(&candidate_path);

    // VERIFICATION CHECK 1: Restore must fail
    assert!(
        restore_result.is_err(),
        "Restore must fail when post-switch verification fails"
    );
    let err_string = restore_result.err().unwrap().to_string();
    assert!(
        err_string.contains("Post-switch verification failed")
            || err_string.contains("Original database successfully recovered"),
        "Error message must indicate post-switch verification failure and rollback: {}",
        err_string
    );

    // VERIFICATION CHECK 2: Original database remains intact
    // VERIFICATION CHECK 3: Original persistent IDs remain intact
    let (rice_exists, cust_exists, supp_exists, user_exists) = db
        .with_connection(|conn| {
            let r: i64 = conn.query_row(
                "SELECT COUNT(*) FROM products WHERE id = 'prod_rice_1'",
                [],
                |r| r.get(0),
            )?;
            let c: i64 = conn.query_row(
                "SELECT COUNT(*) FROM customers WHERE id = 'cust_1'",
                [],
                |r| r.get(0),
            )?;
            let s: i64 = conn.query_row(
                "SELECT COUNT(*) FROM suppliers WHERE id = 'supp_1'",
                [],
                |r| r.get(0),
            )?;
            let u: i64 = conn.query_row(
                "SELECT COUNT(*) FROM users WHERE id = 'user_admin_1'",
                [],
                |r| r.get(0),
            )?;
            Ok((r, c, s, u))
        })
        .unwrap();
    assert_eq!(
        rice_exists, 1,
        "Original product persistent ID 'prod_rice_1' must remain intact"
    );
    assert_eq!(
        cust_exists, 1,
        "Original customer persistent ID 'cust_1' must remain intact"
    );
    assert_eq!(
        supp_exists, 1,
        "Original supplier persistent ID 'supp_1' must remain intact"
    );
    assert_eq!(
        user_exists, 1,
        "Original user persistent ID 'user_admin_1' must remain intact"
    );

    // VERIFICATION CHECK 4: Original stock remains intact
    let post_rollback_stock: i64 = db
        .with_connection(|conn| {
            let q: i64 = conn.query_row(
                "SELECT current_quantity FROM inventory WHERE product_id = 'prod_rice_1'",
                [],
                |r| r.get(0),
            )?;
            Ok(q)
        })
        .unwrap();
    assert_eq!(
        post_rollback_stock, 24000,
        "Original stock quantity must be exactly preserved at 24000"
    );

    // VERIFICATION CHECK 5: Original ledgers remain intact
    let (post_rollback_credit, post_rollback_debt): (i64, i64) = db
        .with_connection(|conn| {
            let c = conn.query_row(
                "SELECT current_credit_cents FROM customers WHERE id = 'cust_1'",
                [],
                |r| r.get(0),
            )?;
            let d = conn.query_row(
                "SELECT current_outstanding_cents FROM suppliers WHERE id = 'supp_1'",
                [],
                |r| r.get(0),
            )?;
            Ok((c, d))
        })
        .unwrap();
    assert_eq!(
        post_rollback_credit, 2500,
        "Original customer credit ledger must remain 2500"
    );
    assert_eq!(
        post_rollback_debt, 0,
        "Original supplier outstanding ledger must remain 0"
    );

    // VERIFICATION CHECK 6: Original transactions remain intact
    let (post_rollback_sales, fk_item_count): (i64, i64) = db
        .with_connection(|conn| {
            let s = conn.query_row(
                "SELECT COUNT(*) FROM sales WHERE id = 'sale_orig_1'",
                [],
                |r| r.get(0),
            )?;
            let fk = conn.query_row(
                "SELECT COUNT(*) FROM sale_items WHERE id = 'item_fk_violation'",
                [],
                |r| r.get(0),
            )?;
            Ok((s, fk))
        })
        .unwrap();
    assert_eq!(
        post_rollback_sales, 1,
        "Original sale transaction 'sale_orig_1' must remain intact"
    );
    assert_eq!(
        fk_item_count, 0,
        "Candidate violating row must NOT exist in the rolled-back database"
    );

    // VERIFICATION CHECK 7: Original database can still be opened and queried successfully
    let db_reopened = DatabaseManager::open(db.db_path().unwrap())
        .expect("Original database must open successfully after rollback");
    let active_admin_count: i64 = db_reopened
        .with_connection(|conn| {
            let c: i64 = conn.query_row(
                "SELECT COUNT(*) FROM users WHERE role = 'ADMIN' AND is_active = 1",
                [],
                |r| r.get(0),
            )?;
            Ok(c)
        })
        .unwrap();
    assert!(
        active_admin_count >= 1,
        "Reopened database must contain the original active admin user"
    );
}

// ==============================================================================================
// 10. CANCELLATION ZERO DATABASE CHANGES (SECTION 13 & GUARDRAILS)
// ==============================================================================================

#[test]
fn test_10_restore_cancellation_preserves_zero_database_changes() {
    let (db, _temp_dir, backup_dir) = setup_test_db("cancellation");
    let admin = get_admin(&db);

    // 1. Create a backup
    let backup_meta =
        BackupService::create_backup(&db, &admin, "MANUAL", None, Some(&backup_dir)).unwrap();
    let backup_file = backup_dir.join(&backup_meta.file_name);

    // 2. Capture baseline before user inspection / preparation
    let baseline_audit_count: i64 = db
        .with_connection(|conn| {
            let c: i64 = conn.query_row("SELECT COUNT(*) FROM audit_logs", [], |r| r.get(0))?;
            Ok(c)
        })
        .unwrap();

    // 3. User inspects and runs pre-flight validation (same as handleOpenRestoreModal in UI)
    let val_report = BackupService::validate_backup_file(&backup_file).unwrap();
    assert!(val_report.is_valid);

    // 4. User cancels the modal: no restore command is invoked
    // Verify that the live database had ZERO mutations, zero page replacements, and zero state alterations
    let (stock, audit_count): (i64, i64) = db
        .with_connection(|conn| {
            let s = conn.query_row(
                "SELECT current_quantity FROM inventory WHERE product_id = 'prod_rice_1'",
                [],
                |r| r.get(0),
            )?;
            let a = conn.query_row("SELECT COUNT(*) FROM audit_logs", [], |r| r.get(0))?;
            Ok((s, a))
        })
        .unwrap();

    assert_eq!(
        stock, 25000,
        "Live stock must be completely unaffected by cancelled restore flow"
    );
    assert_eq!(
        audit_count, baseline_audit_count,
        "No audit logs or DB records should be created on cancel"
    );
}

// ==============================================================================================
// PHASE 7.9: WAL, VALIDATION, PORTABILITY, SESSION INVALIDATION, AUTO-BACKUP & RECONCILIATION
// ==============================================================================================

#[test]
fn test_11_wal_committed_transactions_preserved_and_iso_timestamps() {
    let (db, _temp_dir, backup_dir) = setup_test_db("wal_iso");
    let admin = get_admin(&db);

    // Commit multiple WAL transactions without manually checkpointing
    let today = desktop_lib::db::time::now_utc_iso()[..10].to_string();
    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_wal_1', 'INV-WAL-01', 'cust_1', 30000, 30000, 0, 'PAID', 'user_admin_1', ?1, ?2)",
            rusqlite::params![today, desktop_lib::db::time::now_utc_iso()],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_wal_1', 'sale_wal_1', 'prod_rice_1', 2000, 15000, 10000, 30000)",
            [],
        )?;
        conn.execute(
            "UPDATE inventory SET current_quantity = 23000 WHERE product_id = 'prod_rice_1'",
            [],
        )?;
        Ok(())
    })
    .expect("WAL write failed");

    let meta = BackupService::create_backup(&db, &admin, "MANUAL", Some("WAL check"), Some(&backup_dir))
        .expect("Backup with active WAL failed");

    // Verify canonical ISO-8601 UTC timestamp (fixes 'Invalid Date' in frontend)
    assert!(
        meta.created_at.ends_with('Z') && meta.created_at.contains('T'),
        "created_at must be ISO-8601 UTC, got: {}",
        meta.created_at
    );

    // Also drop a synthetic backup carrying legacy Windows SystemTime debug string and confirm list_backups normalizes it
    let backup_path = backup_dir.join(&meta.file_name);
    let mut pkg: BackupPackage =
        serde_json::from_str(&fs::read_to_string(&backup_path).unwrap()).unwrap();
    pkg.manifest.created_at = "SystemTime { intervals: 134344353312922832 }".to_string();
    let legacy_ts_path = backup_dir.join("backup_manual_legacy_ts_1.mosbackup");
    fs::write(&legacy_ts_path, serde_json::to_string_pretty(&pkg).unwrap()).unwrap();

    let listed = BackupService::list_backups(&backup_dir).unwrap();
    let legacy_entry = listed
        .iter()
        .find(|b| b.file_name == "backup_manual_legacy_ts_1.mosbackup")
        .expect("Legacy timestamp backup must still list");
    assert!(
        legacy_entry.created_at.ends_with('Z') && legacy_entry.created_at.contains('T'),
        "Legacy SystemTime debug string must normalize to ISO-8601, got: {}",
        legacy_entry.created_at
    );

    // Restore WAL backup into fresh DB and confirm committed WAL rows survived
    let (db2, _temp_dir2, _) = setup_test_db("wal_iso_target");
    let admin2 = get_admin(&db2);
    BackupService::restore_backup_file(&db2, &admin2, &backup_path)
        .expect("Restore of WAL backup failed");

    let (sale_cnt, stock_qty): (i64, i64) = db2
        .with_connection(|conn| {
            let s: i64 = conn.query_row(
                "SELECT COUNT(*) FROM sales WHERE id = 'sale_wal_1'",
                [],
                |r| r.get(0),
            )?;
            let q: i64 = conn.query_row(
                "SELECT current_quantity FROM inventory WHERE product_id = 'prod_rice_1'",
                [],
                |r| r.get(0),
            )?;
            Ok((s, q))
        })
        .unwrap();
    assert_eq!(sale_cnt, 1, "Committed WAL sale must be preserved in backup");
    assert_eq!(stock_qty, 23000, "Committed WAL inventory deduction must be preserved");
}

#[test]
fn test_12_reject_empty_truncated_unrelated_and_future_schema_backups() {
    let (db, temp_dir, backup_dir) = setup_test_db("reject_invalid");
    let admin = get_admin(&db);
    let scratch_dir = temp_dir.join("scratch");
    let _ = fs::create_dir_all(&scratch_dir);

    let make_pkg_with_bytes = |bytes: &[u8], fmt_ver: u32| -> String {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(bytes);
        let pkg = BackupPackage {
            manifest: desktop_lib::backup::BackupManifest {
                backup_format_version: fmt_ver,
                app_version: CURRENT_APP_VERSION.to_string(),
                created_at: desktop_lib::db::time::now_utc_iso(),
                backup_type: "MANUAL".to_string(),
                business_id: "biz_default".to_string(),
                business_name: "Test Store".to_string(),
                checksum_sha256: hex::encode(h.finalize()),
                table_counts: std::collections::HashMap::new(),
                total_records: 0,
                payload_size_bytes: bytes.len(),
                note: None,
            },
            sqlite_snapshot_base64: base64::engine::general_purpose::STANDARD.encode(bytes),
        };
        serde_json::to_string_pretty(&pkg).unwrap()
    };

    // 1. Empty file
    let empty_path = backup_dir.join("empty.mosbackup");
    fs::write(&empty_path, "").unwrap();
    let r = BackupService::validate_backup_file_in_scratch(&empty_path, Some(&scratch_dir)).unwrap();
    assert!(!r.is_valid && r.compatibility_status == "CORRUPTED");

    // 2. Truncated JSON
    let trunc_path = backup_dir.join("truncated.mosbackup");
    fs::write(&trunc_path, "{\"manifest\":{\"backupFormatVersion\":1").unwrap();
    let r = BackupService::validate_backup_file_in_scratch(&trunc_path, Some(&scratch_dir)).unwrap();
    assert!(!r.is_valid && r.compatibility_status == "CORRUPTED");

    // 3. Non-SQLite payload with matching checksum
    let fake_path = backup_dir.join("non_sqlite.mosbackup");
    fs::write(&fake_path, make_pkg_with_bytes(b"not a real sqlite db!", 1)).unwrap();
    let r = BackupService::validate_backup_file_in_scratch(&fake_path, Some(&scratch_dir)).unwrap();
    assert!(!r.is_valid && r.compatibility_status == "CORRUPTED");

    // 4. Unrelated valid SQLite database (missing core tables)
    let unrelated_db = temp_dir.join("unrelated.db");
    {
        let c = rusqlite::Connection::open(&unrelated_db).unwrap();
        c.execute("CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT)", []).unwrap();
    }
    let unrelated_path = backup_dir.join("unrelated.mosbackup");
    fs::write(&unrelated_path, make_pkg_with_bytes(&fs::read(&unrelated_db).unwrap(), 1)).unwrap();
    let r = BackupService::validate_backup_file_in_scratch(&unrelated_path, Some(&scratch_dir)).unwrap();
    assert!(!r.is_valid && !r.schema_tables_passed);

    // 5. Unsupported format version 0 and future version 99
    let base_meta = BackupService::create_backup(&db, &admin, "MANUAL", None, Some(&backup_dir)).unwrap();
    let base_json = fs::read_to_string(backup_dir.join(&base_meta.file_name)).unwrap();
    let base_pkg: BackupPackage = serde_json::from_str(&base_json).unwrap();
    let base_bytes = base64::engine::general_purpose::STANDARD
        .decode(&base_pkg.sqlite_snapshot_base64)
        .unwrap();

    let v0_path = backup_dir.join("v0.mosbackup");
    fs::write(&v0_path, make_pkg_with_bytes(&base_bytes, 0)).unwrap();
    let r0 = BackupService::validate_backup_file_in_scratch(&v0_path, Some(&scratch_dir)).unwrap();
    assert!(!r0.is_valid && r0.compatibility_status == "INCOMPATIBLE");

    let v99_path = backup_dir.join("v99.mosbackup");
    fs::write(&v99_path, make_pkg_with_bytes(&base_bytes, 99)).unwrap();
    let r99 = BackupService::validate_backup_file_in_scratch(&v99_path, Some(&scratch_dir)).unwrap();
    assert!(!r99.is_valid && r99.compatibility_status == "INCOMPATIBLE");

    // 6. Future unknown schema migration version inside SQLite snapshot
    let future_db = temp_dir.join("future_schema.db");
    fs::write(&future_db, &base_bytes).unwrap();
    {
        let c = rusqlite::Connection::open(&future_db).unwrap();
        c.execute(
            "INSERT INTO schema_migrations (version, applied_at, checksum) VALUES ('9999_future_v99', '2030-01-01T00:00:00Z', 'abc')",
            [],
        )
        .unwrap();
    }
    let future_path = backup_dir.join("future_schema.mosbackup");
    fs::write(&future_path, make_pkg_with_bytes(&fs::read(&future_db).unwrap(), 1)).unwrap();
    let rf = BackupService::validate_backup_file_in_scratch(&future_path, Some(&scratch_dir)).unwrap();
    assert!(!rf.is_valid && rf.compatibility_status == "INCOMPATIBLE");
    assert!(BackupService::restore_backup_file_in_scratch(&db, &admin, &future_path, Some(&scratch_dir)).is_err());

    // Live DB must remain untouched
    let live_price: i64 = db
        .with_connection(|conn| {
            Ok(conn.query_row("SELECT selling_price_cents FROM products WHERE id = 'prod_rice_1'", [], |r| r.get(0))?)
        })
        .unwrap();
    assert_eq!(live_price, 15000);
}

#[test]
fn test_13_missing_file_and_unsafe_paths_rejected() {
    let (_db, _temp_dir, backup_dir) = setup_test_db("unsafe_paths");

    for bad in &[
        "",
        "missing.mosbackup",
        "../outside.mosbackup",
        "sub/nested.mosbackup",
        "..\\escape.mosbackup",
        "C:\\Windows\\System32\\config",
        "bad\0name.mosbackup",
        ".",
        "..",
        " padded.mosbackup ",
    ] {
        assert!(
            BackupService::resolve_backup_path(&backup_dir, bad).is_err(),
            "Unsafe path must be rejected: {:?}",
            bad
        );
    }
}

#[test]
fn test_14_export_and_import_portability_and_rbac() {
    let (db_src, temp_src, backup_dir_src) = setup_test_db("port_src");
    let admin_src = get_admin(&db_src);
    let emp_src = get_employee(&db_src);

    // Grant employee BACKUP_RESTORE permission: still MUST NOT export/import/restore/toggle auto
    db_src
        .with_connection(|conn| {
            let now = desktop_lib::db::time::now_utc_iso();
            conn.execute(
                "INSERT INTO permissions (id, user_id, feature_key, is_enabled, updated_at)
                 VALUES ('perm_emp_bk', 'user_emp_1', 'BACKUP_RESTORE', 1, ?1)",
                rusqlite::params![now],
            )?;
            Ok(())
        })
        .unwrap();

    let created = BackupService::create_backup(&db_src, &admin_src, "MANUAL", Some("Portable"), Some(&backup_dir_src))
        .expect("Source backup failed");

    // Employee WITH BACKUP_RESTORE permission can create/validate, but CANNOT export/import/restore
    assert!(BackupService::create_backup(&db_src, &emp_src, "MANUAL", None, Some(&backup_dir_src)).is_ok());
    assert!(BackupService::export_backup(&db_src, &emp_src, &backup_dir_src, &created.file_name).is_err());

    let scratch_src = temp_src.join("scratch");
    let _ = fs::create_dir_all(&scratch_src);
    let exported = BackupService::export_backup(&db_src, &admin_src, &backup_dir_src, &created.file_name)
        .expect("Admin export failed");
    assert_eq!(exported.checksum_sha256, created.checksum_sha256);
    assert!(BackupService::import_backup(&db_src, &emp_src, &backup_dir_src, &scratch_src, &exported.content_json).is_err());

    // Mutate target DB so it differs from source, then import exported backup into target DB
    let (db_dst, temp_dst, backup_dir_dst) = setup_test_db("port_dst");
    let admin_dst = get_admin(&db_dst);
    let scratch_dst = temp_dst.join("scratch");
    let _ = fs::create_dir_all(&scratch_dst);
    db_dst
        .with_connection(|conn| {
            conn.execute("UPDATE products SET name = 'Different Store Product' WHERE id = 'prod_rice_1'", [])?;
            Ok(())
        })
        .unwrap();

    // Corrupted import MUST be rejected without leaving files behind
    assert!(BackupService::import_backup(&db_dst, &admin_dst, &backup_dir_dst, &scratch_dst, "{broken").is_err());
    assert!(BackupService::list_backups(&backup_dir_dst).unwrap().is_empty());

    // Valid import writes safe server-generated filename and restores cleanly
    let imported = BackupService::import_backup(&db_dst, &admin_dst, &backup_dir_dst, &scratch_dst, &exported.content_json)
        .expect("Valid import failed");
    assert!(imported.file_name.starts_with("backup_manual_imported_"));
    assert_eq!(imported.checksum_sha256, created.checksum_sha256);

    let imported_path = BackupService::resolve_backup_path(&backup_dir_dst, &imported.file_name).unwrap();
    BackupService::restore_backup_file_in_scratch(&db_dst, &admin_dst, &imported_path, Some(&scratch_dst))
        .expect("Restore of imported backup failed");

    let restored_name: String = db_dst
        .with_connection(|conn| {
            Ok(conn.query_row("SELECT name FROM products WHERE id = 'prod_rice_1'", [], |r| r.get(0))?)
        })
        .unwrap();
    assert_eq!(restored_name, "Basmati Rice 1kg");
}

#[test]
fn test_15_session_invalidation_and_prepared_cache_purge_after_restore() {
    let (db, temp_dir, backup_dir) = setup_test_db("session_invalidation");
    let admin = get_admin(&db);
    let scratch_dir = temp_dir.join("scratch");
    let _ = fs::create_dir_all(&scratch_dir);

    let backup = BackupService::create_backup(&db, &admin, "MANUAL", None, Some(&backup_dir)).unwrap();

    // Establish active AuthSession
    let session = desktop_lib::commands::AuthSession::default();
    session.set_identity(Some(admin));

    // Logged-out session must be rejected
    let logged_out_session = desktop_lib::commands::AuthSession::default();
    assert!(desktop_lib::commands::restore_backup_inner_with_paths(
        &db,
        &logged_out_session,
        &backup_dir,
        &scratch_dir,
        desktop_lib::commands::RestoreBackupPayload { file_name: backup.file_name.clone() },
    )
    .is_err());

    // Admin restore via IPC inner must succeed AND invalidate active session
    let report = desktop_lib::commands::restore_backup_inner_with_paths(
        &db,
        &session,
        &backup_dir,
        &scratch_dir,
        desktop_lib::commands::RestoreBackupPayload { file_name: backup.file_name.clone() },
    )
    .expect("Admin restore failed");
    assert!(report.success);
    assert!(report.session_invalidated);
    assert!(
        session.get_identity().is_err(),
        "Active in-memory session MUST be invalidated after database restore"
    );

    // Subsequent authenticated operations must be rejected until user logs in again
    assert!(desktop_lib::commands::restore_backup_inner_with_paths(
        &db,
        &session,
        &backup_dir,
        &scratch_dir,
        desktop_lib::commands::RestoreBackupPayload { file_name: backup.file_name },
    )
    .is_err());
}

#[test]
fn test_16_auto_backup_duplicate_prevention_and_corrupted_file_detection() {
    let (db, _temp_dir, backup_dir) = setup_test_db("auto_dup_corrupt");
    let admin = get_admin(&db);

    BackupService::update_auto_backup_setting(&db, true, &backup_dir).unwrap();

    // First auto trigger online creates a snapshot
    let first = BackupService::trigger_auto_backup(&db, &admin, true, Some(&backup_dir))
        .expect("First auto backup failed");
    assert!(first.is_some());

    // Second immediate trigger on same UTC day must be skipped (duplicate prevention)
    let second = BackupService::trigger_auto_backup(&db, &admin, true, Some(&backup_dir))
        .expect("Second auto backup check failed");
    assert!(second.is_none(), "Duplicate auto backup on same UTC day must be skipped");

    // Corrupted .mosbackup file must be detected and counted without breaking listing
    fs::write(backup_dir.join("corrupted_garbage.mosbackup"), "{not valid json").unwrap();
    let settings = BackupService::get_settings(&db, &backup_dir).unwrap();
    assert_eq!(settings.auto_backups_count, 1);
    assert_eq!(settings.corrupted_files_count, 1);
}

#[test]
fn test_17_older_supported_schema_upgrades_on_restore() {
    let (db, temp_dir, backup_dir) = setup_test_db("older_schema");
    let admin = get_admin(&db);
    let scratch_dir = temp_dir.join("scratch");
    let _ = fs::create_dir_all(&scratch_dir);

    // Build snapshot missing optional V16 `notifications` table (simulating pre-notification backup)
    let base_snap = temp_dir.join("older_base.db");
    db.create_consistent_snapshot(&base_snap).unwrap();
    {
        let c = rusqlite::Connection::open(&base_snap).unwrap();
        c.execute("DROP TABLE IF EXISTS notifications", []).unwrap();
        c.execute(
            "DELETE FROM schema_migrations WHERE version = ?1",
            rusqlite::params![desktop_lib::db::migration::MIGRATION_VERSION_V16],
        )
        .unwrap();
    }
    let bytes = fs::read(&base_snap).unwrap();
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(&bytes);
    let pkg = BackupPackage {
        manifest: desktop_lib::backup::BackupManifest {
            backup_format_version: CURRENT_BACKUP_FORMAT_VERSION,
            app_version: "0.0.9".to_string(),
            created_at: desktop_lib::db::time::now_utc_iso(),
            backup_type: "MANUAL".to_string(),
            business_id: "biz_default".to_string(),
            business_name: "Test Store".to_string(),
            checksum_sha256: hex::encode(h.finalize()),
            table_counts: std::collections::HashMap::new(),
            total_records: 0,
            payload_size_bytes: bytes.len(),
            note: Some("Pre-V16 older schema".to_string()),
        },
        sqlite_snapshot_base64: base64::engine::general_purpose::STANDARD.encode(&bytes),
    };
    let older_path = backup_dir.join("backup_manual_older.mosbackup");
    fs::write(&older_path, serde_json::to_string_pretty(&pkg).unwrap()).unwrap();

    // Validation must accept older supported schema
    let report = BackupService::validate_backup_file_in_scratch(&older_path, Some(&scratch_dir)).unwrap();
    assert!(report.is_valid, "Older supported schema must be valid: {:?}", report.errors);

    // Restore must cleanly re-apply missing V16 migration idempotently
    BackupService::restore_backup_file_in_scratch(&db, &admin, &older_path, Some(&scratch_dir))
        .expect("Restore of older supported schema must upgrade cleanly");
    let has_notifications = db
        .with_connection(|conn| {
            Ok(desktop_lib::db::migration::table_exists(conn, "notifications")?)
        })
        .unwrap();
    assert!(has_notifications, "Restoring older backup must apply missing V16 notifications migration");
}

#[test]
fn test_18_full_business_ab_restore_and_exact_reports_analytics_reconciliation() {
    let (db, temp_dir, backup_dir) = setup_test_db("full_ab_reconcile");
    let admin = get_admin(&db);
    let scratch_dir = temp_dir.join("scratch");
    let _ = fs::create_dir_all(&scratch_dir);
    let today = desktop_lib::db::time::now_utc_iso()[..10].to_string();
    let now = desktop_lib::db::time::now_utc_iso();

    // Seed State A: purchase + cash/UPI/credit sales + customer collection + supplier payment + customer return + expense
    db.with_connection(|conn| {
        // Add fractional loose product
        conn.execute(
            "INSERT INTO products (id, business_id, name, category_id, unit, product_type, min_stock_level, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
             VALUES ('prod_dal_1', 'biz_default', 'Loose Toor Dal', 'cat_1', 'kg', 'LOOSE', 1000, 8000, 12000, 1, ?1, ?1)",
            rusqlite::params![now],
        )?;
        conn.execute(
            "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at) VALUES ('inv_dal_1', 'prod_dal_1', 10000, ?1)",
            rusqlite::params![now],
        )?;
        // Purchase: 5 kg rice @ ₹100 = ₹500 (paid ₹300 cash, credit ₹200)
        conn.execute(
            "INSERT INTO purchases (id, purchase_number, supplier_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_method, user_id, purchase_date, created_at)
             VALUES ('pur_a1', 'PUR-A1', 'supp_1', 50000, 30000, 20000, 'CASH', 'user_admin_1', ?1, ?2)",
            rusqlite::params![today, now],
        )?;
        conn.execute(
            "INSERT INTO purchase_items (id, purchase_id, product_id, quantity, unit_cost_cents, total_cents)
             VALUES ('pi_a1', 'pur_a1', 'prod_rice_1', 5000, 10000, 50000)",
            [],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('pay_pur_a1', 'PURCHASE_PAYMENT', 'PURCHASE', 'pur_a1', 30000, 'CASH', 'user_admin_1', ?1)",
            rusqlite::params![now],
        )?;
        conn.execute("UPDATE inventory SET current_quantity = 30000 WHERE product_id = 'prod_rice_1'", [])?;
        conn.execute("UPDATE suppliers SET current_outstanding_cents = 20000 WHERE id = 'supp_1'", [])?;
        // Cash sale: 1.5 kg loose dal @ ₹120 = ₹180
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_a1', 'INV-A1', 'cust_1', 18000, 18000, 0, 'PAID', 'user_admin_1', ?1, ?2)",
            rusqlite::params![today, now],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_a1', 'sale_a1', 'prod_dal_1', 1500, 12000, 8000, 18000)",
            [],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('pay_sa1', 'CUSTOMER_SALE', 'SALE', 'sale_a1', 18000, 'CASH', 'user_admin_1', ?1)",
            rusqlite::params![now],
        )?;
        conn.execute("UPDATE inventory SET current_quantity = 8500 WHERE product_id = 'prod_dal_1'", [])?;
        // Credit sale: 2 kg rice @ ₹150 = ₹300
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_a2', 'INV-A2', 'cust_1', 30000, 0, 30000, 'CREDIT', 'user_admin_1', ?1, ?2)",
            rusqlite::params![today, now],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_a2', 'sale_a2', 'prod_rice_1', 2000, 15000, 10000, 30000)",
            [],
        )?;
        conn.execute("UPDATE inventory SET current_quantity = 28000 WHERE product_id = 'prod_rice_1'", [])?;
        conn.execute("UPDATE customers SET current_credit_cents = 30000 WHERE id = 'cust_1'", [])?;
        // Customer collection ₹100 cash
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('pay_cust_a1', 'CUSTOMER_CREDIT_SETTLEMENT', 'CUSTOMER', 'cust_1', 10000, 'CASH', 'user_admin_1', ?1)",
            rusqlite::params![now],
        )?;
        conn.execute("UPDATE customers SET current_credit_cents = 20000 WHERE id = 'cust_1'", [])?;
        // Supplier settlement ₹50 UPI
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('pay_supp_a1', 'SUPPLIER_DUES_SETTLEMENT', 'SUPPLIER', 'supp_1', 5000, 'UPI', 'user_admin_1', ?1)",
            rusqlite::params![now],
        )?;
        conn.execute("UPDATE suppliers SET current_outstanding_cents = 15000 WHERE id = 'supp_1'", [])?;
        // Linked Customer Return: 0.5 kg dal = ₹60 cash refund
        conn.execute(
            "INSERT INTO returns (id, return_number, return_type, reference_id, customer_id, total_amount_cents, reason, admin_user_id, created_at)
             VALUES ('ret_a1', 'RET-A1', 'CUSTOMER_RETURN', 'sale_a1', 'cust_1', 6000, 'Damaged', 'user_admin_1', ?1)",
            rusqlite::params![now],
        )?;
        conn.execute(
            "INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents)
             VALUES ('ri_a1', 'ret_a1', 'prod_dal_1', 500, 12000, 6000)",
            [],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('pay_ret_a1', 'CUSTOMER_RETURN_REFUND', 'RETURN', 'ret_a1', 6000, 'CASH', 'user_admin_1', ?1)",
            rusqlite::params![now],
        )?;
        conn.execute("UPDATE inventory SET current_quantity = 9000 WHERE product_id = 'prod_dal_1'", [])?;
        // Expense ₹40
        conn.execute(
            "INSERT INTO expenses (id, expense_name, amount_cents, category, expense_date, notes, user_id, created_at)
             VALUES ('exp_a1', 'Bag Tape', 4000, 'MISCELLANEOUS', ?1, 'State A expense', 'user_admin_1', ?2)",
            rusqlite::params![today, now],
        )?;
        Ok(())
    })
    .unwrap();

    let session = desktop_lib::commands::AuthSession::default();
    session.set_identity(Some(admin.clone()));
    let rep_a = desktop_lib::reports::get_reports_analytics_with_tz_inner(
        &db,
        &session,
        today.clone(),
        today.clone(),
        Some(false),
        Some(0),
    )
    .expect("State A report failed");

    // Step B: Create Backup A
    let backup_a = BackupService::create_backup(&db, &admin, "MANUAL", Some("State A"), Some(&backup_dir)).unwrap();
    let backup_a_path = backup_dir.join(&backup_a.file_name);

    // Step C: Perform additional State B transactions
    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_b1', 'INV-B1', 'cust_1', 45000, 45000, 0, 'PAID', 'user_admin_1', ?1, ?2)",
            rusqlite::params![today, now],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_b1', 'sale_b1', 'prod_rice_1', 3000, 15000, 10000, 45000)",
            [],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('pay_sb1', 'CUSTOMER_SALE', 'SALE', 'sale_b1', 45000, 'UPI', 'user_admin_1', ?1)",
            rusqlite::params![now],
        )?;
        conn.execute("UPDATE inventory SET current_quantity = 25000 WHERE product_id = 'prod_rice_1'", [])?;
        conn.execute(
            "INSERT INTO expenses (id, expense_name, amount_cents, category, expense_date, notes, user_id, created_at)
             VALUES ('exp_b1', 'Delivery Fuel', 10000, 'TRANSPORT', ?1, 'State B expense', 'user_admin_1', ?2)",
            rusqlite::params![today, now],
        )?;
        Ok(())
    })
    .unwrap();

    let rep_b = desktop_lib::reports::get_reports_analytics_with_tz_inner(
        &db,
        &session,
        today.clone(),
        today.clone(),
        Some(false),
        Some(0),
    )
    .expect("State B report failed");
    assert_eq!(rep_b.sales.gross_sales_cents, rep_a.sales.gross_sales_cents + 45000);
    assert_eq!(rep_b.expenses.total_expenses_cents, rep_a.expenses.total_expenses_cents + 10000);

    // Step D: Create Backup B
    let backup_b = BackupService::create_backup(&db, &admin, "MANUAL", Some("State B"), Some(&backup_dir)).unwrap();
    let backup_b_path = backup_dir.join(&backup_b.file_name);

    // Step E & F: Restore Backup A, reopen DB, confirm EXACT integer paise parity with State A
    BackupService::restore_backup_file_in_scratch(&db, &admin, &backup_a_path, Some(&scratch_dir))
        .expect("Restore A failed");
    drop(db);

    let db_reopened_a = DatabaseManager::open(temp_dir.join("test_merchant_os.db")).unwrap();
    let session_a = desktop_lib::commands::AuthSession::default();
    session_a.set_identity(Some(get_admin(&db_reopened_a)));
    let rep_after_a = desktop_lib::reports::get_reports_analytics_with_tz_inner(
        &db_reopened_a,
        &session_a,
        today.clone(),
        today.clone(),
        Some(false),
        Some(0),
    )
    .unwrap();

    assert_eq!(rep_after_a.sales.gross_sales_cents, rep_a.sales.gross_sales_cents);
    assert_eq!(rep_after_a.sales.net_sales_cents, rep_a.sales.net_sales_cents);
    assert_eq!(rep_after_a.sales.customer_returns_cents, rep_a.sales.customer_returns_cents);
    assert_eq!(rep_after_a.purchases_and_payables.total_purchases_cents, rep_a.purchases_and_payables.total_purchases_cents);
    assert_eq!(rep_after_a.expenses.total_expenses_cents, rep_a.expenses.total_expenses_cents);
    assert_eq!(rep_after_a.profitability.gross_profit_cents, rep_a.profitability.gross_profit_cents);
    assert_eq!(rep_after_a.profitability.operating_profit_cents, rep_a.profitability.operating_profit_cents);
    assert_eq!(rep_after_a.cash_movement.cash_only_net_movement_cents, rep_a.cash_movement.cash_only_net_movement_cents);
    assert_eq!(rep_after_a.cash_movement.net_cash_movement_cents, rep_a.cash_movement.net_cash_movement_cents);
    assert_eq!(rep_after_a.outstanding_snapshot.customer_receivables_cents, rep_a.outstanding_snapshot.customer_receivables_cents);
    assert_eq!(rep_after_a.outstanding_snapshot.supplier_payables_cents, rep_a.outstanding_snapshot.supplier_payables_cents);

    let (rice_a, dal_a): (i64, i64) = db_reopened_a
        .with_connection(|conn| {
            let r = conn.query_row("SELECT current_quantity FROM inventory WHERE product_id = 'prod_rice_1'", [], |r| r.get(0))?;
            let d = conn.query_row("SELECT current_quantity FROM inventory WHERE product_id = 'prod_dal_1'", [], |r| r.get(0))?;
            Ok((r, d))
        })
        .unwrap();
    assert_eq!((rice_a, dal_a), (28000, 9000));

    // Step G & H: Restore Backup B, confirm EXACT integer paise parity with State B
    let admin_re_a = get_admin(&db_reopened_a);
    BackupService::restore_backup_file_in_scratch(&db_reopened_a, &admin_re_a, &backup_b_path, Some(&scratch_dir))
        .expect("Restore B failed");
    let session_b = desktop_lib::commands::AuthSession::default();
    session_b.set_identity(Some(get_admin(&db_reopened_a)));
    let rep_after_b = desktop_lib::reports::get_reports_analytics_with_tz_inner(
        &db_reopened_a,
        &session_b,
        today.clone(),
        today.clone(),
        Some(false),
        Some(0),
    )
    .unwrap();

    assert_eq!(rep_after_b.sales.gross_sales_cents, rep_b.sales.gross_sales_cents);
    assert_eq!(rep_after_b.sales.net_sales_cents, rep_b.sales.net_sales_cents);
    assert_eq!(rep_after_b.expenses.total_expenses_cents, rep_b.expenses.total_expenses_cents);
    assert_eq!(rep_after_b.profitability.gross_profit_cents, rep_b.profitability.gross_profit_cents);
    assert_eq!(rep_after_b.profitability.operating_profit_cents, rep_b.profitability.operating_profit_cents);
    assert_eq!(rep_after_b.cash_movement.net_cash_movement_cents, rep_b.cash_movement.net_cash_movement_cents);

    let rice_b: i64 = db_reopened_a
        .with_connection(|conn| {
            Ok(conn.query_row("SELECT current_quantity FROM inventory WHERE product_id = 'prod_rice_1'", [], |r| r.get(0))?)
        })
        .unwrap();
    assert_eq!(rice_b, 25000);
}

