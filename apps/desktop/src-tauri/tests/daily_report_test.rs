use desktop_lib::auth::{AuthService, PermissionKey, Role};
use desktop_lib::commands::{
    confirm_customer_return_inner, confirm_sale_inner, create_initial_admin_inner,
    get_daily_report_inner, get_daily_report_with_tz_inner, get_dashboard_summary_with_tz_inner,
    prepare_customer_return_inner, prepare_sale_inner, AuthSession, ConfirmCustomerReturnIpcInput,
    ConfirmSaleIpcInput, CreateInitialAdminInput, PrepareCustomerReturnIpcInput,
    PrepareSaleIpcInput, PreparedReturnCache, PreparedSaleCache, ReturnItemInput, SaleItemIpcInput,
};
use desktop_lib::db::time::current_local_date_for_offset;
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

// ================================================================================================
// 10. DAILY SALES SUMMARY: SALES OVERVIEW, PAYMENT METHODS & SETTLEMENT SEPARATION
// ================================================================================================

#[test]
fn test_10_daily_summary_sales_overview_and_payment_breakdown() {
    let (db, _dir) = setup_test_db("summary_payments");
    let session = AuthSession::default();
    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "admin_pay".to_string(),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("Create admin");
    let admin_id = session.get_identity().unwrap().user_id().to_string();

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO customers (id, name, phone, current_credit_cents, created_at, updated_at)
             VALUES ('cust_pay_1', 'Ramesh Store', '9990001111', 2000, '2026-11-29T00:00:00Z', '2026-11-29T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO products (id, name, unit, cost_price_cents, selling_price_cents, created_at, updated_at)
             VALUES ('prod_pay_1', 'Cooking Oil 1L', 'L', 12000, 15000, '2026-11-29T00:00:00Z', '2026-11-29T00:00:00Z')",
            [],
        )?;

        // Sale 1: Cash 150.00 (1 qty)
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_pay_1', 'S-PAY-1', NULL, 15000, 15000, 0, 'PAID', ?1, '2026-11-29T06:00:00Z', '2026-11-29T06:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_pay_1', 'sale_pay_1', 'prod_pay_1', 1000, 15000, 12000, 15000)",
            [],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, notes, created_at)
             VALUES ('pmt_pay_1', 'CUSTOMER_SALE', 'SALE', 'sale_pay_1', 15000, 'CASH', ?1, NULL, '2026-11-29T06:00:00Z')",
            [&admin_id],
        )?;

        // Sale 2: UPI 100.00 partial + 50.00 Credit (1 qty)
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_pay_2', 'S-PAY-2', 'cust_pay_1', 15000, 10000, 5000, 'PARTIAL', ?1, '2026-11-29T08:00:00Z', '2026-11-29T08:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_pay_2', 'sale_pay_2', 'prod_pay_1', 1000, 15000, 12000, 15000)",
            [],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, notes, created_at)
             VALUES ('pmt_pay_2', 'CUSTOMER_SALE', 'SALE', 'sale_pay_2', 10000, 'UPI', ?1, NULL, '2026-11-29T08:00:00Z')",
            [&admin_id],
        )?;

        // Sale 3: Bank Transfer 300.00 (2 qty)
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_pay_3', 'S-PAY-3', NULL, 30000, 30000, 0, 'PAID', ?1, '2026-11-29T10:00:00Z', '2026-11-29T10:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_pay_3', 'sale_pay_3', 'prod_pay_1', 2000, 15000, 12000, 30000)",
            [],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, notes, created_at)
             VALUES ('pmt_pay_3', 'CUSTOMER_SALE', 'SALE', 'sale_pay_3', 30000, 'BANK_TRANSFER', ?1, NULL, '2026-11-29T10:00:00Z')",
            [&admin_id],
        )?;

        // Separate Khata credit settlement on same day (must NOT inflate day's gross/collected sales)
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, notes, created_at)
             VALUES ('pmt_settle_1', 'CUSTOMER_CREDIT_SETTLEMENT', 'CUSTOMER', 'cust_pay_1', 2000, 'CASH', ?1, 'Khata settlement', '2026-11-29T11:00:00Z')",
            [&admin_id],
        )?;

        Ok(())
    })
    .expect("Insert payment breakdown fixture");

    let report = get_daily_report_with_tz_inner(
        &db,
        &session,
        "2026-11-29".to_string(),
        Some(330),
    )
    .expect("Get daily summary");

    assert_eq!(report.completed_sales_count, 3);
    assert_eq!(report.total_selling_cents, 60000);
    assert_eq!(report.total_items_sold_millie, 4000);
    assert_eq!(report.average_transaction_value_cents, 20000);

    // No double counting across sales.paid_amount_cents vs payments rows
    assert_eq!(report.cash_received_cents, 15000);
    assert_eq!(report.upi_received_cents, 10000);
    assert_eq!(report.bank_card_received_cents, 30000);
    assert_eq!(report.other_payments_cents, 0);
    assert_eq!(report.total_collected_cents, 55000);
    assert_eq!(report.paid_amount_cents, 55000);
    assert_eq!(report.credit_amount_cents, 5000);
    assert_eq!(report.credit_settlements_collected_cents, 2000);
    assert_eq!(
        report.paid_amount_cents + report.credit_amount_cents,
        report.total_selling_cents
    );
}

// ================================================================================================
// 11. DAILY SALES SUMMARY: CUSTOMER RETURNS, REFUNDS & SUPPLIER RETURN EXCLUSION
// ================================================================================================

#[test]
fn test_11_daily_summary_returns_refunds_and_supplier_return_exclusion() {
    let (db, _dir) = setup_test_db("summary_returns");
    let session = AuthSession::default();
    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "admin_ret".to_string(),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("Create admin");
    let admin_id = session.get_identity().unwrap().user_id().to_string();

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO suppliers (id, name, phone, current_outstanding_cents, created_at, updated_at)
             VALUES ('sup_ret_1', 'Metro Wholesale', '8887776666', 0, '2026-11-28T00:00:00Z', '2026-11-28T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO products (id, name, unit, cost_price_cents, selling_price_cents, created_at, updated_at)
             VALUES ('prod_ret_1', 'Tea Powder 500g', 'pack', 10000, 14000, '2026-11-28T00:00:00Z', '2026-11-28T00:00:00Z')",
            [],
        )?;

        // Confirmed sale for 420.00 (42000 cents)
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_ret_1', 'S-RET-1', NULL, 42000, 42000, 0, 'PAID', ?1, '2026-11-29T05:00:00Z', '2026-11-29T05:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_ret_1', 'sale_ret_1', 'prod_ret_1', 3000, 14000, 10000, 42000)",
            [],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, notes, created_at)
             VALUES ('pmt_ret_sale_1', 'CUSTOMER_SALE', 'SALE', 'sale_ret_1', 42000, 'CASH', ?1, NULL, '2026-11-29T05:00:00Z')",
            [&admin_id],
        )?;

        // Customer return of 1 pack (140.00) with 140.00 cash refund payout
        conn.execute(
            "INSERT INTO returns (id, return_number, return_type, reference_id, customer_id, supplier_id, total_amount_cents, reason, admin_user_id, created_at)
             VALUES ('cret_1', 'RET-C-1', 'CUSTOMER_RETURN', 'sale_ret_1', NULL, NULL, 14000, 'Opened seal', ?1, '2026-11-29T07:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, notes, created_at)
             VALUES ('pmt_cret_1', 'CUSTOMER_RETURN_REFUND', 'RETURN', 'cret_1', 14000, 'CASH', ?1, 'Cash refund', '2026-11-29T07:00:00Z')",
            [&admin_id],
        )?;

        // Supplier return on the SAME day (999.00) -> MUST BE EXCLUDED from customer returns and net sales
        conn.execute(
            "INSERT INTO returns (id, return_number, return_type, reference_id, customer_id, supplier_id, total_amount_cents, reason, admin_user_id, created_at)
             VALUES ('sret_1', 'RET-S-1', 'SUPPLIER_RETURN', NULL, NULL, 'sup_ret_1', 99900, 'Expired batch', ?1, '2026-11-29T09:00:00Z')",
            [&admin_id],
        )?;

        Ok(())
    })
    .expect("Insert returns fixture");

    let report = get_daily_report_with_tz_inner(
        &db,
        &session,
        "2026-11-29".to_string(),
        Some(330),
    )
    .expect("Get daily summary with returns");

    assert_eq!(report.total_selling_cents, 42000);
    assert_eq!(report.customer_returns_count, 1);
    assert_eq!(report.customer_returns_cents, 14000);
    assert_eq!(report.customer_refunds_cents, 14000);
    assert_eq!(report.net_sales_cents, 28000);
}

// ================================================================================================
// 12. DAILY SALES SUMMARY: GROSS MARGIN VS MARKUP & MISSING HISTORICAL COST HANDLING
// ================================================================================================

#[test]
fn test_12_daily_summary_gross_margin_vs_markup_and_missing_cost() {
    let (db, _dir) = setup_test_db("summary_margin");
    let session = AuthSession::default();
    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "admin_margin".to_string(),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("Create admin");
    let admin_id = session.get_identity().unwrap().user_id().to_string();

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO products (id, name, unit, cost_price_cents, selling_price_cents, created_at, updated_at)
             VALUES ('prod_m_ok', 'Ghee 1L', 'L', 7500, 10000, '2026-11-28T00:00:00Z', '2026-11-28T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO products (id, name, unit, cost_price_cents, selling_price_cents, created_at, updated_at)
             VALUES ('prod_m_missing', 'Loose Pulse', 'kg', 0, 12000, '2026-11-28T00:00:00Z', '2026-11-28T00:00:00Z')",
            [],
        )?;

        // Day A: reliable historical costs (Selling 10000, Cost 7500 -> Margin = 25.0%, Markup = 33.33%)
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_m_a', 'S-MA', NULL, 10000, 10000, 0, 'PAID', ?1, '2026-11-28T10:00:00Z', '2026-11-28T10:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_m_a', 'sale_m_a', 'prod_m_ok', 1000, 10000, 7500, 10000)",
            [],
        )?;

        // Day B: includes an item with missing historical cost (cost_price_cents = 0)
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_m_b', 'S-MB', NULL, 22000, 22000, 0, 'PAID', ?1, '2026-11-29T10:00:00Z', '2026-11-29T10:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_m_b1', 'sale_m_b', 'prod_m_ok', 1000, 10000, 7500, 10000)",
            [],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_m_b2', 'sale_m_b', 'prod_m_missing', 1000, 12000, 0, 12000)",
            [],
        )?;

        Ok(())
    })
    .expect("Insert margin fixture");

    let rep_a = get_daily_report_with_tz_inner(&db, &session, "2026-11-28".to_string(), Some(330))
        .expect("Report Day A");
    assert!(rep_a.has_reliable_cost);
    let gm_a = rep_a.gross_margin_percentage.expect("Reliable gross margin");
    assert!((gm_a - 25.0).abs() < 0.01, "Expected 25.0% margin, got {}", gm_a);
    assert!((rep_a.markup_percentage - 33.3333).abs() < 0.05);
    assert_eq!(rep_a.top_sold_products[0].unit_selling_price_cents, 10000);
    assert!(rep_a.top_sold_products[0].has_reliable_cost);
    assert!((rep_a.top_sold_products[0].margin_percentage.unwrap() - 25.0).abs() < 0.01);

    let rep_b = get_daily_report_with_tz_inner(&db, &session, "2026-11-29".to_string(), Some(330))
        .expect("Report Day B");
    assert!(!rep_b.has_reliable_cost, "Overall margin unreliable when any item lacks historical cost");
    assert_eq!(rep_b.gross_margin_percentage, None);

    let item_ok = rep_b
        .top_sold_products
        .iter()
        .find(|p| p.product_id == "prod_m_ok")
        .unwrap();
    let item_missing = rep_b
        .top_sold_products
        .iter()
        .find(|p| p.product_id == "prod_m_missing")
        .unwrap();
    assert!(item_ok.has_reliable_cost);
    assert!((item_ok.margin_percentage.unwrap() - 25.0).abs() < 0.01);
    assert!(!item_missing.has_reliable_cost);
    assert_eq!(item_missing.margin_percentage, None);
    assert_eq!(item_missing.unit_selling_price_cents, 12000);
}

// ================================================================================================
// 13. DAILY SALES SUMMARY: IST MIDNIGHT BOUNDARIES & LEGACY TIMESTAMPS
// ================================================================================================

#[test]
fn test_13_daily_summary_ist_timezone_and_legacy_timestamps() {
    let (db, _dir) = setup_test_db("summary_ist_tz");
    let session = AuthSession::default();
    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "admin_ist".to_string(),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("Create admin");
    let admin_id = session.get_identity().unwrap().user_id().to_string();

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO products (id, name, unit, cost_price_cents, selling_price_cents, created_at, updated_at)
             VALUES ('prod_ist_1', 'Atta 5kg', 'bag', 20000, 25000, '2026-11-28T00:00:00Z', '2026-11-28T00:00:00Z')",
            [],
        )?;

        // 2026-11-29T18:29:59Z == 2026-11-29 23:59:59 IST -> belongs to 2026-11-29 IST
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_ist_29', 'S-IST-29', NULL, 25000, 25000, 0, 'PAID', ?1, '2026-11-29T18:29:59Z', '2026-11-29T18:29:59Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_ist_29', 'sale_ist_29', 'prod_ist_1', 1000, 25000, 20000, 25000)",
            [],
        )?;

        // 2026-11-29T18:30:01Z == 2026-11-30 00:00:01 IST -> belongs to 2026-11-30 IST!
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_ist_30', 'S-IST-30', NULL, 50000, 50000, 0, 'PAID', ?1, '2026-11-29T18:30:01Z', '2026-11-29T18:30:01Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_ist_30', 'sale_ist_30', 'prod_ist_1', 2000, 25000, 20000, 50000)",
            [],
        )?;

        // Legacy SystemTime { tv_sec: 1796013000 } == 2026-11-30T04:30:00Z == 2026-11-30 10:00:00 IST
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_ist_sys', 'S-IST-SYS', NULL, 25000, 25000, 0, 'PAID', ?1, 'SystemTime { tv_sec: 1796013000, tv_nsec: 0 }', 'SystemTime { tv_sec: 1796013000, tv_nsec: 0 }')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_ist_sys', 'sale_ist_sys', 'prod_ist_1', 1000, 25000, 20000, 25000)",
            [],
        )?;

        Ok(())
    })
    .expect("Insert IST timezone fixture");

    let rep_29_ist = get_daily_report_with_tz_inner(&db, &session, "2026-11-29".to_string(), Some(330))
        .expect("Report 2026-11-29 IST");
    assert_eq!(rep_29_ist.completed_sales_count, 1);
    assert_eq!(rep_29_ist.total_selling_cents, 25000);

    let rep_30_ist = get_daily_report_with_tz_inner(&db, &session, "2026-11-30".to_string(), Some(330))
        .expect("Report 2026-11-30 IST");
    assert_eq!(rep_30_ist.completed_sales_count, 2);
    assert_eq!(rep_30_ist.total_selling_cents, 75000);
    assert_eq!(rep_30_ist.total_items_sold_millie, 3000);
}

// ================================================================================================
// 14. END-TO-END OFFLINE POS SALE + CUSTOMER RETURN -> DAILY SALES SUMMARY
// ================================================================================================

#[test]
fn test_14_offline_pos_sale_and_return_flow_reflects_in_daily_summary() {
    let (db, _dir) = setup_test_db("summary_e2e");
    let session = AuthSession::default();
    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: "admin_e2e".to_string(),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("Create admin");

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO products (id, name, unit, cost_price_cents, selling_price_cents, created_at, updated_at)
             VALUES ('prod_e2e_1', 'Dairy Milk Pack', 'pcs', 3000, 5000, '2026-11-01T00:00:00Z', '2026-11-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at)
             VALUES ('inv_e2e_1', 'prod_e2e_1', 20000, '2026-11-01T00:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .expect("Seed inventory");

    let sale_cache = PreparedSaleCache::default();
    let return_cache = PreparedReturnCache::default();

    // 1. Offline Cash sale of 2 pcs (10000 cents)
    let prep_cash = prepare_sale_inner(
        &db,
        &session,
        &sale_cache,
        PrepareSaleIpcInput {
            customer_id: None,
            items: vec![SaleItemIpcInput {
                product_id: "prod_e2e_1".to_string(),
                quantity: 2000,
            }],
            settlement_mode: "PAID".to_string(),
            payment_method: Some("CASH".to_string()),
        },
    )
    .expect("Prepare cash sale");
    let cash_receipt = confirm_sale_inner(
        &db,
        &session,
        &sale_cache,
        ConfirmSaleIpcInput {
            preparation_token: prep_cash.preparation_token,
        },
    )
    .expect("Confirm cash sale");

    // 2. Offline UPI sale of 1 pc (5000 cents)
    let prep_upi = prepare_sale_inner(
        &db,
        &session,
        &sale_cache,
        PrepareSaleIpcInput {
            customer_id: None,
            items: vec![SaleItemIpcInput {
                product_id: "prod_e2e_1".to_string(),
                quantity: 1000,
            }],
            settlement_mode: "PAID".to_string(),
            payment_method: Some("UPI".to_string()),
        },
    )
    .expect("Prepare UPI sale");
    confirm_sale_inner(
        &db,
        &session,
        &sale_cache,
        ConfirmSaleIpcInput {
            preparation_token: prep_upi.preparation_token,
        },
    )
    .expect("Confirm UPI sale");

    // 3. Offline Customer return of 1 pc (5000 cents cash refund)
    let prep_ret = prepare_customer_return_inner(
        &db,
        &session,
        &return_cache,
        PrepareCustomerReturnIpcInput {
            customer_id: None,
            reference_sale_id: Some(cash_receipt.sale_id),
            items: vec![ReturnItemInput {
                product_id: "prod_e2e_1".to_string(),
                quantity: 1000,
                notes: None,
            }],
            reason: "Defective".to_string(),
            refund_payment_method: Some("CASH".to_string()),
        },
    )
    .expect("Prepare return");
    confirm_customer_return_inner(
        &db,
        &session,
        &return_cache,
        ConfirmCustomerReturnIpcInput {
            preparation_token: prep_ret.preparation_token,
        },
    )
    .expect("Confirm return");

    let today_ist = current_local_date_for_offset(330);
    let summary = get_daily_report_with_tz_inner(&db, &session, today_ist, Some(330))
        .expect("Query Daily Summary after offline POS & return");

    assert_eq!(summary.completed_sales_count, 2);
    assert_eq!(summary.total_selling_cents, 15000);
    assert_eq!(summary.total_items_sold_millie, 3000);
    assert_eq!(summary.average_transaction_value_cents, 7500);
    assert_eq!(summary.cash_received_cents, 10000);
    assert_eq!(summary.upi_received_cents, 5000);
    assert_eq!(summary.total_collected_cents, 15000);
    assert_eq!(summary.customer_returns_count, 1);
    assert_eq!(summary.customer_returns_cents, 5000);
    assert_eq!(summary.customer_refunds_cents, 5000);
    assert_eq!(summary.net_sales_cents, 10000);
    assert!(summary.has_reliable_cost);
    assert!((summary.gross_margin_percentage.unwrap() - 40.0).abs() < 0.01);

    // Dashboard Today's Sales KPI in IST also reflects the exact same 2 sales & 15000 cents
    let dash = get_dashboard_summary_with_tz_inner(&db, &session, Some(330))
        .expect("Dashboard IST summary");
    assert_eq!(dash.today_sales.total_sales_count, 2);
    assert_eq!(dash.today_sales.total_sales_cents, 15000);
}
