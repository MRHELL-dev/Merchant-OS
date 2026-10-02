use desktop_lib::auth::{AuthService, PermissionKey, Role};
use desktop_lib::commands::{
    create_initial_admin_inner, get_daily_report_inner, AuthSession, CreateInitialAdminInput,
};
use desktop_lib::db::DatabaseManager;

use std::sync::atomic::{AtomicU64, Ordering};
static TEST_COUNTER: AtomicU64 = AtomicU64::new(700);

fn setup_test_db(name: &str) -> (DatabaseManager, std::path::PathBuf) {
    let count = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp_dir = std::env::temp_dir().join(format!(
        "merchant_daily_report_test_{}_{}_{}",
        name,
        std::process::id(),
        count
    ));
    let _ = std::fs::create_dir_all(&temp_dir);
    let db_path = temp_dir.join("test_daily_report.db");
    let db = DatabaseManager::open(&db_path).expect("Failed to open fresh test db");
    (db, temp_dir)
}

// ================================================================================================
// 1. PERMISSION ENFORCEMENT & SECURITY
// ================================================================================================

#[test]
fn test_01_reports_permission_enforcement() {
    let (db, _dir) = setup_test_db("perm");
    let session = AuthSession::default();

    // 1. Unauthenticated request must be rejected
    let unauth_res = get_daily_report_inner(&db, &session, "2026-10-02".to_string());
    assert!(unauth_res.is_err(), "Unauthenticated request must be rejected");

    // 2. Create Admin
    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "report_admin".to_string(),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("Create admin");

    let admin_identity = session.get_identity().expect("Admin identity");

    // 3. Admin creates Employee
    let emp_id = db
        .with_connection(|conn| {
            Ok(AuthService::create_employee(
                conn,
                &admin_identity,
                "cashier_dan",
                "DanPassword123!",
            )?)
        })
        .expect("Create employee");

    // 4. Employee without REPORTS permission must be rejected
    let emp_identity = db
        .with_connection(|conn| Ok(AuthService::authenticate(conn, "cashier_dan", "DanPassword123!")?))
        .expect("Authenticate employee");
    assert_eq!(emp_identity.role(), Role::Employee);
    session.set_identity(Some(emp_identity));

    let denied_res = get_daily_report_inner(&db, &session, "2026-10-02".to_string());
    assert!(denied_res.is_err(), "Employee without REPORTS permission must be denied");
    let err_msg = denied_res.unwrap_err();
    assert!(
        err_msg.contains("REPORTS") || err_msg.contains("Permission denied"),
        "Error message must specify REPORTS permission denial, got: {}",
        err_msg
    );

    // 5. Admin grants REPORTS permission to Employee
    db.with_connection(|conn| {
        Ok(AuthService::set_employee_permission(
            conn,
            &admin_identity,
            &emp_id,
            PermissionKey::Reports.as_str(),
            true,
        )?)
    })
    .expect("Grant permission");

    // Employee now allowed
    let allowed_res = get_daily_report_inner(&db, &session, "2026-10-02".to_string());
    assert!(allowed_res.is_ok(), "Employee with REPORTS permission must be allowed");

    // 6. Admin has unrestricted access without permission row
    session.set_identity(Some(admin_identity));
    let admin_res = get_daily_report_inner(&db, &session, "2026-10-02".to_string());
    assert!(admin_res.is_ok(), "Admin must have unrestricted access to reports");
}

// ================================================================================================
// 2. TARGET DATE FORMAT & BOUNDS VALIDATION
// ================================================================================================

#[test]
fn test_02_invalid_target_date_format_rejected() {
    let (db, _dir) = setup_test_db("format_val");
    let session = AuthSession::default();

    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "admin_fmt".to_string(),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("Create admin");

    // Test malformed strings
    assert!(get_daily_report_inner(&db, &session, "".to_string()).is_err());
    assert!(get_daily_report_inner(&db, &session, "2026/10/02".to_string()).is_err());
    assert!(get_daily_report_inner(&db, &session, "10-02-2026".to_string()).is_err());
    assert!(get_daily_report_inner(&db, &session, "2026-10-2".to_string()).is_err());
    assert!(get_daily_report_inner(&db, &session, "not-a-date".to_string()).is_err());
    assert!(get_daily_report_inner(&db, &session, "2026-13-01".to_string()).is_err()); // Month 13
    assert!(get_daily_report_inner(&db, &session, "2026-10-32".to_string()).is_err()); // Day 32

    // Valid date succeeds
    assert!(get_daily_report_inner(&db, &session, "2026-10-02".to_string()).is_ok());
}

// ================================================================================================
// 3. EMPTY DAY & ZERO-COST MARKUP EDGE CASE
// ================================================================================================

#[test]
fn test_03_empty_day_yields_zero_report_and_zero_cost_markup() {
    let (db, _dir) = setup_test_db("empty_day");
    let session = AuthSession::default();

    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "admin_empty".to_string(),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("Create admin");

    let report = get_daily_report_inner(&db, &session, "2026-10-02".to_string()).expect("Get daily report");

    assert_eq!(report.report_date, "2026-10-02");
    assert_eq!(report.total_selling_cents, 0);
    assert_eq!(report.total_cost_cents, 0);
    assert_eq!(report.markup_percentage, 0.0, "Zero cost must produce 0.0% markup without divide-by-zero");
    assert_eq!(report.paid_amount_cents, 0);
    assert_eq!(report.credit_amount_cents, 0);
    assert_eq!(report.credit_transaction_count, 0);
    assert!(report.top_sold_products.is_empty(), "Fewer than 5 sold products returns empty list");
    assert!(report.credit_transactions.is_empty());
}

// ================================================================================================
// 4. FULL DAILY REPORT ACCOUNTING, MARKUP %, AND ACCOUNTING INVARIANT
// ================================================================================================

#[test]
fn test_04_full_daily_report_accounting_markup_and_invariants() {
    let (db, _dir) = setup_test_db("accounting");
    let session = AuthSession::default();

    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "admin_acc".to_string(),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("Create admin");

    let admin_identity = session.get_identity().expect("Admin identity");
    let admin_id = admin_identity.user_id().to_string();
    let target_date = "2026-10-02";

    db.with_connection(|conn| {
        // Business & Category
        conn.execute(
            "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
             VALUES ('biz_1', 'Store A', '+919876543210', 'Main St', '2026-10-02T08:00:00Z', '2026-10-02T08:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO categories (id, name, slug, created_at)
             VALUES ('cat_1', 'Groceries', 'groceries', '2026-10-02T08:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
             VALUES ('cust_1', 'Amit Sharma', '+919811100001', 'Market St', 0, 1, '2026-10-02T08:00:00Z', '2026-10-02T08:00:00Z')",
            [],
        )?;

        // Products:
        // Product A: selling price ₹150 (15,000 cents), cost price ₹100 (10,000 cents)
        // Product B: selling price ₹80 (8,000 cents), cost price ₹50 (5,000 cents)
        conn.execute(
            "INSERT INTO products (id, business_id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, min_stock_level, is_active, created_at, updated_at)
             VALUES ('prod_a', 'biz_1', 'Basmati Rice 1kg', 'cat_1', 'kg', 'PACKAGED', 10000, 15000, 5000, 1, '2026-10-02T08:00:00Z', '2026-10-02T08:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO products (id, business_id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, min_stock_level, is_active, created_at, updated_at)
             VALUES ('prod_b', 'biz_1', 'Refined Sugar 1kg', 'cat_1', 'kg', 'PACKAGED', 5000, 8000, 5000, 1, '2026-10-02T08:00:00Z', '2026-10-02T08:00:00Z')",
            [],
        )?;

        // Sale 1 on target_date:
        // 2 kg Prod A = ₹300 (30,000 cents), cost = ₹200 (20,000 cents)
        // Paid = ₹300 (30,000 cents), Credit = ₹0
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_1', 'SALE-001', 'cust_1', 30000, 30000, 0, 'PAID', ?1, '2026-10-02T10:30:00Z', '2026-10-02T10:30:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_1', 'sale_1', 'prod_a', 2000, 15000, 10000, 30000)",
            [],
        )?;

        // Sale 2 on target_date:
        // 3 kg Prod B = ₹240 (24,000 cents), cost = ₹150 (15,000 cents)
        // Paid = ₹100 (10,000 cents), Credit = ₹140 (14,000 cents)
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_2', 'SALE-002', 'cust_1', 24000, 10000, 14000, 'PARTIAL', ?1, '2026-10-02T14:15:00Z', '2026-10-02T14:15:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_2', 'sale_2', 'prod_b', 3000, 8000, 5000, 24000)",
            [],
        )?;

        Ok(())
    })
    .expect("Seed test sales");

    let report = get_daily_report_inner(&db, &session, target_date.to_string()).expect("Get daily report");

    // Total Selling Value = 30,000 + 24,000 = 54,000 cents (₹540)
    assert_eq!(report.total_selling_cents, 54000);

    // Total Cost Value = 20,000 + 15,000 = 35,000 cents (₹350)
    assert_eq!(report.total_cost_cents, 35000);

    // Markup % = (54,000 - 35,000) / 35,000 * 100 = 19,000 / 35,000 * 100 = 54.2857%
    let expected_markup = (19000.0 / 35000.0) * 100.0;
    assert!((report.markup_percentage - expected_markup).abs() < 0.001);

    // Paid amount = 30,000 + 10,000 = 40,000 cents
    assert_eq!(report.paid_amount_cents, 40000);

    // Credit amount = 0 + 14,000 = 14,000 cents
    assert_eq!(report.credit_amount_cents, 14000);

    // ACCOUNTING INVARIANT: Paid + Credit == Total Selling
    assert_eq!(
        report.paid_amount_cents + report.credit_amount_cents,
        report.total_selling_cents,
        "Accounting Invariant Violation: Paid + Credit must equal Total Selling Value"
    );

    // Credit transaction count = 1 (only sale_2 has credit > 0)
    assert_eq!(report.credit_transaction_count, 1);
    assert_eq!(report.credit_transactions.len(), 1);
    assert_eq!(report.credit_transactions[0].customer_name, "Amit Sharma");
    assert_eq!(report.credit_transactions[0].credit_amount_cents, 14000);
}

// ================================================================================================
// 5. TOP 5 RANKED BY QUANTITY SOLD (NOT BY REVENUE) & CLAMPING
// ================================================================================================

#[test]
fn test_05_top_5_ranking_by_quantity_sold_not_revenue() {
    let (db, _dir) = setup_test_db("top5_rank");
    let session = AuthSession::default();

    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "admin_top5".to_string(),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("Create admin");

    let admin_identity = session.get_identity().expect("Admin identity");
    let admin_id = admin_identity.user_id().to_string();
    let target_date = "2026-10-02";

    // Create 7 products:
    // Product P_EXPENSIVE: Sold 1 unit @ ₹10,000 = ₹10,000 revenue (HIGH REVENUE, LOW QUANTITY = 1,000 millie)
    // Product P1: Sold 100 units = 100,000 millie
    // Product P2: Sold 80 units = 80,000 millie
    // Product P3: Sold 60 units = 60,000 millie
    // Product P4: Sold 40 units = 40,000 millie
    // Product P5: Sold 20 units = 20,000 millie
    // Product P6: Sold 10 units = 10,000 millie (must be clamped out)
    // P_EXPENSIVE has only 1,000 millie quantity, so it ranks 7th despite highest revenue!
    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO categories (id, name, slug, created_at)
             VALUES ('cat_1', 'Items', 'items', '2026-10-02')",
            [],
        )?;

        let products = [
            ("p_exp", "Expensive Saffron", 1000i64, 1000000i64), // 1 unit, ₹10,000
            ("p_1", "Salt 1kg", 100000, 2000),                  // 100 units, ₹20
            ("p_2", "Sugar 1kg", 80000, 4000),                  // 80 units, ₹40
            ("p_3", "Flour 1kg", 60000, 3000),                  // 60 units, ₹30
            ("p_4", "Tea 250g", 40000, 5000),                   // 40 units, ₹50
            ("p_5", "Biscuits", 20000, 1000),                   // 20 units, ₹10
            ("p_6", "Matchbox", 10000, 500),                    // 10 units, ₹5
        ];

        conn.execute(
            "INSERT INTO sales (id, sale_number, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_bulk', 'SALE-BULK', 2000000, 2000000, 0, 'PAID', ?1, '2026-10-02T16:00:00Z', '2026-10-02T16:00:00Z')",
            [&admin_id],
        )?;

        for (idx, (p_id, p_name, qty, price)) in products.iter().enumerate() {
            conn.execute(
                "INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
                 VALUES (?1, ?2, 'cat_1', 'pcs', 'PACKAGED', 100, ?3, 1, '2026-10-02', '2026-10-02')",
                rusqlite::params![p_id, p_name, price],
            )?;

            let total_cents = (*qty as i128 * *price as i128 / 1000) as i64;
            conn.execute(
                "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
                 VALUES (?1, 'sale_bulk', ?2, ?3, ?4, 100, ?5)",
                rusqlite::params![format!("si_{}", idx), p_id, qty, price, total_cents],
            )?;
        }

        Ok(())
    })
    .expect("Seed 7 products");

    let report = get_daily_report_inner(&db, &session, target_date.to_string()).expect("Get daily report");

    // Exactly 5 items returned (clamped)
    assert_eq!(
        report.top_sold_products.len(),
        5,
        "Must return exactly top 5 products when more than 5 products exist"
    );

    // Verify ordering is strictly by quantity sold descending:
    // Rank 1: p_1 (100,000 millie)
    assert_eq!(report.top_sold_products[0].product_id, "p_1");
    assert_eq!(report.top_sold_products[0].quantity_sold_millie, 100000);

    // Rank 2: p_2 (80,000 millie)
    assert_eq!(report.top_sold_products[1].product_id, "p_2");
    assert_eq!(report.top_sold_products[1].quantity_sold_millie, 80000);

    // Rank 3: p_3 (60,000 millie)
    assert_eq!(report.top_sold_products[2].product_id, "p_3");
    assert_eq!(report.top_sold_products[2].quantity_sold_millie, 60000);

    // Rank 4: p_4 (40,000 millie)
    assert_eq!(report.top_sold_products[3].product_id, "p_4");
    assert_eq!(report.top_sold_products[3].quantity_sold_millie, 40000);

    // Rank 5: p_5 (20,000 millie)
    assert_eq!(report.top_sold_products[4].product_id, "p_5");
    assert_eq!(report.top_sold_products[4].quantity_sold_millie, 20000);

    // High-revenue product 'p_exp' (only 1,000 millie) must NOT be in top 5!
    assert!(
        !report.top_sold_products.iter().any(|p| p.product_id == "p_exp"),
        "High revenue product with low volume must NOT rank in top 5 by quantity"
    );

    // 6th product 'p_6' must also be clamped out
    assert!(
        !report.top_sold_products.iter().any(|p| p.product_id == "p_6"),
        "6th product must be clamped out"
    );
}

// ================================================================================================
// 6. CREDIT TRANSACTION COUNT & DETAILS (NOT COUNTING INDIVIDUAL ITEMS)
// ================================================================================================

#[test]
fn test_06_credit_transactions_count_and_details() {
    let (db, _dir) = setup_test_db("credit_details");
    let session = AuthSession::default();

    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "admin_cred".to_string(),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("Create admin");

    let admin_identity = session.get_identity().expect("Admin identity");
    let admin_id = admin_identity.user_id().to_string();
    let target_date = "2026-10-02";

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO categories (id, name, slug, created_at)
             VALUES ('cat_1', 'Groceries', 'groceries', '2026-10-02')",
            [],
        )?;
        conn.execute(
            "INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
             VALUES ('prod_rice', 'Rice', 'cat_1', 'kg', 'PACKAGED', 5000, 8000, 1, '2026-10-02', '2026-10-02')",
            [],
        )?;
        conn.execute(
            "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
             VALUES ('cust_1', 'Suresh Patel', '+919811100002', 'Street 4', 0, 1, '2026-10-02', '2026-10-02')",
            [],
        )?;

        // Credit Sale 1: contains 3 separate line items, but is 1 SALE TRANSACTION
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_c1', 'INV-C1', 'cust_1', 30000, 10000, 20000, 'PARTIAL', ?1, '2026-10-02T11:00:00Z', '2026-10-02T11:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('item_c1_1', 'sale_c1', 'prod_rice', 1000, 8000, 5000, 8000),
                    ('item_c1_2', 'sale_c1', 'prod_rice', 1000, 8000, 5000, 8000),
                    ('item_c1_3', 'sale_c1', 'prod_rice', 1750, 8000, 5000, 14000)",
            [],
        )?;

        // Credit Sale 2: Walk-in customer (no customer_id) with partial credit
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_c2', 'INV-C2', NULL, 15000, 5000, 10000, 'PARTIAL', ?1, '2026-10-02T15:00:00Z', '2026-10-02T15:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('item_c2_1', 'sale_c2', 'prod_rice', 1875, 8000, 5000, 15000)",
            [],
        )?;

        // Cash Sale: Full payment, 0 credit
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_cash', 'INV-CASH', 'cust_1', 50000, 50000, 0, 'PAID', ?1, '2026-10-02T16:00:00Z', '2026-10-02T16:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('item_cash_1', 'sale_cash', 'prod_rice', 6250, 8000, 5000, 50000)",
            [],
        )?;

        Ok(())
    })
    .expect("Seed credit sales");

    let report = get_daily_report_inner(&db, &session, target_date.to_string()).expect("Get daily report");

    // Must be exactly 2 credit transactions (NOT 4 items)
    assert_eq!(
        report.credit_transaction_count, 2,
        "Credit transaction count must be count of credit sales, not items"
    );
    assert_eq!(report.credit_transactions.len(), 2);

    let detail_c1 = report.credit_transactions.iter().find(|c| c.sale_id == "sale_c1").expect("Detail for C1");
    assert_eq!(detail_c1.customer_name, "Suresh Patel");
    assert_eq!(detail_c1.credit_amount_cents, 20000);
    assert_eq!(detail_c1.total_amount_cents, 30000);
    assert!(!detail_c1.timestamp.is_empty());

    let detail_c2 = report.credit_transactions.iter().find(|c| c.sale_id == "sale_c2").expect("Detail for C2");
    assert_eq!(detail_c2.customer_name, "Walk-in Customer");
    assert_eq!(detail_c2.credit_amount_cents, 10000);
}

// ================================================================================================
// 7. CONFIRMED SALES ONLY (DRAFTS, RETURNS, CORRECTIONS EXCLUDED)
// ================================================================================================

#[test]
fn test_07_confirmed_sales_only_drafts_and_returns_excluded() {
    let (db, _dir) = setup_test_db("confirmed_only");
    let session = AuthSession::default();

    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "admin_conf".to_string(),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("Create admin");

    let admin_identity = session.get_identity().expect("Admin identity");
    let admin_id = admin_identity.user_id().to_string();
    let target_date = "2026-10-02";

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO categories (id, name, slug, created_at)
             VALUES ('cat_1', 'Groceries', 'groceries', '2026-10-02')",
            [],
        )?;
        conn.execute(
            "INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
             VALUES ('prod_1', 'Rice', 'cat_1', 'kg', 'PACKAGED', 5000, 10000, 1, '2026-10-02', '2026-10-02')",
            [],
        )?;

        // 1. One confirmed sale: ₹100 selling, ₹50 cost, ₹100 paid
        conn.execute(
            "INSERT INTO sales (id, sale_number, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_real', 'SALE-REAL', 10000, 10000, 0, 'PAID', ?1, '2026-10-02T12:00:00Z', '2026-10-02T12:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_real', 'sale_real', 'prod_1', 1000, 10000, 5000, 10000)",
            [],
        )?;

        // 2. Customer Order Draft: ₹500,000 (DRAFT - must be completely excluded!)
        conn.execute(
            "INSERT INTO customer_orders (id, order_number, user_id, status, notes, created_at, updated_at)
             VALUES ('ord_draft', 'ORD-DRAFT-99', ?1, 'DRAFT', 'Draft order', '2026-10-02T12:30:00Z', '2026-10-02T12:30:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO customer_order_items (id, order_id, product_id, quantity, unit_price_cents)
             VALUES ('coi_1', 'ord_draft', 'prod_1', 50000, 10000)",
            [],
        )?;

        // 3. Stock Movement / Return / Correction records (must NOT leak into sales report)
        conn.execute(
            "INSERT INTO stock_corrections (id, product_id, quantity_change, reason, note, admin_user_id, created_at)
             VALUES ('corr_1', 'prod_1', -5000, 'DAMAGED', 'Damaged goods', ?1, '2026-10-02T13:00:00Z')",
            [&admin_id],
        )?;

        Ok(())
    })
    .expect("Seed data");

    let report = get_daily_report_inner(&db, &session, target_date.to_string()).expect("Get daily report");

    // Only the confirmed sale must appear
    assert_eq!(report.total_selling_cents, 10000, "Draft customer orders must not inflate selling value");
    assert_eq!(report.total_cost_cents, 5000);
    assert_eq!(report.paid_amount_cents, 10000);
    assert_eq!(report.top_sold_products.len(), 1);
    assert_eq!(report.top_sold_products[0].quantity_sold_millie, 1000);
}

// ================================================================================================
// 8. TARGET DATE BOUNDARY, PREVIOUS DAY EXCLUSION, AND SYSTEMTIME COMPATIBILITY
// ================================================================================================

#[test]
fn test_08_target_date_boundary_and_previous_day_exclusion() {
    let (db, _dir) = setup_test_db("date_bounds");
    let session = AuthSession::default();

    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "admin_date".to_string(),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("Create admin");

    let admin_identity = session.get_identity().expect("Admin identity");
    let admin_id = admin_identity.user_id().to_string();
    let target_date = "2026-10-02";

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO categories (id, name, slug, created_at)
             VALUES ('cat_1', 'Items', 'items', '2026-10-01')",
            [],
        )?;
        conn.execute(
            "INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
             VALUES ('prod_x', 'Product X', 'cat_1', 'pcs', 'PACKAGED', 1000, 2000, 1, '2026-10-01', '2026-10-01')",
            [],
        )?;

        // 1. Sale on PREVIOUS DAY: 2026-10-01 (MUST BE EXCLUDED)
        conn.execute(
            "INSERT INTO sales (id, sale_number, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_prev', 'SALE-PREV', 50000, 50000, 0, 'PAID', ?1, '2026-10-01T23:59:59Z', '2026-10-01T23:59:59Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_prev', 'sale_prev', 'prod_x', 25000, 2000, 1000, 50000)",
            [],
        )?;

        // 2. Sale on TARGET DAY: 2026-10-02 (MUST BE INCLUDED)
        conn.execute(
            "INSERT INTO sales (id, sale_number, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_target', 'SALE-TARGET', 30000, 30000, 0, 'PAID', ?1, '2026-10-02T00:00:01Z', '2026-10-02T00:00:01Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_target', 'sale_target', 'prod_x', 15000, 2000, 1000, 30000)",
            [],
        )?;

        // 3. Sale on NEXT DAY: 2026-10-03 (MUST BE EXCLUDED)
        conn.execute(
            "INSERT INTO sales (id, sale_number, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_next', 'SALE-NEXT', 70000, 70000, 0, 'PAID', ?1, '2026-10-03T08:00:00Z', '2026-10-03T08:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_next', 'sale_next', 'prod_x', 35000, 2000, 1000, 70000)",
            [],
        )?;

        // 4. Sale on TARGET DAY with raw Rust SystemTime string (POSIX format for 2026-09-21)
        // SystemTime { tv_sec: 1789961731, tv_nsec: 0 } corresponds to 2026-09-21T03:35:31Z
        conn.execute(
            "INSERT INTO sales (id, sale_number, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_sys_posix', 'SALE-SYS', 12000, 12000, 0, 'PAID', ?1, 'SystemTime { tv_sec: 1789961731, tv_nsec: 0 }', 'SystemTime { tv_sec: 1789961731, tv_nsec: 0 }')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_sys', 'sale_sys_posix', 'prod_x', 6000, 2000, 1000, 12000)",
            [],
        )?;

        Ok(())
    })
    .expect("Seed boundary sales");

    // Report for 2026-10-02 must only include sale_target (30,000 cents)
    let rep_target = get_daily_report_inner(&db, &session, target_date.to_string()).expect("Report 2026-10-02");
    assert_eq!(rep_target.total_selling_cents, 30000);
    assert_eq!(rep_target.top_sold_products[0].quantity_sold_millie, 15000);

    // Report for 2026-10-01 must only include sale_prev (50,000 cents)
    let rep_prev = get_daily_report_inner(&db, &session, "2026-10-01".to_string()).expect("Report 2026-10-01");
    assert_eq!(rep_prev.total_selling_cents, 50000);
    assert_eq!(rep_prev.top_sold_products[0].quantity_sold_millie, 25000);

    // Report for 2026-09-21 must parse and match the SystemTime POSIX timestamp (12,000 cents)
    let rep_sys = get_daily_report_inner(&db, &session, "2026-09-21".to_string()).expect("Report 2026-09-21");
    assert_eq!(rep_sys.total_selling_cents, 12000);
    assert_eq!(rep_sys.top_sold_products[0].quantity_sold_millie, 6000);
}

// ================================================================================================
// 9. READ-ONLY SAFETY & OFFLINE LOCAL SQLITE OPERATION
// ================================================================================================

#[test]
fn test_09_read_only_safety_and_offline_operation() {
    let (db, _dir) = setup_test_db("readonly");
    let session = AuthSession::default();

    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "admin_ro".to_string(),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("Create admin");

    // 1. Capture baseline counts across all operational tables
    let (
        sales_count_before,
        items_count_before,
        inv_count_before,
        cust_count_before,
        supp_count_before,
        pur_count_before,
        exp_count_before,
        ord_count_before,
    ) = db
        .with_connection(|conn| {
            let sales: i64 = conn.query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))?;
            let items: i64 = conn.query_row("SELECT COUNT(*) FROM sale_items", [], |r| r.get(0))?;
            let inv: i64 = conn.query_row("SELECT COUNT(*) FROM inventory", [], |r| r.get(0))?;
            let cust: i64 = conn.query_row("SELECT COUNT(*) FROM customers", [], |r| r.get(0))?;
            let supp: i64 = conn.query_row("SELECT COUNT(*) FROM suppliers", [], |r| r.get(0))?;
            let pur: i64 = conn.query_row("SELECT COUNT(*) FROM purchases", [], |r| r.get(0))?;
            let exp: i64 = conn.query_row("SELECT COUNT(*) FROM expenses", [], |r| r.get(0))?;
            let ord: i64 = conn.query_row("SELECT COUNT(*) FROM customer_orders", [], |r| r.get(0))?;
            Ok((sales, items, inv, cust, supp, pur, exp, ord))
        })
        .expect("Capture baseline counts");

    // 2. Run report query OUTSIDE with_connection
    let _report = get_daily_report_inner(&db, &session, "2026-10-02".to_string()).expect("Get daily report");

    // 3. Verify zero mutations across all tables
    db.with_connection(|conn| {
        let sales_count_after: i64 = conn.query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))?;
        let items_count_after: i64 = conn.query_row("SELECT COUNT(*) FROM sale_items", [], |r| r.get(0))?;
        let inv_count_after: i64 = conn.query_row("SELECT COUNT(*) FROM inventory", [], |r| r.get(0))?;
        let cust_count_after: i64 = conn.query_row("SELECT COUNT(*) FROM customers", [], |r| r.get(0))?;
        let supp_count_after: i64 = conn.query_row("SELECT COUNT(*) FROM suppliers", [], |r| r.get(0))?;
        let pur_count_after: i64 = conn.query_row("SELECT COUNT(*) FROM purchases", [], |r| r.get(0))?;
        let exp_count_after: i64 = conn.query_row("SELECT COUNT(*) FROM expenses", [], |r| r.get(0))?;
        let ord_count_after: i64 = conn.query_row("SELECT COUNT(*) FROM customer_orders", [], |r| r.get(0))?;

        assert_eq!(sales_count_before, sales_count_after);
        assert_eq!(items_count_before, items_count_after);
        assert_eq!(inv_count_before, inv_count_after);
        assert_eq!(cust_count_before, cust_count_after);
        assert_eq!(supp_count_before, supp_count_after);
        assert_eq!(pur_count_before, pur_count_after);
        assert_eq!(exp_count_before, exp_count_after);
        assert_eq!(ord_count_before, ord_count_after);

        Ok(())
    })
    .expect("Verify zero mutations");
}
