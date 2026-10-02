use desktop_lib::auth::{AuthService, PermissionKey, Role};
use desktop_lib::commands::{
    create_initial_admin_inner, format_timestamp_to_iso, get_dashboard_summary_inner, login_inner,
    AuthSession, CreateInitialAdminInput, LoginInput,
};
use desktop_lib::db::DatabaseManager;

use std::sync::atomic::{AtomicU64, Ordering};
static TEST_COUNTER: AtomicU64 = AtomicU64::new(500);

fn setup_test_db() -> (DatabaseManager, std::path::PathBuf) {
    let count = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp_dir = std::env::temp_dir().join(format!("merchant_dash_test_{}_{}", std::process::id(), count));
    let _ = std::fs::create_dir_all(&temp_dir);
    let db_path = temp_dir.join("test_dashboard.db");
    let db = DatabaseManager::open(&db_path).expect("Failed to open fresh test db");
    (db, temp_dir)
}

// ================================================================================================
// FEATURE 1 TESTS: DASHBOARD WORKSPACE & METRICS
// ================================================================================================

#[test]
fn test_01_unauthenticated_dashboard_access_rejected() {
    let (db, _dir) = setup_test_db();
    let session = AuthSession::default();

    // Call without authenticated identity
    let res = get_dashboard_summary_inner(&db, &session);
    assert!(res.is_err(), "Unauthenticated access to dashboard must be rejected");
    let err = res.unwrap_err();
    assert!(err.contains("No active user session") || err.contains("Unauthorized"));
}

#[test]
fn test_02_employee_without_dashboard_permission_rejected() {
    let (db, _dir) = setup_test_db();
    let session = AuthSession::default();

    // Create Admin
    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "admin_owner".to_string(),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("Create admin");

    let admin_identity = session.get_identity().expect("Admin identity");

    // Admin creates an Employee
    let emp_id = db
        .with_connection(|conn| {
            Ok(AuthService::create_employee(
                conn,
                &admin_identity,
                "cashier_sam",
                "SamPassword123!",
            )?)
        })
        .expect("Create employee");
    assert!(!emp_id.is_empty());

    // Switch session to employee without DASHBOARD permission
    let emp_identity = db
        .with_connection(|conn| {
            Ok(AuthService::authenticate(conn, "cashier_sam", "SamPassword123!")?)
        })
        .expect("Authenticate employee");
    assert_eq!(emp_identity.role(), Role::Employee);
    session.set_identity(Some(emp_identity));

    // Employee access to dashboard must fail
    let res = get_dashboard_summary_inner(&db, &session);
    assert!(res.is_err(), "Employee without DASHBOARD permission must be rejected");
    let err = res.unwrap_err();
    assert!(
        err.contains("DASHBOARD") || err.contains("Permission denied"),
        "Error message must specify DASHBOARD permission denial, got: {}",
        err
    );
}

#[test]
fn test_03_employee_with_dashboard_permission_allowed() {
    let (db, _dir) = setup_test_db();
    let session = AuthSession::default();

    // Create Admin
    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "admin_owner".to_string(),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("Create admin");

    let admin_identity = session.get_identity().expect("Admin identity");

    // Admin creates Employee
    let emp_id = db
        .with_connection(|conn| {
            Ok(AuthService::create_employee(
                conn,
                &admin_identity,
                "manager_riya",
                "RiyaPassword123!",
            )?)
        })
        .expect("Create employee");

    // Admin grants DASHBOARD permission to manager_riya
    db.with_connection(|conn| {
        Ok(AuthService::set_employee_permission(
            conn,
            &admin_identity,
            &emp_id,
            PermissionKey::Dashboard.as_str(),
            true,
        )?)
    })
    .expect("Grant permission");

    // Switch session to manager_riya
    let emp_identity = db
        .with_connection(|conn| {
            Ok(AuthService::authenticate(conn, "manager_riya", "RiyaPassword123!")?)
        })
        .expect("Authenticate employee");
    session.set_identity(Some(emp_identity));

    // Dashboard access must now succeed
    let summary = get_dashboard_summary_inner(&db, &session).expect("Dashboard summary for authorized employee");
    assert_eq!(summary.today_sales.total_sales_count, 0);
    assert_eq!(summary.stock_alerts.total_alerts_count, 0);
}

#[test]
fn test_04_admin_has_unrestricted_access_to_dashboard() {
    let (db, _dir) = setup_test_db();
    let session = AuthSession::default();

    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "master_admin".to_string(),
            password: "MasterAdmin123!".to_string(),
            confirm_password: "MasterAdmin123!".to_string(),
        },
    )
    .expect("Create admin");

    let summary = get_dashboard_summary_inner(&db, &session).expect("Admin must access dashboard without explicit permission rows");
    assert_eq!(summary.today_sales.total_sales_count, 0);
    assert!(summary.important_alerts.len() >= 1);
}

#[test]
fn test_05_empty_fresh_business_state_returns_zero_metrics() {
    let (db, _dir) = setup_test_db();
    let session = AuthSession::default();

    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "store_admin".to_string(),
            password: "Password123!".to_string(),
            confirm_password: "Password123!".to_string(),
        },
    )
    .expect("Create admin");

    let summary = get_dashboard_summary_inner(&db, &session).expect("Dashboard query");

    // Today's Sales
    assert_eq!(summary.today_sales.total_sales_cents, 0);
    assert_eq!(summary.today_sales.total_sales_count, 0);
    assert_eq!(summary.today_sales.paid_amount_cents, 0);
    assert_eq!(summary.today_sales.credit_amount_cents, 0);

    // Stock Alerts
    assert_eq!(summary.stock_alerts.low_stock_count, 0);
    assert_eq!(summary.stock_alerts.out_of_stock_count, 0);
    assert_eq!(summary.stock_alerts.total_alerts_count, 0);

    // Pending Orders
    assert_eq!(summary.pending_orders.pending_orders_count, 0);
    assert_eq!(summary.pending_orders.pending_orders_total_cents, 0);

    // Money Due
    assert_eq!(summary.money_due.customer_outstanding_cents, 0);
    assert_eq!(summary.money_due.supplier_outstanding_cents, 0);
    assert_eq!(summary.money_due.net_receivable_cents, 0);

    // Urgent Stock
    assert!(summary.urgent_stock.is_empty(), "Fresh DB with no products has no urgent stock");

    // Important Alerts contains system operational alert
    assert_eq!(summary.important_alerts.len(), 1);
    assert_eq!(summary.important_alerts[0].id, "alert_healthy");
}

#[test]
fn test_06_real_sales_data_appears_correctly() {
    let (db, _dir) = setup_test_db();
    let session = AuthSession::default();

    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "store_admin".to_string(),
            password: "Password123!".to_string(),
            confirm_password: "Password123!".to_string(),
        },
    )
    .expect("Create admin");

    let today_iso: String = db
        .with_connection(|conn| {
            Ok(conn.query_row("SELECT date('now')", [], |r| r.get(0))?)
        })
        .unwrap();

    // Insert 2 sales for today and 1 historical sale from last year
    db.with_connection(|conn| {
        // Business
        conn.execute(
            "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
             VALUES ('biz_default', 'Test Store', '+919876543210', 'Market St', ?1, ?1)
             ON CONFLICT(id) DO NOTHING",
            rusqlite::params![today_iso],
        )?;

        // Customer
        conn.execute(
            "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
             VALUES ('cust_1', 'Ramesh', '+919811100001', 'Delhi', 0, 1, ?1, ?1)",
            rusqlite::params![today_iso],
        )?;

        // Today Sale 1: ₹500 (₹400 paid, ₹100 credit)
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_today_1', 'SALE-001', 'cust_1', 50000, 40000, 10000, 'PARTIAL', 'usr_admin_store_admin', ?1, ?1)",
            rusqlite::params![today_iso],
        )?;

        // Today Sale 2: ₹350 (₹350 paid, ₹0 credit)
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_today_2', 'SALE-002', 'cust_1', 35000, 35000, 0, 'PAID', 'usr_admin_store_admin', ?1, ?1)",
            rusqlite::params![today_iso],
        )?;

        // Historical Sale: ₹1000 (from 2024)
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_old', 'SALE-OLD', 'cust_1', 100000, 100000, 0, 'PAID', 'usr_admin_store_admin', '2024-01-01', '2024-01-01')",
            [],
        )?;
        Ok(())
    })
    .expect("Seed sales");

    let summary = get_dashboard_summary_inner(&db, &session).expect("Dashboard summary");

    // Today's Sales must only aggregate the 2 sales from today (50000 + 35000 = 85000)
    assert_eq!(summary.today_sales.total_sales_count, 2);
    assert_eq!(summary.today_sales.total_sales_cents, 85000);
    assert_eq!(summary.today_sales.paid_amount_cents, 75000);
    assert_eq!(summary.today_sales.credit_amount_cents, 10000);
}

#[test]
fn test_07_stock_alerts_and_urgent_stock_recommendations() {
    let (db, _dir) = setup_test_db();
    let session = AuthSession::default();

    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "store_admin".to_string(),
            password: "Password123!".to_string(),
            confirm_password: "Password123!".to_string(),
        },
    )
    .expect("Create admin");

    let now = format!("{:?}", std::time::SystemTime::now());

    // Seed products:
    // 1. prod_sugar: Out of stock (0 quantity, min_stock 5000)
    // 2. prod_rice: Low stock (3000 quantity, min_stock 10000)
    // 3. prod_tea: Healthy stock (50000 quantity, min_stock 10000)
    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
             VALUES ('biz_default', 'Test Store', '+919876543210', 'Market St', ?1, ?1)
             ON CONFLICT(id) DO NOTHING",
            rusqlite::params![now],
        )?;

        // Categories
        conn.execute(
            "INSERT INTO categories (id, name, slug, created_at)
             VALUES ('cat_1', 'Groceries', 'groceries', ?1)
             ON CONFLICT(id) DO NOTHING",
            rusqlite::params![now],
        )?;

        // Out of stock product
        conn.execute(
            "INSERT INTO products (id, business_id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, min_stock_level, is_active, created_at, updated_at)
             VALUES ('prod_sugar', 'biz_default', 'Refined Sugar 1kg', 'cat_1', 'kg', 'PACKAGED', 4000, 5000, 5000, 1, ?1, ?1)",
            rusqlite::params![now],
        )?;
        conn.execute(
            "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at)
             VALUES ('inv_sugar', 'prod_sugar', 0, ?1)",
            rusqlite::params![now],
        )?;

        // Low stock product
        conn.execute(
            "INSERT INTO products (id, business_id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, min_stock_level, is_active, created_at, updated_at)
             VALUES ('prod_rice', 'biz_default', 'Basmati Rice 1kg', 'cat_1', 'kg', 'PACKAGED', 10000, 14000, 10000, 1, ?1, ?1)",
            rusqlite::params![now],
        )?;
        conn.execute(
            "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at)
             VALUES ('inv_rice', 'prod_rice', 3000, ?1)",
            rusqlite::params![now],
        )?;

        // Healthy product
        conn.execute(
            "INSERT INTO products (id, business_id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, min_stock_level, is_active, created_at, updated_at)
             VALUES ('prod_tea', 'biz_default', 'Assam Tea 500g', 'cat_1', 'pcs', 'PACKAGED', 15000, 20000, 10000, 1, ?1, ?1)",
            rusqlite::params![now],
        )?;
        conn.execute(
            "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at)
             VALUES ('inv_tea', 'prod_tea', 50000, ?1)",
            rusqlite::params![now],
        )?;

        Ok(())
    })
    .expect("Seed products and inventory");

    let summary = get_dashboard_summary_inner(&db, &session).expect("Dashboard query");

    assert_eq!(summary.stock_alerts.out_of_stock_count, 1);
    assert_eq!(summary.stock_alerts.low_stock_count, 1);
    assert_eq!(summary.stock_alerts.total_alerts_count, 2);

    // Urgent stock recommendations must contain both sugar and rice
    assert_eq!(summary.urgent_stock.len(), 2);
    let sugar_rec = summary.urgent_stock.iter().find(|r| r.product_id == "prod_sugar").expect("Sugar in recs");
    assert_eq!(sugar_rec.current_stock_millie, 0);

    let rice_rec = summary.urgent_stock.iter().find(|r| r.product_id == "prod_rice").expect("Rice in recs");
    assert_eq!(rice_rec.current_stock_millie, 3000);

    // Important alerts must contain CRITICAL and WARNING
    assert!(summary.important_alerts.iter().any(|a| a.level == "CRITICAL"));
    assert!(summary.important_alerts.iter().any(|a| a.level == "WARNING"));
}

#[test]
fn test_08_pending_customer_orders() {
    let (db, _dir) = setup_test_db();
    let session = AuthSession::default();

    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "store_admin".to_string(),
            password: "Password123!".to_string(),
            confirm_password: "Password123!".to_string(),
        },
    )
    .expect("Create admin");

    let now = format!("{:?}", std::time::SystemTime::now());

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
             VALUES ('biz_default', 'Test Store', '+919876543210', 'Market St', ?1, ?1)
             ON CONFLICT(id) DO NOTHING",
            rusqlite::params![now],
        )?;
        conn.execute(
            "INSERT INTO categories (id, name, slug, created_at)
             VALUES ('cat_ord', 'General', 'general', ?1)
             ON CONFLICT(id) DO NOTHING",
            rusqlite::params![now],
        )?;
        conn.execute(
            "INSERT INTO products (id, business_id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, min_stock_level, is_active, created_at, updated_at)
             VALUES ('prod_item', 'biz_default', 'Item 1', 'cat_ord', 'pcs', 'PACKAGED', 1000, 2000, 10, 1, ?1, ?1)",
            rusqlite::params![now],
        )?;
        conn.execute(
            "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
             VALUES ('cust_ord', 'Sunita', '+919822200002', 'Delhi', 0, 1, ?1, ?1)",
            rusqlite::params![now],
        )?;

        // Draft Order 1: ₹520 (quantity 1000 millie = 1 unit, unit_price 52000 cents)
        conn.execute(
            "INSERT INTO customer_orders (id, order_number, customer_id, status, user_id, notes, created_at, updated_at)
             VALUES ('ord_1', 'ORD-001', 'cust_ord', 'DRAFT', 'usr_admin_store_admin', 'Pack in bag', ?1, ?1)",
            rusqlite::params![now],
        )?;
        conn.execute(
            "INSERT INTO customer_order_items (id, order_id, product_id, quantity, unit_price_cents, notes)
             VALUES ('coi_1', 'ord_1', 'prod_item', 1000, 52000, '')",
            [],
        )?;

        // Draft Order 2: ₹310 (quantity 1000 millie, unit_price 31000 cents)
        conn.execute(
            "INSERT INTO customer_orders (id, order_number, customer_id, status, user_id, notes, created_at, updated_at)
             VALUES ('ord_2', 'ORD-002', 'cust_ord', 'DRAFT', 'usr_admin_store_admin', 'Deliver morning', ?1, ?1)",
            rusqlite::params![now],
        )?;
        conn.execute(
            "INSERT INTO customer_order_items (id, order_id, product_id, quantity, unit_price_cents, notes)
             VALUES ('coi_2', 'ord_2', 'prod_item', 1000, 31000, '')",
            [],
        )?;

        // Converted Order: ₹1000 (must not be counted as pending)
        conn.execute(
            "INSERT INTO customer_orders (id, order_number, customer_id, status, user_id, notes, created_at, updated_at)
             VALUES ('ord_conv', 'ORD-CONV', 'cust_ord', 'CONVERTED', 'usr_admin_store_admin', '', ?1, ?1)",
            rusqlite::params![now],
        )?;
        conn.execute(
            "INSERT INTO customer_order_items (id, order_id, product_id, quantity, unit_price_cents, notes)
             VALUES ('coi_conv', 'ord_conv', 'prod_item', 1000, 100000, '')",
            [],
        )?;

        // Cancelled Order: ₹400 (must not be counted as pending)
        conn.execute(
            "INSERT INTO customer_orders (id, order_number, customer_id, status, user_id, notes, created_at, updated_at)
             VALUES ('ord_canc', 'ORD-CANC', 'cust_ord', 'CANCELLED', 'usr_admin_store_admin', '', ?1, ?1)",
            rusqlite::params![now],
        )?;
        conn.execute(
            "INSERT INTO customer_order_items (id, order_id, product_id, quantity, unit_price_cents, notes)
             VALUES ('coi_canc', 'ord_canc', 'prod_item', 1000, 40000, '')",
            [],
        )?;

        Ok(())
    })
    .expect("Seed orders");

    let summary = get_dashboard_summary_inner(&db, &session).expect("Dashboard query");

    assert_eq!(summary.pending_orders.pending_orders_count, 2);
    assert_eq!(summary.pending_orders.pending_orders_total_cents, 83000); // 52000 + 31000
}

#[test]
fn test_09_outstanding_customer_and_supplier_amounts() {
    let (db, _dir) = setup_test_db();
    let session = AuthSession::default();

    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "store_admin".to_string(),
            password: "Password123!".to_string(),
            confirm_password: "Password123!".to_string(),
        },
    )
    .expect("Create admin");

    let now = format!("{:?}", std::time::SystemTime::now());

    db.with_connection(|conn| {
        // Customer 1 with ₹450 credit
        conn.execute(
            "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
             VALUES ('cust_credit_1', 'Ramesh', '+919811100001', 'Delhi', 45000, 1, ?1, ?1)",
            rusqlite::params![now],
        )?;

        // Customer 2 with ₹1200 credit
        conn.execute(
            "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
             VALUES ('cust_credit_2', 'Sunita', '+919822200002', 'Delhi', 120000, 1, ?1, ?1)",
            rusqlite::params![now],
        )?;

        // Supplier 1 with ₹1500 outstanding dues
        conn.execute(
            "INSERT INTO suppliers (id, name, phone, address, current_outstanding_cents, is_active, created_at, updated_at)
             VALUES ('supp_1', 'Grain Traders Co', '+919999900001', 'Delhi Yard', 150000, 1, ?1, ?1)",
            rusqlite::params![now],
        )?;

        Ok(())
    })
    .expect("Seed khata");

    let summary = get_dashboard_summary_inner(&db, &session).expect("Dashboard query");

    assert_eq!(summary.money_due.customer_outstanding_cents, 165000); // 45000 + 120000
    assert_eq!(summary.money_due.supplier_outstanding_cents, 150000);
    assert_eq!(summary.money_due.net_receivable_cents, 15000); // 165000 - 150000
}

#[test]
fn test_10_dashboard_query_is_strictly_read_only_with_zero_mutations() {
    let (db, _dir) = setup_test_db();
    let session = AuthSession::default();

    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "store_admin".to_string(),
            password: "Password123!".to_string(),
            confirm_password: "Password123!".to_string(),
        },
    )
    .expect("Create admin");

    // Capture baseline row counts
    let baseline_counts: Vec<(String, i64)> = db
        .with_connection(|conn| {
            let tables = desktop_lib::db::migration::get_all_tables(conn)?;
            let mut counts = Vec::new();
            for table in tables {
                let cnt: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM \"{}\"", table), [], |r| r.get(0))?;
                counts.push((table, cnt));
            }
            Ok(counts)
        })
        .expect("Baseline table counts");

    // Execute dashboard summary query 3 times
    for _ in 0..3 {
        let _ = get_dashboard_summary_inner(&db, &session).expect("Dashboard query");
    }

    // Capture post-query row counts
    let post_counts: Vec<(String, i64)> = db
        .with_connection(|conn| {
            let tables = desktop_lib::db::migration::get_all_tables(conn)?;
            let mut counts = Vec::new();
            for table in tables {
                let cnt: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM \"{}\"", table), [], |r| r.get(0))?;
                counts.push((table, cnt));
            }
            Ok(counts)
        })
        .expect("Post table counts");

    assert_eq!(baseline_counts, post_counts, "Dashboard queries must have ZERO database mutations");
}

#[test]
fn test_11_restart_persistence() {
    let (_initial_db, temp_dir) = setup_test_db();
    let db_path = temp_dir.join("test_dashboard.db");

    // Phase 1: Setup data and verify dashboard
    {
        let db = DatabaseManager::open(&db_path).expect("Open db");
        let session = AuthSession::default();

        create_initial_admin_inner(
            &db,
            &session,
            CreateInitialAdminInput {
                username: "admin_persist".to_string(),
                password: "PersistPassword123!".to_string(),
                confirm_password: "PersistPassword123!".to_string(),
            },
        )
        .expect("Create admin");

        let today_iso: String = db
            .with_connection(|conn| {
                Ok(conn.query_row("SELECT date('now')", [], |r| r.get(0))?)
            })
            .unwrap();

        db.with_connection(|conn| {
            conn.execute(
                "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
                 VALUES ('biz_default', 'Test Store', '+919876543210', 'Market St', ?1, ?1)
                 ON CONFLICT(id) DO NOTHING",
                rusqlite::params![today_iso],
            )?;

            conn.execute(
                "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
                 VALUES ('cust_p', 'Persist Customer', '+919811100099', 'Delhi', 75000, 1, ?1, ?1)",
                rusqlite::params![today_iso],
            )?;

            conn.execute(
                "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
                 VALUES ('sale_p1', 'SALE-P1', 'cust_p', 60000, 60000, 0, 'PAID', 'usr_admin_admin_persist', ?1, ?1)",
                rusqlite::params![today_iso],
            )?;

            Ok(())
        })
        .expect("Seed data");

        let summary = get_dashboard_summary_inner(&db, &session).expect("Summary phase 1");
        assert_eq!(summary.today_sales.total_sales_cents, 60000);
        assert_eq!(summary.money_due.customer_outstanding_cents, 75000);
    }

    // Phase 2: Reopen from scratch, log in as admin, verify dashboard matches persisted state
    {
        let restart_db = DatabaseManager::open(&db_path).expect("Reopen db");
        let restart_session = AuthSession::default();

        let admin = login_inner(
            &restart_db,
            &restart_session,
            LoginInput {
                username: "admin_persist".to_string(),
                password: "PersistPassword123!".to_string(),
            },
        )
        .expect("Login");
        assert_eq!(admin.username, "admin_persist");

        let restart_summary = get_dashboard_summary_inner(&restart_db, &restart_session).expect("Summary phase 2");
        assert_eq!(restart_summary.today_sales.total_sales_cents, 60000);
        assert_eq!(restart_summary.today_sales.total_sales_count, 1);
        assert_eq!(restart_summary.money_due.customer_outstanding_cents, 75000);
    }
}

#[test]
fn test_12_dashboard_activity_timestamps_are_valid_iso8601_and_parseable() {
    // 1. Direct unit checks for format_timestamp_to_iso
    // Windows FILETIME debug format
    let win_formatted = format_timestamp_to_iso("SystemTime { intervals: 134344353312922832 }");
    assert_eq!(win_formatted, "2026-09-21T03:35:31.292Z");

    // POSIX SystemTime debug format
    let posix_formatted = format_timestamp_to_iso("SystemTime { tv_sec: 1789961731, tv_nsec: 292000000 }");
    assert_eq!(posix_formatted, "2026-09-21T03:35:31.292Z");

    // Standard ISO format
    let iso_formatted = format_timestamp_to_iso("2026-09-21T08:30:00Z");
    assert_eq!(iso_formatted, "2026-09-21T08:30:00Z");

    // Space-separated datetime format
    let space_formatted = format_timestamp_to_iso("2026-09-21 08:30:00");
    assert_eq!(space_formatted, "2026-09-21T08:30:00Z");

    // Epoch milliseconds string
    let epoch_formatted = format_timestamp_to_iso("1789961731292");
    assert_eq!(epoch_formatted, "2026-09-21T03:35:31.292Z");

    // 2. Integration test via get_dashboard_summary_inner
    let (db, _dir) = setup_test_db();
    let session = AuthSession::default();

    // Create admin (inserts ADMIN_CREATED into audit_logs with SystemTime::now())
    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "audit_admin".to_string(),
            password: "AuditPassword123!".to_string(),
            confirm_password: "AuditPassword123!".to_string(),
        },
    )
    .expect("Create admin");

    // Insert additional audit_logs with diverse timestamps
    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO audit_logs (id, user_id, action, entity_type, entity_id, details, created_at)
             VALUES ('audit_posix', 'usr_admin_audit_admin', 'SALE_CONFIRMED', 'sales', 'sale_101', 'Sale confirmed', 'SystemTime { tv_sec: 1789961731, tv_nsec: 0 }')",
            [],
        )?;
        conn.execute(
            "INSERT INTO audit_logs (id, user_id, action, entity_type, entity_id, details, created_at)
             VALUES ('audit_win', 'usr_admin_audit_admin', 'PURCHASE_CONFIRMED', 'purchases', 'pur_101', 'Purchase confirmed', 'SystemTime { intervals: 134344353312922832 }')",
            [],
        )?;
        Ok(())
    })
    .expect("Insert audit logs");

    let summary = get_dashboard_summary_inner(&db, &session).expect("Get dashboard summary");
    assert!(!summary.recent_activity.is_empty(), "Recent activity must have records");

    for act in &summary.recent_activity {
        assert!(!act.timestamp.is_empty(), "Timestamp must not be empty");
        assert!(
            !act.timestamp.contains("SystemTime"),
            "Timestamp must not leak raw Rust SystemTime debug string, got: {}",
            act.timestamp
        );
        assert!(
            act.timestamp.contains('T') && act.timestamp.ends_with('Z'),
            "Timestamp must be in standard ISO-8601 UTC format, got: {}",
            act.timestamp
        );
        assert!(
            act.timestamp.starts_with("202"),
            "Timestamp year must begin with 202, got: {}",
            act.timestamp
        );
    }
}

// ================================================================================================
// FEATURE 2 TESTS: MORNING STOCK ALERT (TOP 5 CLAMPED & RANKED BY ETA)
// ================================================================================================

#[test]
fn test_14_morning_stock_alert_top_5_clamped_and_ranked_by_eta() {
    let (db, _dir) = setup_test_db();
    let session = AuthSession::default();

    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "stock_admin".to_string(),
            password: "Password123!".to_string(),
            confirm_password: "Password123!".to_string(),
        },
    )
    .expect("Create admin");

    let now = format!("{:?}", std::time::SystemTime::now());

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
             VALUES ('biz_default', 'Alert Store', '+919876543210', 'Market St', ?1, ?1)
             ON CONFLICT(id) DO NOTHING",
            rusqlite::params![now],
        )?;

        conn.execute(
            "INSERT INTO categories (id, name, slug, created_at)
             VALUES ('cat_1', 'Groceries', 'groceries', ?1)
             ON CONFLICT(id) DO NOTHING",
            rusqlite::params![now],
        )?;

        // Customer for sales
        conn.execute(
            "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
             VALUES ('cust_alert', 'Customer A', '+919811100001', 'Delhi', 0, 1, ?1, ?1)",
            rusqlite::params![now],
        )?;

        // 7 Qualifying Urgent Products (more than 5):
        // 1. prod_p0: stock 0, min 10000 -> ETA Some(0)
        // 2. prod_p1: stock 1000, min 10000, 30-day sales 30000 (1000/d) -> ETA Some(1)
        // 3. prod_p2: stock 2000, min 10000, 30-day sales 30000 (1000/d) -> ETA Some(2)
        // 4. prod_p3: stock 3000, min 10000, 30-day sales 30000 (1000/d) -> ETA Some(3)
        // 5. prod_p4: stock 4000, min 10000, 30-day sales 30000 (1000/d) -> ETA Some(4)
        // 6. prod_p5: stock 5000, min 10000, 30-day sales 30000 (1000/d) -> ETA Some(5) (must be clamped out)
        // 7. prod_p6: stock 6000, min 10000, 0 sales -> ETA None (must be clamped out)
        let product_defs = [
            ("prod_p0", "Product P0 Out of Stock", 0i64, 0i64),
            ("prod_p1", "Product P1 Urgent 1d", 1000, 30000),
            ("prod_p2", "Product P2 Urgent 2d", 2000, 30000),
            ("prod_p3", "Product P3 Urgent 3d", 3000, 30000),
            ("prod_p4", "Product P4 Urgent 4d", 4000, 30000),
            ("prod_p5", "Product P5 Urgent 5d", 5000, 30000),
            ("prod_p6", "Product P6 Zero Velocity", 6000, 0),
        ];

        for (id, name, stock, sales) in product_defs {
            conn.execute(
                "INSERT INTO products (id, business_id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, min_stock_level, is_active, created_at, updated_at)
                 VALUES (?1, 'biz_default', ?2, 'cat_1', 'pcs', 'PACKAGED', 1000, 1500, 10000, 1, ?3, ?3)",
                rusqlite::params![id, name, now],
            )?;
            conn.execute(
                "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at)
                 VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![format!("inv_{}", id), id, stock, now],
            )?;

            if sales > 0 {
                let sale_id = format!("sale_{}", id);
                conn.execute(
                    "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
                     VALUES (?1, ?2, 'cust_alert', 45000, 45000, 0, 'PAID', 'usr_admin_stock_admin', date('now', '-2 days'), date('now', '-2 days'))",
                    rusqlite::params![sale_id, format!("SN-{}", id)],
                )?;
                conn.execute(
                    "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
                     VALUES (?1, ?2, ?3, ?4, 1500, 1000, 45000)",
                    rusqlite::params![format!("si_{}", id), sale_id, id, sales],
                )?;
            }
        }

        Ok(())
    })
    .expect("Seed 7 urgent products");

    let summary = get_dashboard_summary_inner(&db, &session).expect("Dashboard summary query");

    // 1. Verify exactly 5 products returned in urgent_stock (clamped)
    assert_eq!(
        summary.urgent_stock.len(),
        5,
        "Morning Stock Alert must contain exactly TOP 5 products, even when 7 products qualify"
    );

    // 2. Verify ranking follows ETA urgency
    assert_eq!(summary.urgent_stock[0].product_id, "prod_p0", "Rank 1 must be 0-day / out of stock");
    assert_eq!(summary.urgent_stock[0].estimated_days_to_stockout, Some(0));

    assert_eq!(summary.urgent_stock[1].product_id, "prod_p1", "Rank 2 must be 1-day ETA");
    assert_eq!(summary.urgent_stock[1].estimated_days_to_stockout, Some(1));

    assert_eq!(summary.urgent_stock[2].product_id, "prod_p2", "Rank 3 must be 2-day ETA");
    assert_eq!(summary.urgent_stock[2].estimated_days_to_stockout, Some(2));

    assert_eq!(summary.urgent_stock[3].product_id, "prod_p3", "Rank 4 must be 3-day ETA");
    assert_eq!(summary.urgent_stock[3].estimated_days_to_stockout, Some(3));

    // 3. Verify the fifth item is correct
    assert_eq!(summary.urgent_stock[4].product_id, "prod_p4", "Rank 5 must be 4-day ETA");
    assert_eq!(summary.urgent_stock[4].estimated_days_to_stockout, Some(4));

    // 4. Verify no sixth item appears (prod_p5 and prod_p6 are clamped out)
    assert!(
        !summary.urgent_stock.iter().any(|r| r.product_id == "prod_p5"),
        "prod_p5 must not appear in the top 5"
    );
    assert!(
        !summary.urgent_stock.iter().any(|r| r.product_id == "prod_p6"),
        "prod_p6 must not appear in the top 5"
    );
}
