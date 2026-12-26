use desktop_lib::auth::{AuthService, PermissionKey, Role};
use desktop_lib::commands::{
    confirm_customer_payment_inner, confirm_customer_return_inner, confirm_expense_inner,
    confirm_purchase_inner, confirm_sale_inner, confirm_supplier_payment_inner,
    confirm_supplier_return_inner, create_initial_admin_inner, get_daily_report_with_tz_inner,
    prepare_customer_payment_inner,
    prepare_customer_return_inner, prepare_expense_inner, prepare_purchase_inner,
    prepare_sale_inner, prepare_supplier_payment_inner, prepare_supplier_return_inner,
    AuthSession, ConfirmCustomerPaymentIpcInput, ConfirmCustomerReturnIpcInput,
    ConfirmExpenseIpcInput, ConfirmPurchaseIpcInput, ConfirmSaleIpcInput,
    ConfirmSupplierPaymentIpcInput, ConfirmSupplierReturnIpcInput, CreateInitialAdminInput,
    PrepareCustomerPaymentIpcInput, PrepareCustomerReturnIpcInput, PrepareExpenseIpcInput,
    PreparePurchaseIpcInput, PrepareSaleIpcInput, PrepareSupplierPaymentIpcInput,
    PrepareSupplierReturnIpcInput, PreparedCustomerPaymentCache, PreparedExpenseCache,
    PreparedPurchaseCache, PreparedReturnCache, PreparedSaleCache, PreparedSupplierPaymentCache,
    PurchaseItemIpcInput, ReturnItemInput, SaleItemIpcInput,
};
use desktop_lib::db::DatabaseManager;
use desktop_lib::reports::{
    get_report_expense_details_with_tz_inner, get_reports_analytics_inner,
    get_reports_analytics_with_tz_inner,
};

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

static TEST_COUNTER: AtomicU64 = AtomicU64::new(100);

fn setup_test_db(name: &str) -> (DatabaseManager, std::path::PathBuf) {
    let count = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp_dir = std::env::temp_dir().join(format!(
        "merchant_reports_analytics_{}_{}_{}",
        name,
        std::process::id(),
        count
    ));
    let _ = std::fs::create_dir_all(&temp_dir);
    let db_path = temp_dir.join("test_reports.db");
    let db = DatabaseManager::open(&db_path).expect("open test db");
    (db, temp_dir)
}

fn setup_admin(db: &DatabaseManager, session: &AuthSession) -> String {
    create_initial_admin_inner(
        db,
        session,
        CreateInitialAdminInput {
            username: "rep_admin".to_string(),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("create admin");
    session.get_identity().expect("admin identity").user_id().to_string()
}

#[test]
fn test_01_reports_analytics_rbac_and_calendar_validation() {
    let (db, _dir) = setup_test_db("rbac_cal");
    let session = AuthSession::default();

    // Unauthenticated rejected
    assert!(get_reports_analytics_inner(
        &db,
        &session,
        "2026-10-01".to_string(),
        "2026-10-01".to_string(),
        None
    )
    .is_err());

    setup_admin(&db, &session);
    let admin_id = session.get_identity().unwrap();

    let emp_id = db
        .with_connection(|conn| {
            Ok(AuthService::create_employee(
                conn,
                &admin_id,
                "cashier_rep",
                "CashierPass123!",
            )?)
        })
        .expect("create employee");

    let emp_ident = db
        .with_connection(|conn| Ok(AuthService::authenticate(conn, "cashier_rep", "CashierPass123!")?))
        .expect("auth employee");
    assert_eq!(emp_ident.role(), Role::Employee);
    session.set_identity(Some(emp_ident));

    // Employee without REPORTS denied
    assert!(get_reports_analytics_inner(
        &db,
        &session,
        "2026-10-01".to_string(),
        "2026-10-01".to_string(),
        None
    )
    .is_err());

    // Grant REPORTS
    db.with_connection(|conn| {
        Ok(AuthService::set_employee_permission(
            conn,
            &admin_id,
            &emp_id,
            PermissionKey::Reports.as_str(),
            true,
        )?)
    })
    .expect("grant REPORTS");

    assert!(get_reports_analytics_inner(
        &db,
        &session,
        "2026-10-01".to_string(),
        "2026-10-01".to_string(),
        None
    )
    .is_ok());

    // Invalid Gregorian calendar dates & ranges
    assert!(get_reports_analytics_inner(
        &db,
        &session,
        "2026-02-29".to_string(),
        "2026-02-29".to_string(),
        None
    )
    .is_err()); // 2026 is not a leap year
    assert!(get_reports_analytics_inner(
        &db,
        &session,
        "2026-04-31".to_string(),
        "2026-04-31".to_string(),
        None
    )
    .is_err()); // April has 30 days
    assert!(get_reports_analytics_inner(
        &db,
        &session,
        "2026-10-05".to_string(),
        "2026-10-01".to_string(),
        None
    )
    .is_err()); // start > end
    assert!(get_reports_analytics_inner(
        &db,
        &session,
        "2024-02-29".to_string(),
        "2024-02-29".to_string(),
        None
    )
    .is_ok()); // 2024 is a leap year
}

#[test]
fn test_02_reconciliation_fixture_day_a_complete_accounting() {
    let (db, _dir) = setup_test_db("fixture_a");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO categories (id, name, slug, created_at) VALUES ('cat_1', 'Staples', 'staples', '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO customers (id, name, phone, current_credit_cents, is_active, created_at, updated_at)
             VALUES ('cust_a', 'Ramesh', '+919900000001', 10000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO suppliers (id, name, phone, current_outstanding_cents, is_active, created_at, updated_at)
             VALUES ('supp_a', 'Metro Wholesale', '+919900000002', 50000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
            [],
        )?;
        // Prod A: cost ₹100 (10000), sell ₹150 (15000)
        conn.execute(
            "INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
             VALUES ('prod_a', 'Rice 1kg', 'cat_1', 'kg', 'PACKAGED', 10000, 15000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
            [],
        )?;
        // Prod B: cost ₹40 (4000), sell ₹60 (6000)
        conn.execute(
            "INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
             VALUES ('prod_b', 'Sugar 1kg', 'cat_1', 'kg', 'PACKAGED', 4000, 6000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at) VALUES ('inv_a', 'prod_a', 50000, '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at) VALUES ('inv_b', 'prod_b', 50000, '2026-10-01T00:00:00Z')",
            [],
        )?;

        // Sale 1: 4 kg Rice = ₹600 (60000), cost ₹400 (40000). Paid ₹600 CASH.
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('s1', 'S-001', NULL, 60000, 60000, 0, 'PAID', ?1, '2026-10-05T10:00:00Z', '2026-10-05T10:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si1', 's1', 'prod_a', 4000, 15000, 10000, 60000)",
            [],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('p_s1', 'CUSTOMER_SALE', 'SALE', 's1', 60000, 'CASH', ?1, '2026-10-05T10:00:00Z')",
            [&admin_id],
        )?;

        // Sale 2: 5 kg Sugar = ₹300 (30000), cost ₹200 (20000). Paid ₹100 UPI, Credit ₹200.
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('s2', 'S-002', 'cust_a', 30000, 10000, 20000, 'PARTIAL', ?1, '2026-10-05T11:00:00Z', '2026-10-05T11:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si2', 's2', 'prod_b', 5000, 6000, 4000, 30000)",
            [],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('p_s2', 'CUSTOMER_SALE', 'SALE', 's2', 10000, 'UPI', ?1, '2026-10-05T11:00:00Z')",
            [&admin_id],
        )?;

        // Customer Return (linked to s1): 1 kg Rice = ₹150 (15000), cost ₹100 (10000), cash refund ₹150.
        conn.execute(
            "INSERT INTO returns (id, return_number, return_type, reference_id, customer_id, total_amount_cents, reason, admin_user_id, created_at)
             VALUES ('ret_c1', 'RET-C1', 'CUSTOMER_RETURN', 's1', 'cust_a', 15000, 'Damaged', ?1, '2026-10-05T12:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents)
             VALUES ('ri_c1', 'ret_c1', 'prod_a', 1000, 15000, 15000)",
            [],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('p_ret1', 'CUSTOMER_RETURN_REFUND', 'RETURN', 'ret_c1', 15000, 'CASH', ?1, '2026-10-05T12:00:00Z')",
            [&admin_id],
        )?;

        // Khata Settlement: ₹50 (5000) via UPI
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('p_khata1', 'CUSTOMER_CREDIT_SETTLEMENT', 'CUSTOMER', 'cust_a', 5000, 'UPI', ?1, '2026-10-05T13:00:00Z')",
            [&admin_id],
        )?;

        // Purchase: ₹400 (40000), paid ₹250 BANK_TRANSFER, credit ₹150
        conn.execute(
            "INSERT INTO purchases (id, purchase_number, supplier_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_method, user_id, purchase_date, created_at)
             VALUES ('pur_1', 'PUR-001', 'supp_a', 40000, 25000, 15000, 'BANK_TRANSFER', ?1, '2026-10-05T14:00:00Z', '2026-10-05T14:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('p_pur1', 'PURCHASE_PAYMENT', 'PURCHASE', 'pur_1', 25000, 'BANK_TRANSFER', ?1, '2026-10-05T14:00:00Z')",
            [&admin_id],
        )?;

        // Supplier Settlement: ₹100 (10000) CASH
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('p_supp1', 'SUPPLIER_DUES_SETTLEMENT', 'SUPPLIER', 'supp_a', 10000, 'CASH', ?1, '2026-10-05T15:00:00Z')",
            [&admin_id],
        )?;

        // Expense: ₹75 (7500) RENT
        conn.execute(
            "INSERT INTO expenses (id, expense_name, amount_cents, category, expense_date, user_id, created_at)
             VALUES ('exp_1', 'Shop Rent', 7500, 'RENT', '2026-10-05 16:00', ?1, '2026-10-05T16:00:00Z')",
            [&admin_id],
        )?;

        Ok(())
    })
    .expect("seed fixture A");

    let rep = get_reports_analytics_inner(
        &db,
        &session,
        "2026-10-05".to_string(),
        "2026-10-05".to_string(),
        Some(false),
    )
    .expect("get report");

    // Sales
    assert_eq!(rep.sales.completed_sales_count, 2);
    assert_eq!(rep.sales.gross_sales_cents, 90000);
    assert_eq!(rep.sales.paid_at_sale_cents, 70000);
    assert_eq!(rep.sales.credit_extended_cents, 20000);
    assert_eq!(rep.sales.customer_returns_cents, 15000);
    assert_eq!(rep.sales.linked_customer_returns_count, 1);
    assert_eq!(rep.sales.customer_return_refunds_cents, 15000);
    assert_eq!(rep.sales.net_sales_cents, 75000); // 900 - 150 = 750
    assert!(rep.sales.sales_split_balanced);

    // Collections
    assert_eq!(rep.collections.sale_payments_cash_cents, 60000);
    assert_eq!(rep.collections.sale_payments_upi_cents, 10000);
    assert_eq!(rep.collections.total_credit_settlements_cents, 5000);
    assert_eq!(rep.collections.total_inflows_cents, 75000); // 700 + 50 = 750

    // Purchases
    assert_eq!(rep.purchases_and_payables.total_purchases_cents, 40000);
    assert_eq!(rep.purchases_and_payables.paid_at_purchase_cents, 25000);
    assert_eq!(rep.purchases_and_payables.supplier_settlements_cents, 10000);
    assert_eq!(rep.purchases_and_payables.total_purchase_outflows_cents, 35000);

    // Expenses
    assert_eq!(rep.expenses.expenses_count, 1);
    assert_eq!(rep.expenses.total_expenses_cents, 7500);

    // Profitability: Gross COGS = 60000, Returned COGS = 10000, Net COGS = 50000
    // Gross Profit = 75000 - 50000 = 25000 (₹250)
    // Operating Profit = 25000 - 7500 = 17500 (₹175)
    assert!(rep.profitability.has_reliable_cost);
    assert_eq!(rep.profitability.gross_cogs_cents, Some(60000));
    assert_eq!(rep.profitability.returned_cogs_cents, Some(10000));
    assert_eq!(rep.profitability.net_cogs_cents, Some(50000));
    assert_eq!(rep.profitability.gross_profit_cents, Some(25000));
    assert_eq!(rep.profitability.operating_profit_cents, Some(17500));

    // Cash Movement (F04 honest classification):
    // Inflows = 70000 + 5000 = 75000 (Cash 60000, Non-Cash 15000, Unclassified 0)
    // Outflows = 25000 (bank pur) + 10000 (cash supp) + 15000 (cash ref) + 7500 (unclassified exp) = 57500
    // Net Recorded Movement = 75000 - 57500 = +17500
    assert_eq!(rep.cash_movement.total_inflows_cents, 75000);
    assert_eq!(rep.cash_movement.total_outflows_cents, 57500);
    assert_eq!(rep.cash_movement.net_cash_movement_cents, 17500);
    // Known Cash Movement = Cash In (60000) - Confirmed Cash Out (10000 supp + 15000 ref = 25000) = 35000!
    // Unclassified Outflows = 7500 (expense with unknown payment channel).
    assert_eq!(rep.cash_movement.confirmed_cash_inflows_cents, 60000);
    assert_eq!(rep.cash_movement.confirmed_cash_outflows_cents, 25000);
    assert_eq!(rep.cash_movement.cash_only_net_movement_cents, 35000);
    assert_eq!(rep.cash_movement.unclassified_outflows_cents, 7500);
    assert!(!rep.cash_movement.is_cash_classification_complete);
}

#[test]
fn test_03_reconciliation_fixture_divergent_operating_profit_vs_cashflow() {
    let (db, _dir) = setup_test_db("fixture_div");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO categories (id, name, slug, created_at) VALUES ('cat_1', 'General', 'general', '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO customers (id, name, phone, current_credit_cents, is_active, created_at, updated_at)
             VALUES ('cust_1', 'Credit Buyer', '+919900000010', 100000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO suppliers (id, name, phone, current_outstanding_cents, is_active, created_at, updated_at)
             VALUES ('supp_1', 'Big Supplier', '+919900000011', 200000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
             VALUES ('prod_1', 'Ghee 1L', 'cat_1', 'litre', 'PACKAGED', 30000, 50000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
            [],
        )?;

        // 100% Credit Sale on 2026-10-10: 5 litres = ₹2,500 (250000), cost ₹1,500 (150000), paid ₹0
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('s_cr', 'S-CR', 'cust_1', 250000, 0, 250000, 'UNPAID', ?1, '2026-10-10T10:00:00Z', '2026-10-10T10:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_cr', 's_cr', 'prod_1', 5000, 50000, 30000, 250000)",
            [],
        )?;

        // Large Supplier Dues Settlement on 2026-10-10: ₹1,200 (120000) CASH
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('p_sd1', 'SUPPLIER_DUES_SETTLEMENT', 'SUPPLIER', 'supp_1', 120000, 'CASH', ?1, '2026-10-10T11:00:00Z')",
            [&admin_id],
        )?;

        // Expense on 2026-10-10: ₹200 (20000)
        conn.execute(
            "INSERT INTO expenses (id, expense_name, amount_cents, category, expense_date, user_id, created_at)
             VALUES ('exp_div', 'Transport', 20000, 'TRANSPORT', '2026-10-10 12:00', ?1, '2026-10-10T12:00:00Z')",
            [&admin_id],
        )?;
        Ok(())
    })
    .expect("seed divergent fixture");

    let rep = get_reports_analytics_inner(
        &db,
        &session,
        "2026-10-10".to_string(),
        "2026-10-10".to_string(),
        Some(false),
    )
    .expect("get divergent report");

    // Operating Profit = (250000 - 150000) - 20000 = +80,000 (+₹800.00)
    assert_eq!(rep.profitability.operating_profit_cents, Some(80000));
    // Net Cash Movement = 0 inflows - (120000 + 20000) outflows = -140,000 (-₹1,400.00)
    assert_eq!(rep.cash_movement.net_cash_movement_cents, -140000);
    assert_ne!(
        rep.profitability.operating_profit_cents.unwrap(),
        rep.cash_movement.net_cash_movement_cents
    );
}

#[test]
fn test_04_period_comparison_missing_cost_tz_and_readonly_guard() {
    let (db, _dir) = setup_test_db("comp_ro");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO categories (id, name, slug, created_at) VALUES ('cat_1', 'Misc', 'misc', '2026-10-01T00:00:00Z')",
            [],
        )?;
        // Product with cost = 0 (missing cost!)
        conn.execute(
            "INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
             VALUES ('prod_nocost', 'Loose Dal', 'cat_1', 'kg', 'LOOSE', 0, 12000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
            [],
        )?;
        // Previous period: 2026-10-01
        conn.execute(
            "INSERT INTO sales (id, sale_number, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('s_prev', 'S-P', 12000, 12000, 0, 'PAID', ?1, '2026-10-01T10:00:00Z', '2026-10-01T10:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_prev', 's_prev', 'prod_nocost', 1000, 12000, 0, 12000)",
            [],
        )?;
        // Current period in IST (+330): 2026-10-01T19:00:00Z is 2026-10-02 00:30 IST!
        conn.execute(
            "INSERT INTO sales (id, sale_number, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('s_cur', 'S-C', 24000, 24000, 0, 'PAID', ?1, '2026-10-01T19:00:00Z', '2026-10-01T19:00:00Z')",
            [&admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_cur', 's_cur', 'prod_nocost', 2000, 12000, 0, 24000)",
            [],
        )?;
        // Expense stored in local time on 2026-10-02 01:00
        conn.execute(
            "INSERT INTO expenses (id, expense_name, amount_cents, category, expense_date, user_id, created_at)
             VALUES ('exp_ist', 'Tea', 2000, 'TEA_SNACKS', '2026-10-02 01:00', ?1, '2026-10-01T19:30:00Z')",
            [&admin_id],
        )?;
        Ok(())
    })
    .expect("seed comp_ro");

    let ver_before: i64 = db
        .with_connection(|conn| Ok(conn.query_row("PRAGMA data_version", [], |r| r.get(0))?))
        .unwrap();

    let rep = get_reports_analytics_with_tz_inner(
        &db,
        &session,
        "2026-10-02".to_string(),
        "2026-10-02".to_string(),
        Some(true),
        Some(330),
    )
    .expect("get IST report with comparison");

    let ver_after: i64 = db
        .with_connection(|conn| Ok(conn.query_row("PRAGMA data_version", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(ver_before, ver_after, "Reporting must be strictly read-only");

    assert_eq!(rep.sales.gross_sales_cents, 24000);
    assert_eq!(rep.expenses.total_expenses_cents, 2000);
    // Missing cost handled honestly
    assert!(!rep.profitability.has_reliable_cost);
    assert_eq!(rep.profitability.operating_profit_cents, None);
    assert_eq!(rep.profitability.missing_cost_items_count, 1);

    // Period comparison against 2026-10-01
    let cmp = rep.comparison.expect("comparison present");
    assert_eq!(cmp.prev_start_date, "2026-10-01");
    assert_eq!(cmp.prev_end_date, "2026-10-01");
    assert_eq!(cmp.prev_gross_sales_cents, 12000);
    assert_eq!(cmp.gross_sales_delta_cents, 12000);
    assert_eq!(cmp.gross_sales_delta_pct, Some(100.0));
}

#[test]
fn test_05_performance_1000_transactions() {
    let (db, _dir) = setup_test_db("perf_1k");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO categories (id, name, slug, created_at) VALUES ('cat_1', 'Fast', 'fast', '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
             VALUES ('prod_fast', 'Biscuit', 'cat_1', 'pack', 'PACKAGED', 800, 1000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
            [],
        )?;
        let tx = conn.unchecked_transaction()?;
        for i in 0..1000 {
            let sid = format!("s_{}", i);
            let siid = format!("si_{}", i);
            let pid = format!("p_{}", i);
            let day = (i % 28) + 1;
            let date_str = format!("2026-10-{:02}T12:00:00Z", day);
            tx.execute(
                "INSERT INTO sales (id, sale_number, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
                 VALUES (?1, ?2, 1000, 1000, 0, 'PAID', ?3, ?4, ?4)",
                rusqlite::params![sid, format!("S-{:04}", i), admin_id, date_str],
            )?;
            tx.execute(
                "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
                 VALUES (?1, ?2, 'prod_fast', 1000, 1000, 800, 1000)",
                rusqlite::params![siid, sid],
            )?;
            tx.execute(
                "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
                 VALUES (?1, 'CUSTOMER_SALE', 'SALE', ?2, 1000, 'CASH', ?3, ?4)",
                rusqlite::params![pid, sid, admin_id, date_str],
            )?;
        }
        tx.commit()?;
        Ok(())
    })
    .expect("seed 1000 sales");

    let start = Instant::now();
    let rep = get_reports_analytics_with_tz_inner(
        &db,
        &session,
        "2026-10-01".to_string(),
        "2026-10-31".to_string(),
        Some(true),
        Some(330),
    )
    .expect("run 1k report");
    let elapsed_ms = start.elapsed().as_millis();
    println!("1000-transaction ReportsAnalyticsDto computed in {} ms", elapsed_ms);

    assert_eq!(rep.sales.completed_sales_count, 1000);
    assert_eq!(rep.sales.gross_sales_cents, 1_000_000);
    assert!(elapsed_ms < 2000, "Report took too long: {} ms", elapsed_ms);
}

#[test]
fn test_06_live_ipc_flow_reconciles_with_reports_analytics() {
    let (db, _dir) = setup_test_db("live_flow");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);

    let sale_cache = PreparedSaleCache::default();
    let pur_cache = PreparedPurchaseCache::default();
    let ret_cache = PreparedReturnCache::default();
    let exp_cache = PreparedExpenseCache::default();
    let cust_pay_cache = PreparedCustomerPaymentCache::default();
    let supp_pay_cache = PreparedSupplierPaymentCache::default();

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO categories (id, name, slug, created_at) VALUES ('cat_1', 'Dairy', 'dairy', '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO customers (id, name, phone, current_credit_cents, is_active, created_at, updated_at)
             VALUES ('c1', 'Suresh', '+919900000099', 0, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO suppliers (id, name, phone, current_outstanding_cents, is_active, created_at, updated_at)
             VALUES ('sp1', 'Amul Dist', '+919900000088', 0, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
             VALUES ('p_milk', 'Milk 500ml', 'cat_1', 'pcs', 'PACKAGED', 2500, 3000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at) VALUES ('inv_milk', 'p_milk', 10000, '2026-10-01T00:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .unwrap();

    let today = desktop_lib::db::time::current_local_date_for_offset(330);

    // 1. Purchase 10 pcs @ ₹25 = ₹250 (paid ₹100 CASH, credit ₹150)
    let pq = prepare_purchase_inner(
        &db,
        &session,
        &pur_cache,
        PreparePurchaseIpcInput {
            supplier_id: "sp1".to_string(),
            items: vec![PurchaseItemIpcInput {
                product_id: "p_milk".to_string(),
                quantity: 10000,
                unit_cost_cents: 2500,
            }],
            paid_amount_cents: 10000,
            payment_method: Some("CASH".to_string()),
            purchase_date: Some(today.clone()),
        },
    )
    .expect("prepare purchase");
    confirm_purchase_inner(
        &db,
        &session,
        &pur_cache,
        ConfirmPurchaseIpcInput {
            preparation_token: pq.preparation_token,
        },
    )
    .expect("confirm purchase");

    // 2. Sale 1: 4 pcs @ ₹30 = ₹120 (100% CREDIT to c1)
    let sq = prepare_sale_inner(
        &db,
        &session,
        &sale_cache,
        PrepareSaleIpcInput {
            customer_id: Some("c1".to_string()),
            items: vec![SaleItemIpcInput {
                product_id: "p_milk".to_string(),
                quantity: 4000,
            }],
            settlement_mode: "CREDIT".to_string(),
            payment_method: None,
        },
    )
    .expect("prepare sale 1");
    let sale_rec = confirm_sale_inner(
        &db,
        &session,
        &sale_cache,
        ConfirmSaleIpcInput {
            preparation_token: sq.preparation_token,
        },
    )
    .expect("confirm sale 1");

    // 2b. Sale 2: 2 pcs @ ₹30 = ₹60 (PAID UPI)
    let sq2 = prepare_sale_inner(
        &db,
        &session,
        &sale_cache,
        PrepareSaleIpcInput {
            customer_id: None,
            items: vec![SaleItemIpcInput {
                product_id: "p_milk".to_string(),
                quantity: 2000,
            }],
            settlement_mode: "PAID".to_string(),
            payment_method: Some("UPI".to_string()),
        },
    )
    .expect("prepare sale 2");
    confirm_sale_inner(
        &db,
        &session,
        &sale_cache,
        ConfirmSaleIpcInput {
            preparation_token: sq2.preparation_token,
        },
    )
    .expect("confirm sale 2");

    // 3. Linked Customer Return: 1 pc = ₹30 (reduces c1 debt from ₹120 -> ₹90)
    let rq = prepare_customer_return_inner(
        &db,
        &session,
        &ret_cache,
        PrepareCustomerReturnIpcInput {
            customer_id: Some("c1".to_string()),
            reference_sale_id: Some(sale_rec.sale_id.clone()),
            items: vec![ReturnItemInput {
                product_id: "p_milk".to_string(),
                quantity: 1000,
                notes: None,
            }],
            reason: "Sour".to_string(),
            refund_payment_method: None,
        },
    )
    .expect("prepare cust return");
    confirm_customer_return_inner(
        &db,
        &session,
        &ret_cache,
        ConfirmCustomerReturnIpcInput {
            preparation_token: rq.preparation_token,
        },
    )
    .expect("confirm cust return");

    // 4. Customer Payment: ₹20 CASH (c1 debt ₹90 -> ₹70)
    let cpq = prepare_customer_payment_inner(
        &db,
        &session,
        &cust_pay_cache,
        PrepareCustomerPaymentIpcInput {
            customer_id: "c1".to_string(),
            amount_cents: 2000,
            payment_method: "CASH".to_string(),
            notes: None,
        },
    )
    .expect("prepare cust payment");
    confirm_customer_payment_inner(
        &db,
        &session,
        &cust_pay_cache,
        ConfirmCustomerPaymentIpcInput {
            preparation_token: cpq.preparation_token,
        },
    )
    .expect("confirm cust payment");

    // 5. Supplier Return: 2 pcs @ ₹25 = ₹50 (sp1 payable ₹150 -> ₹100)
    let srq = prepare_supplier_return_inner(
        &db,
        &session,
        &ret_cache,
        PrepareSupplierReturnIpcInput {
            supplier_id: Some("sp1".to_string()),
            reference_purchase_id: None,
            items: vec![ReturnItemInput {
                product_id: "p_milk".to_string(),
                quantity: 2000,
                notes: None,
            }],
            reason: "Extra".to_string(),
        },
    )
    .expect("prepare supp return");
    confirm_supplier_return_inner(
        &db,
        &session,
        &ret_cache,
        ConfirmSupplierReturnIpcInput {
            preparation_token: srq.preparation_token,
        },
    )
    .expect("confirm supp return");

    // 6. Supplier Payment: ₹40 UPI (sp1 payable ₹100 -> ₹60)
    let spq = prepare_supplier_payment_inner(
        &db,
        &session,
        &supp_pay_cache,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "sp1".to_string(),
            amount_cents: 4000,
            payment_method: "UPI".to_string(),
            notes: None,
        },
    )
    .expect("prepare supp payment");
    confirm_supplier_payment_inner(
        &db,
        &session,
        &supp_pay_cache,
        ConfirmSupplierPaymentIpcInput {
            preparation_token: spq.preparation_token,
        },
    )
    .expect("confirm supp payment");

    // 7. Expense: ₹15 PACKAGING
    let eq = prepare_expense_inner(
        &db,
        &session,
        &exp_cache,
        PrepareExpenseIpcInput {
            expense_name: "Bags".to_string(),
            amount_cents: 1500,
            category: "PACKAGING".to_string(),
            expense_date: today.clone(),
            expense_time: "14:00".to_string(),
            notes: None,
        },
    )
    .expect("prepare expense");
    confirm_expense_inner(
        &db,
        &session,
        &exp_cache,
        ConfirmExpenseIpcInput {
            preparation_token: eq.preparation_token,
        },
    )
    .expect("confirm expense");

    let _ = admin_id;
    let rep = get_reports_analytics_with_tz_inner(
        &db,
        &session,
        today.clone(),
        today,
        Some(false),
        Some(330),
    )
    .expect("live flow report");

    assert_eq!(rep.sales.gross_sales_cents, 18000);
    assert_eq!(rep.sales.customer_returns_cents, 3000);
    assert_eq!(rep.sales.customer_return_debt_reduction_cents, 3000);
    assert_eq!(rep.sales.customer_return_refunds_cents, 0);
    assert_eq!(rep.sales.net_sales_cents, 15000);
    assert_eq!(rep.collections.total_sale_payments_cents, 6000);
    assert_eq!(rep.collections.total_credit_settlements_cents, 2000);
    assert_eq!(rep.purchases_and_payables.total_purchases_cents, 25000);
    assert_eq!(rep.purchases_and_payables.supplier_returns_cents, 5000);
    assert_eq!(rep.purchases_and_payables.supplier_settlements_cents, 4000);
    assert_eq!(rep.expenses.total_expenses_cents, 1500);
    // Net COGS = 6*2500 - 1*2500 = 12500. Gross Profit = 15000 - 12500 = 2500. Operating Profit = 2500 - 1500 = 1000!
    assert_eq!(rep.profitability.operating_profit_cents, Some(1000));
    // Live snapshot: c1 owes 7000 (12000 - 3000 - 2000), sp1 owed 6000 (15000 - 5000 - 4000)
    assert_eq!(rep.outstanding_snapshot.customer_receivables_cents, 7000);
    assert_eq!(rep.outstanding_snapshot.supplier_payables_cents, 6000);
}

// ================================================================================================
// PHASE 7.8.1 INDEPENDENT AUDIT REMEDIATION REGRESSIONS (F01-F15)
// ================================================================================================

#[test]
fn test_07_f01_standalone_return_no_catalog_cost_mutation() {
    let (db, _dir) = setup_test_db("f01_no_fallback");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);

    db.with_connection(|conn| {
        conn.execute("INSERT INTO categories (id, name, slug, created_at) VALUES ('cat_1', 'Staples', 'staples', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO customers (id, name, phone, current_credit_cents, is_active, created_at, updated_at) VALUES ('c1', 'Buyer', '+919900001111', 0, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')", [])?;
        // Product cost starts at ₹100 (10000)
        conn.execute("INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at) VALUES ('p1', 'Oil 1L', 'cat_1', 'litre', 'PACKAGED', 10000, 15000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')", [])?;
        // Sale: 4L @ ₹150 = ₹600, historical cost ₹100 = ₹400
        conn.execute("INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at) VALUES ('s1', 'S-1', 'c1', 60000, 60000, 0, 'PAID', ?1, '2026-10-05T10:00:00Z', '2026-10-05T10:00:00Z')", [&admin_id])?;
        conn.execute("INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents) VALUES ('si1', 's1', 'p1', 4000, 15000, 10000, 60000)", [])?;
        // Standalone customer return (reference_id = NULL!): 1L = ₹150
        conn.execute("INSERT INTO returns (id, return_number, return_type, reference_id, customer_id, total_amount_cents, reason, admin_user_id, created_at) VALUES ('ret_std', 'RET-S1', 'CUSTOMER_RETURN', NULL, 'c1', 15000, 'Opened', ?1, '2026-10-05T12:00:00Z')", [&admin_id])?;
        conn.execute("INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents) VALUES ('ri_std', 'ret_std', 'p1', 1000, 15000, 15000)", [])?;
        Ok(())
    }).unwrap();

    let rep_before = get_reports_analytics_inner(&db, &session, "2026-10-05".into(), "2026-10-05".into(), None).unwrap();
    // Must NEVER invent cost from catalog -> unreliable & profit unavailable!
    assert!(!rep_before.profitability.has_reliable_cost);
    assert_eq!(rep_before.profitability.operating_profit_cents, None);
    assert_eq!(rep_before.profitability.gross_profit_cents, None);
    assert_eq!(rep_before.sales.net_sales_cents, 45000);

    // Mutate catalog cost from ₹100 -> ₹200 and price from ₹150 -> ₹300
    db.with_connection(|conn| {
        conn.execute("UPDATE products SET cost_price_cents = 20000, selling_price_cents = 30000 WHERE id = 'p1'", [])?;
        Ok(())
    }).unwrap();

    let rep_after = get_reports_analytics_inner(&db, &session, "2026-10-05".into(), "2026-10-05".into(), None).unwrap();
    assert!(!rep_after.profitability.has_reliable_cost);
    assert_eq!(rep_after.profitability.operating_profit_cents, None);
    assert_eq!(rep_after.sales.net_sales_cents, 45000);
}

#[test]
fn test_08_f02_daily_and_range_rounding_parity_500milli_x_101paise() {
    let (db, _dir) = setup_test_db("f02_rounding");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);

    db.with_connection(|conn| {
        conn.execute("INSERT INTO categories (id, name, slug, created_at) VALUES ('cat_1', 'Loose', 'loose', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO customers (id, name, phone, current_credit_cents, is_active, created_at, updated_at) VALUES ('c1', 'C', '+919900002222', 0, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at) VALUES ('p_odd', 'Spice', 'cat_1', 'kg', 'LOOSE', 101, 200, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at) VALUES ('s_odd', 'S-ODD', 'c1', 100, 100, 0, 'PAID', ?1, '2026-10-06T10:00:00Z', '2026-10-06T10:00:00Z')", [&admin_id])?;
        // 500 milli * 101 paise = 50.5 paise -> round-half-up = 51 paise
        conn.execute("INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents) VALUES ('si_odd', 's_odd', 'p_odd', 500, 200, 101, 100)", [])?;
        // Two cumulative partial returns of 250 milli each (total 500 milli = full reversal!)
        conn.execute("INSERT INTO returns (id, return_number, return_type, reference_id, customer_id, total_amount_cents, reason, admin_user_id, created_at) VALUES ('ret_1', 'R1', 'CUSTOMER_RETURN', 's_odd', 'c1', 50, 'Partial 1', ?1, '2026-10-06T11:00:00Z')", [&admin_id])?;
        conn.execute("INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents) VALUES ('ri_1', 'ret_1', 'p_odd', 250, 200, 50)", [])?;
        conn.execute("INSERT INTO returns (id, return_number, return_type, reference_id, customer_id, total_amount_cents, reason, admin_user_id, created_at) VALUES ('ret_2', 'R2', 'CUSTOMER_RETURN', 's_odd', 'c1', 50, 'Partial 2', ?1, '2026-10-06T12:00:00Z')", [&admin_id])?;
        conn.execute("INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents) VALUES ('ri_2', 'ret_2', 'p_odd', 250, 200, 50)", [])?;
        Ok(())
    }).unwrap();

    let daily = get_daily_report_with_tz_inner(&db, &session, "2026-10-06".into(), Some(0)).unwrap();
    let range = get_reports_analytics_with_tz_inner(&db, &session, "2026-10-06".into(), "2026-10-06".into(), Some(false), Some(0)).unwrap();

    // Daily and Range gross COGS MUST match exactly (51 paise)!
    assert_eq!(daily.total_cost_cents, 51);
    assert_eq!(range.profitability.gross_cogs_cents, Some(51));
    // Cumulative fractional returns reconcile exactly to original 51 paise (zero drift!)
    assert_eq!(range.profitability.returned_cogs_cents, Some(51));
    assert_eq!(range.profitability.net_cogs_cents, Some(0));
    assert_eq!(range.profitability.gross_profit_cents, Some(0));
}

#[test]
fn test_09_f03_missing_sale_items_invalidates_profitability() {
    let (db, _dir) = setup_test_db("f03_missing_items");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);

    db.with_connection(|conn| {
        // Sale header with NO sale_items rows!
        conn.execute("INSERT INTO sales (id, sale_number, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at) VALUES ('s_empty', 'S-EMPTY', 50000, 50000, 0, 'PAID', ?1, '2026-10-07T10:00:00Z', '2026-10-07T10:00:00Z')", [&admin_id])?;
        Ok(())
    }).unwrap();

    let daily = get_daily_report_with_tz_inner(&db, &session, "2026-10-07".into(), Some(0)).unwrap();
    let range = get_reports_analytics_with_tz_inner(&db, &session, "2026-10-07".into(), "2026-10-07".into(), Some(false), Some(0)).unwrap();

    assert!(!daily.has_reliable_cost);
    assert!(!range.profitability.has_reliable_cost);
    assert_eq!(range.profitability.gross_profit_cents, None);
    assert_eq!(range.profitability.operating_profit_cents, None);
    assert_eq!(range.profitability.incomplete_records_count, 1);
    assert!(!range.profitability.unreliability_reasons.is_empty());
    // Revenue remains reliably reported
    assert_eq!(range.sales.gross_sales_cents, 50000);
}

#[test]
fn test_10_mandatory_financial_reconciliation_fixtures() {
    let (db, _dir) = setup_test_db("f_mandatory_5");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);

    db.with_connection(|conn| {
        conn.execute("INSERT INTO categories (id, name, slug, created_at) VALUES ('c1', 'Cat', 'cat', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO customers (id, name, phone, current_credit_cents, is_active, created_at, updated_at) VALUES ('cust', 'Cust', '+919900003333', 100000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO suppliers (id, name, phone, current_outstanding_cents, is_active, created_at, updated_at) VALUES ('supp', 'Supp', '+919900004444', 100000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at) VALUES ('p1', 'Item', 'c1', 'pcs', 'PACKAGED', 60000, 100000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')", [])?;
        // Gross sales ₹10,000 (1000000), immediate ₹7,000 (700000), credit ₹3,000 (300000), COGS ₹6,000 (600000)
        conn.execute("INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at) VALUES ('s1', 'S1', 'cust', 1000000, 700000, 300000, 'PARTIAL', ?1, '2026-10-08T10:00:00Z', '2026-10-08T10:00:00Z')", [&admin_id])?;
        conn.execute("INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents) VALUES ('si1', 's1', 'p1', 10000, 100000, 60000, 1000000)", [])?;
        conn.execute("INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at) VALUES ('ps1', 'CUSTOMER_SALE', 'SALE', 's1', 700000, 'CASH', ?1, '2026-10-08T10:00:00Z')", [&admin_id])?;
        // Customer return (linked) ₹1,000 (100000), historical cost ₹600 (60000), cash refund ₹1,000
        conn.execute("INSERT INTO returns (id, return_number, return_type, reference_id, customer_id, total_amount_cents, reason, admin_user_id, created_at) VALUES ('r1', 'R1', 'CUSTOMER_RETURN', 's1', 'cust', 100000, 'Ret', ?1, '2026-10-08T11:00:00Z')", [&admin_id])?;
        conn.execute("INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents) VALUES ('ri1', 'r1', 'p1', 1000, 100000, 100000)", [])?;
        conn.execute("INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at) VALUES ('pr1', 'CUSTOMER_RETURN_REFUND', 'RETURN', 'r1', 100000, 'CASH', ?1, '2026-10-08T11:00:00Z')", [&admin_id])?;
        // Operating expense ₹500 (50000)
        conn.execute("INSERT INTO expenses (id, expense_name, amount_cents, category, expense_date, user_id, created_at) VALUES ('e1', 'Power', 50000, 'UTILITIES', '2026-10-08 12:00', ?1, '2026-10-08T12:00:00Z')", [&admin_id])?;
        // Inventory purchase ₹4,000 (400000), paid ₹2,500 (250000), payable ₹1,500 (150000)
        conn.execute("INSERT INTO purchases (id, purchase_number, supplier_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_method, user_id, purchase_date, created_at) VALUES ('pur1', 'P1', 'supp', 400000, 250000, 150000, 'CASH', ?1, '2026-10-08T13:00:00Z', '2026-10-08T13:00:00Z')", [&admin_id])?;
        conn.execute("INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at) VALUES ('pp1', 'PURCHASE_PAYMENT', 'PURCHASE', 'pur1', 250000, 'CASH', ?1, '2026-10-08T13:00:00Z')", [&admin_id])?;
        // Old credit recovered ₹800 (80000), old supplier debt settled ₹700 (70000)
        conn.execute("INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at) VALUES ('cr1', 'CUSTOMER_CREDIT_SETTLEMENT', 'CUSTOMER', 'cust', 80000, 'UPI', ?1, '2026-10-08T14:00:00Z')", [&admin_id])?;
        conn.execute("INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at) VALUES ('ss1', 'SUPPLIER_DUES_SETTLEMENT', 'SUPPLIER', 'supp', 70000, 'CASH', ?1, '2026-10-08T15:00:00Z')", [&admin_id])?;
        Ok(())
    }).unwrap();

    let r1 = get_reports_analytics_inner(&db, &session, "2026-10-08".into(), "2026-10-08".into(), Some(false)).unwrap();
    assert_eq!(r1.sales.net_sales_cents, 900000);           // ₹9,000
    assert_eq!(r1.profitability.net_cogs_cents, Some(540000)); // ₹5,400
    assert_eq!(r1.profitability.gross_profit_cents, Some(360000)); // ₹3,600
    assert!((r1.profitability.gross_margin_percentage.unwrap() - 40.0).abs() < 0.01);
    assert!((r1.profitability.markup_percentage.unwrap() - 66.6667).abs() < 0.05);
    assert_eq!(r1.profitability.operating_profit_cents, Some(310000)); // ₹3,100
    assert_eq!(r1.cash_movement.total_inflows_cents, 780000);   // ₹7,800
    assert_eq!(r1.cash_movement.total_outflows_cents, 470000);  // ₹4,700
    assert_eq!(r1.cash_movement.net_cash_movement_cents, 310000); // ₹3,100

    // Second fixture: change immediate purchase payment to ₹4,000
    db.with_connection(|conn| {
        conn.execute("UPDATE purchases SET paid_amount_cents = 400000, credit_amount_cents = 0 WHERE id = 'pur1'", [])?;
        conn.execute("UPDATE payments SET amount_cents = 400000 WHERE id = 'pp1'", [])?;
        Ok(())
    }).unwrap();

    let r2 = get_reports_analytics_inner(&db, &session, "2026-10-08".into(), "2026-10-08".into(), Some(false)).unwrap();
    assert_eq!(r2.profitability.gross_profit_cents, Some(360000)); // ₹3,600
    assert_eq!(r2.profitability.operating_profit_cents, Some(310000)); // ₹3,100
    assert_eq!(r2.cash_movement.net_cash_movement_cents, 160000); // ₹1,600
}

#[test]
fn test_11_f08_f12_profit_ranking_and_expense_drilldown_rbac() {
    let (db, _dir) = setup_test_db("f08_f12");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);
    let admin_ident = session.get_identity().unwrap();

    let emp_id = db.with_connection(|conn| {
        Ok(AuthService::create_employee(conn, &admin_ident, "rep_only", "Pass12345!")?)
    }).unwrap();
    db.with_connection(|conn| {
        AuthService::set_employee_permission(conn, &admin_ident, &emp_id, PermissionKey::Reports.as_str(), true)?;
        conn.execute("INSERT INTO expenses (id, expense_name, amount_cents, category, expense_date, user_id, created_at) VALUES ('e_drill', 'Chai', 5000, 'TEA_SNACKS', '2026-10-09 10:00', ?1, '2026-10-09T10:00:00Z')", [&admin_id])?;
        Ok(())
    }).unwrap();

    // Admin has both REPORTS and EXPENSES -> allowed
    let admin_drill = get_report_expense_details_with_tz_inner(&db, &session, "2026-10-09".into(), "2026-10-09".into(), Some("TEA_SNACKS".into()), Some(0)).unwrap();
    assert_eq!(admin_drill.total_count, 1);
    assert_eq!(admin_drill.total_amount_cents, 5000);

    // Employee with ONLY REPORTS (no EXPENSES) -> denied!
    let emp_ident = db.with_connection(|conn| Ok(AuthService::authenticate(conn, "rep_only", "Pass12345!")?)).unwrap();
    session.set_identity(Some(emp_ident));
    assert!(get_report_expense_details_with_tz_inner(&db, &session, "2026-10-09".into(), "2026-10-09".into(), None, Some(0)).is_err());
}

#[test]
fn test_12_f15_strict_readonly_pragma_query_only() {
    let (db, _dir) = setup_test_db("f15_query_only");
    let session = AuthSession::default();
    setup_admin(&db, &session);

    // Enable SQLite PRAGMA query_only = ON to prove zero writes are attempted.
    db.with_connection(|conn| {
        conn.execute_batch("PRAGMA query_only = ON;")?;
        Ok(())
    }).unwrap();

    assert!(get_daily_report_with_tz_inner(&db, &session, "2026-10-09".into(), Some(330)).is_ok());
    assert!(get_reports_analytics_with_tz_inner(&db, &session, "2026-10-01".into(), "2026-10-09".into(), Some(true), Some(330)).is_ok());
}

#[test]
fn test_13_f14_performance_10000_transactions() {
    let (db, _dir) = setup_test_db("perf_10k");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);

    db.with_connection(|conn| {
        conn.execute("INSERT INTO categories (id, name, slug, created_at) VALUES ('cat_1', 'Fast', 'fast', '2026-09-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at) VALUES ('prod_fast', 'Soap', 'cat_1', 'pcs', 'PACKAGED', 800, 1000, 1, '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z')", [])?;
        let tx = conn.unchecked_transaction()?;
        for i in 0..10_000 {
            let sid = format!("s10k_{}", i);
            let siid = format!("si10k_{}", i);
            let pid = format!("p10k_{}", i);
            let day = (i % 28) + 1;
            let month = if i % 2 == 0 { 10 } else { 9 };
            let date_str = format!("2026-{:02}-{:02}T12:00:00Z", month, day);
            tx.execute("INSERT INTO sales (id, sale_number, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at) VALUES (?1, ?2, 1000, 1000, 0, 'PAID', ?3, ?4, ?4)", rusqlite::params![sid, format!("S10-{:05}", i), admin_id, date_str])?;
            tx.execute("INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents) VALUES (?1, ?2, 'prod_fast', 1000, 1000, 800, 1000)", rusqlite::params![siid, sid])?;
            tx.execute("INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at) VALUES (?1, 'CUSTOMER_SALE', 'SALE', ?2, 1000, 'CASH', ?3, ?4)", rusqlite::params![pid, sid, admin_id, date_str])?;
        }
        tx.commit()?;
        Ok(())
    }).unwrap();

    let start = Instant::now();
    let rep = get_reports_analytics_with_tz_inner(
        &db,
        &session,
        "2026-10-01".to_string(),
        "2026-10-31".to_string(),
        Some(true),
        Some(330),
    ).expect("run 10k report");
    let elapsed_ms = start.elapsed().as_millis();
    println!("10000-transaction ReportsAnalyticsDto (with comparison) computed in {} ms", elapsed_ms);
    assert_eq!(rep.sales.completed_sales_count, 5000);
    assert_eq!(rep.sales.gross_sales_cents, 5_000_000);
    assert_eq!(rep.comparison.unwrap().prev_gross_sales_cents, 5_000_000);
    assert!(elapsed_ms < 5000, "10k report took too long: {} ms", elapsed_ms);
}

// ================================================================================================
// PHASE 7.8.2 FINAL FINANCIAL RECONCILIATION REGRESSIONS (F20-F22)
// ================================================================================================

fn seed_fixture_a_base(db: &DatabaseManager, admin_id: &str) {
    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO categories (id, name, slug, created_at) VALUES ('cat_1', 'Staples', 'staples', '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO customers (id, name, phone, current_credit_cents, is_active, created_at, updated_at)
             VALUES ('cust_a', 'Ramesh', '+919900000001', 10000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO suppliers (id, name, phone, current_outstanding_cents, is_active, created_at, updated_at)
             VALUES ('supp_a', 'Metro Wholesale', '+919900000002', 50000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
             VALUES ('prod_a', 'Rice 1kg', 'cat_1', 'kg', 'PACKAGED', 10000, 15000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
             VALUES ('prod_b', 'Sugar 1kg', 'cat_1', 'kg', 'PACKAGED', 4000, 6000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at) VALUES ('inv_a', 'prod_a', 50000, '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at) VALUES ('inv_b', 'prod_b', 50000, '2026-10-01T00:00:00Z')",
            [],
        )?;
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('s1', 'S-001', NULL, 60000, 60000, 0, 'PAID', ?1, '2026-10-05T10:00:00Z', '2026-10-05T10:00:00Z')",
            [admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si1', 's1', 'prod_a', 4000, 15000, 10000, 60000)",
            [],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('p_s1', 'CUSTOMER_SALE', 'SALE', 's1', 60000, 'CASH', ?1, '2026-10-05T10:00:00Z')",
            [admin_id],
        )?;
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('s2', 'S-002', 'cust_a', 30000, 10000, 20000, 'PARTIAL', ?1, '2026-10-05T11:00:00Z', '2026-10-05T11:00:00Z')",
            [admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si2', 's2', 'prod_b', 5000, 6000, 4000, 30000)",
            [],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('p_s2', 'CUSTOMER_SALE', 'SALE', 's2', 10000, 'UPI', ?1, '2026-10-05T11:00:00Z')",
            [admin_id],
        )?;
        conn.execute(
            "INSERT INTO returns (id, return_number, return_type, reference_id, customer_id, total_amount_cents, reason, admin_user_id, created_at)
             VALUES ('ret_c1', 'RET-C1', 'CUSTOMER_RETURN', 's1', 'cust_a', 15000, 'Damaged', ?1, '2026-10-05T12:00:00Z')",
            [admin_id],
        )?;
        conn.execute(
            "INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents)
             VALUES ('ri_c1', 'ret_c1', 'prod_a', 1000, 15000, 15000)",
            [],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('p_ret1', 'CUSTOMER_RETURN_REFUND', 'RETURN', 'ret_c1', 15000, 'CASH', ?1, '2026-10-05T12:00:00Z')",
            [admin_id],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('p_khata1', 'CUSTOMER_CREDIT_SETTLEMENT', 'CUSTOMER', 'cust_a', 5000, 'UPI', ?1, '2026-10-05T13:00:00Z')",
            [admin_id],
        )?;
        conn.execute(
            "INSERT INTO purchases (id, purchase_number, supplier_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_method, user_id, purchase_date, created_at)
             VALUES ('pur_1', 'PUR-001', 'supp_a', 40000, 25000, 15000, 'BANK_TRANSFER', ?1, '2026-10-05T14:00:00Z', '2026-10-05T14:00:00Z')",
            [admin_id],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('p_pur1', 'PURCHASE_PAYMENT', 'PURCHASE', 'pur_1', 25000, 'BANK_TRANSFER', ?1, '2026-10-05T14:00:00Z')",
            [admin_id],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, created_at)
             VALUES ('p_supp1', 'SUPPLIER_DUES_SETTLEMENT', 'SUPPLIER', 'supp_a', 10000, 'CASH', ?1, '2026-10-05T15:00:00Z')",
            [admin_id],
        )?;
        conn.execute(
            "INSERT INTO expenses (id, expense_name, amount_cents, category, expense_date, user_id, created_at)
             VALUES ('exp_1', 'Shop Rent', 7500, 'RENT', '2026-10-05 16:00', ?1, '2026-10-05T16:00:00Z')",
            [admin_id],
        )?;
        Ok(())
    })
    .expect("seed fixture A base");
}

#[test]
fn test_14_f20_cross_date_payment_reconciliation() {
    let (db, _dir) = setup_test_db("f20_cross_date");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);
    seed_fixture_a_base(&db, &admin_id);

    // Exact independent reproduction: move p_s2 (₹100 UPI) to 2026-10-06
    db.with_connection(|conn| {
        conn.execute(
            "UPDATE payments SET created_at = '2026-10-06T11:00:00Z' WHERE id = 'p_s2'",
            [],
        )?;
        Ok(())
    })
    .unwrap();

    let oct5 = get_reports_analytics_inner(&db, &session, "2026-10-05".into(), "2026-10-05".into(), Some(false)).unwrap();
    assert_eq!(oct5.cash_movement.net_cash_movement_cents, 7500);
    assert_eq!(oct5.daily_trend.iter().map(|d| d.net_cash_movement_cents).sum::<i64>(), 7500);
    assert_eq!(oct5.collections.sale_payments_upi_cents, 0);

    let oct6 = get_reports_analytics_inner(&db, &session, "2026-10-06".into(), "2026-10-06".into(), Some(false)).unwrap();
    assert_eq!(oct6.cash_movement.net_cash_movement_cents, 10000);
    assert_eq!(oct6.daily_trend.iter().map(|d| d.net_cash_movement_cents).sum::<i64>(), 10000);
    assert_eq!(oct6.collections.sale_payments_upi_cents, 10000);

    let both = get_reports_analytics_inner(&db, &session, "2026-10-05".into(), "2026-10-06".into(), Some(false)).unwrap();
    assert_eq!(both.cash_movement.net_cash_movement_cents, 17500);
    assert_eq!(
        both.daily_trend.iter().map(|d| d.net_cash_movement_cents).sum::<i64>(),
        both.cash_movement.net_cash_movement_cents
    );
}

#[test]
fn test_15_f21_return_header_item_mismatch_invalidates_profitability() {
    let (db, _dir) = setup_test_db("f21_ret_mismatch");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);
    seed_fixture_a_base(&db, &admin_id);

    // Exact independent reproduction: ret_c1 header = 30000 while return item total remains 15000
    db.with_connection(|conn| {
        conn.execute("UPDATE returns SET total_amount_cents = 30000 WHERE id = 'ret_c1'", [])?;
        Ok(())
    })
    .unwrap();

    let rep = get_reports_analytics_inner(&db, &session, "2026-10-05".into(), "2026-10-05".into(), Some(false)).unwrap();
    assert!(!rep.profitability.has_reliable_cost);
    assert_eq!(rep.profitability.gross_cogs_cents, None);
    assert_eq!(rep.profitability.returned_cogs_cents, None);
    assert_eq!(rep.profitability.gross_profit_cents, None);
    assert_eq!(rep.profitability.operating_profit_cents, None);
    assert_eq!(rep.profitability.incomplete_records_count, 1);
    assert!(!rep.profitability.unreliability_reasons.is_empty());
}

#[test]
fn test_16_f22_split_return_lines_same_product_no_overcounting() {
    let (db, _dir) = setup_test_db("f22_split_ret");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);
    seed_fixture_a_base(&db, &admin_id);

    // Exact independent reproduction: split 1000 milli return into 250 + 750 lines in same return
    db.with_connection(|conn| {
        conn.execute(
            "UPDATE return_items SET quantity = 250, total_cents = 3750 WHERE id = 'ri_c1'",
            [],
        )?;
        conn.execute(
            "INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents)
             VALUES ('ri_c2', 'ret_c1', 'prod_a', 750, 15000, 11250)",
            [],
        )?;
        Ok(())
    })
    .unwrap();

    let rep = get_reports_analytics_inner(&db, &session, "2026-10-05".into(), "2026-10-05".into(), Some(false)).unwrap();
    assert!(rep.profitability.has_reliable_cost);
    assert_eq!(rep.profitability.returned_cogs_cents, Some(10000));
    assert_eq!(rep.profitability.net_cogs_cents, Some(50000));
    assert_eq!(rep.profitability.operating_profit_cents, Some(17500));
}

#[test]
fn test_17_f22_three_split_lines_rounding_101_paise_full_reversal() {
    let (db, _dir) = setup_test_db("f22_three_split");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);

    db.with_connection(|conn| {
        conn.execute("INSERT INTO categories (id, name, slug, created_at) VALUES ('cat_1', 'Loose', 'loose', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO customers (id, name, phone, current_credit_cents, is_active, created_at, updated_at) VALUES ('c1', 'C', '+919900007777', 0, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at) VALUES ('p_odd', 'Spice', 'cat_1', 'kg', 'LOOSE', 101, 200, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at) VALUES ('s_odd', 'S-ODD', 'c1', 100, 100, 0, 'PAID', ?1, '2026-10-06T10:00:00Z', '2026-10-06T10:00:00Z')", [&admin_id])?;
        conn.execute("INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents) VALUES ('si_odd', 's_odd', 'p_odd', 500, 200, 101, 100)", [])?;
        conn.execute("INSERT INTO returns (id, return_number, return_type, reference_id, customer_id, total_amount_cents, reason, admin_user_id, created_at) VALUES ('r_odd', 'R-ODD', 'CUSTOMER_RETURN', 's_odd', 'c1', 100, 'Split 3', ?1, '2026-10-06T11:00:00Z')", [&admin_id])?;
        // Three lines summing to 500 milli and 100 paise
        conn.execute("INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents) VALUES ('ri_a', 'r_odd', 'p_odd', 100, 200, 20)", [])?;
        conn.execute("INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents) VALUES ('ri_b', 'r_odd', 'p_odd', 150, 200, 30)", [])?;
        conn.execute("INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents) VALUES ('ri_c', 'r_odd', 'p_odd', 250, 200, 50)", [])?;
        Ok(())
    }).unwrap();

    let rep = get_reports_analytics_inner(&db, &session, "2026-10-06".into(), "2026-10-06".into(), Some(false)).unwrap();
    assert!(rep.profitability.has_reliable_cost);
    assert_eq!(rep.profitability.gross_cogs_cents, Some(51));
    assert_eq!(rep.profitability.returned_cogs_cents, Some(51));
    assert_eq!(rep.profitability.net_cogs_cents, Some(0));
}

#[test]
fn test_18_f20_purchase_and_refund_cross_date_no_double_fallback() {
    let (db, _dir) = setup_test_db("f20_pur_ref");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);
    seed_fixture_a_base(&db, &admin_id);

    // Move purchase payment (₹250 BANK_TRANSFER) and refund (₹150 CASH) to 2026-10-06
    db.with_connection(|conn| {
        conn.execute("UPDATE payments SET created_at = '2026-10-06T14:00:00Z' WHERE id = 'p_pur1'", [])?;
        conn.execute("UPDATE payments SET created_at = '2026-10-06T12:00:00Z' WHERE id = 'p_ret1'", [])?;
        Ok(())
    }).unwrap();

    // Oct 5: inflows = 75000, outflows = 10000 (supp) + 7500 (exp) = 17500 -> net = 57500
    let oct5 = get_reports_analytics_inner(&db, &session, "2026-10-05".into(), "2026-10-05".into(), Some(false)).unwrap();
    assert_eq!(oct5.cash_movement.net_cash_movement_cents, 57500);
    assert_eq!(oct5.daily_trend.iter().map(|d| d.net_cash_movement_cents).sum::<i64>(), 57500);

    // Oct 6: inflows = 0, outflows = 25000 (pur) + 15000 (ref) = 40000 -> net = -40000
    let oct6 = get_reports_analytics_inner(&db, &session, "2026-10-06".into(), "2026-10-06".into(), Some(false)).unwrap();
    assert_eq!(oct6.cash_movement.net_cash_movement_cents, -40000);
    assert_eq!(oct6.daily_trend.iter().map(|d| d.net_cash_movement_cents).sum::<i64>(), -40000);

    // Oct 5..6: net = 57500 - 40000 = 17500 (zero double counting!)
    let both = get_reports_analytics_inner(&db, &session, "2026-10-05".into(), "2026-10-06".into(), Some(false)).unwrap();
    assert_eq!(both.cash_movement.net_cash_movement_cents, 17500);
    assert_eq!(
        both.daily_trend.iter().map(|d| d.net_cash_movement_cents).sum::<i64>(),
        both.cash_movement.net_cash_movement_cents
    );
}

// ================================================================================================
// PHASE 7.8.3 FINAL ROUNDING CORRECTION REGRESSIONS (F23)
// ================================================================================================

#[test]
fn test_19_f23_fractional_multi_sale_line_cost_reconciliation() {
    let (db, _dir) = setup_test_db("f23_repro");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);

    db.with_connection(|conn| {
        conn.execute("INSERT INTO categories (id, name, slug, created_at) VALUES ('cat_1', 'Loose', 'loose', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO customers (id, name, phone, current_credit_cents, is_active, created_at, updated_at) VALUES ('c1', 'Buyer', '+919900008888', 0, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at) VALUES ('p_f23', 'Cardamom', 'cat_1', 'kg', 'LOOSE', 101, 15000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')", [])?;
        // Sale header total = 15000; two original lines of 500 milli @ cost 101 -> 51 + 51 = 102 recognized COGS
        conn.execute("INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at) VALUES ('s_f23', 'S-F23', 'c1', 15000, 15000, 0, 'PAID', ?1, '2026-10-06T10:00:00Z', '2026-10-06T10:00:00Z')", [&admin_id])?;
        conn.execute("INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents) VALUES ('si_f23_a', 's_f23', 'p_f23', 500, 15000, 101, 7500)", [])?;
        conn.execute("INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents) VALUES ('si_f23_b', 's_f23', 'p_f23', 500, 15000, 101, 7500)", [])?;
        // Complete customer return split into 250 + 750 = 1000
        conn.execute("INSERT INTO returns (id, return_number, return_type, reference_id, customer_id, total_amount_cents, reason, admin_user_id, created_at) VALUES ('r_f23', 'R-F23', 'CUSTOMER_RETURN', 's_f23', 'c1', 15000, 'Full return', ?1, '2026-10-06T11:00:00Z')", [&admin_id])?;
        conn.execute("INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents) VALUES ('ri_f23_a', 'r_f23', 'p_f23', 250, 15000, 3750)", [])?;
        conn.execute("INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents) VALUES ('ri_f23_b', 'r_f23', 'p_f23', 750, 15000, 11250)", [])?;
        Ok(())
    }).unwrap();

    let rep = get_reports_analytics_inner(&db, &session, "2026-10-06".into(), "2026-10-06".into(), Some(false)).unwrap();
    assert!(rep.profitability.has_reliable_cost);
    assert_eq!(rep.profitability.gross_cogs_cents, Some(102));
    assert_eq!(rep.profitability.returned_cogs_cents, Some(102));
    assert_eq!(rep.profitability.net_cogs_cents, Some(0));
}

#[test]
fn test_20_f23_three_orig_lines_and_cross_date_partial_returns() {
    let (db, _dir) = setup_test_db("f23_three_cross");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);

    db.with_connection(|conn| {
        conn.execute("INSERT INTO categories (id, name, slug, created_at) VALUES ('cat_1', 'Loose', 'loose', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO customers (id, name, phone, current_credit_cents, is_active, created_at, updated_at) VALUES ('c1', 'Buyer', '+919900008889', 0, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at) VALUES ('p_f23', 'Clove', 'cat_1', 'kg', 'LOOSE', 101, 15000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')", [])?;
        // Three original lines of 500 milli @ cost 101 -> 51 + 51 + 51 = 153 recognized COGS
        conn.execute("INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at) VALUES ('s_3', 'S-3', 'c1', 22500, 22500, 0, 'PAID', ?1, '2026-10-05T10:00:00Z', '2026-10-05T10:00:00Z')", [&admin_id])?;
        conn.execute("INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents) VALUES ('si_1', 's_3', 'p_f23', 500, 15000, 101, 7500)", [])?;
        conn.execute("INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents) VALUES ('si_2', 's_3', 'p_f23', 500, 15000, 101, 7500)", [])?;
        conn.execute("INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents) VALUES ('si_3', 's_3', 'p_f23', 500, 15000, 101, 7500)", [])?;
        // Partial returns on Oct 5 (300), Oct 6 (450), Oct 7 (750) -> total 1500
        conn.execute("INSERT INTO returns (id, return_number, return_type, reference_id, customer_id, total_amount_cents, reason, admin_user_id, created_at) VALUES ('r_1', 'R1', 'CUSTOMER_RETURN', 's_3', 'c1', 4500, 'P1', ?1, '2026-10-05T12:00:00Z')", [&admin_id])?;
        conn.execute("INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents) VALUES ('ri_1', 'r_1', 'p_f23', 300, 15000, 4500)", [])?;
        conn.execute("INSERT INTO returns (id, return_number, return_type, reference_id, customer_id, total_amount_cents, reason, admin_user_id, created_at) VALUES ('r_2', 'R2', 'CUSTOMER_RETURN', 's_3', 'c1', 6750, 'P2', ?1, '2026-10-06T12:00:00Z')", [&admin_id])?;
        conn.execute("INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents) VALUES ('ri_2', 'r_2', 'p_f23', 450, 15000, 6750)", [])?;
        conn.execute("INSERT INTO returns (id, return_number, return_type, reference_id, customer_id, total_amount_cents, reason, admin_user_id, created_at) VALUES ('r_3', 'R3', 'CUSTOMER_RETURN', 's_3', 'c1', 11250, 'P3', ?1, '2026-10-07T12:00:00Z')", [&admin_id])?;
        conn.execute("INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents) VALUES ('ri_3', 'r_3', 'p_f23', 750, 15000, 11250)", [])?;
        Ok(())
    }).unwrap();

    let all = get_reports_analytics_inner(&db, &session, "2026-10-05".into(), "2026-10-07".into(), Some(false)).unwrap();
    assert_eq!(all.profitability.gross_cogs_cents, Some(153));
    assert_eq!(all.profitability.returned_cogs_cents, Some(153));
    assert_eq!(all.profitability.net_cogs_cents, Some(0));

    // Verify per-day returned COGS sums identically to 153 (including earlier returns outside range!)
    let d5 = get_reports_analytics_inner(&db, &session, "2026-10-05".into(), "2026-10-05".into(), Some(false)).unwrap();
    let d6 = get_reports_analytics_inner(&db, &session, "2026-10-06".into(), "2026-10-06".into(), Some(false)).unwrap();
    let d7 = get_reports_analytics_inner(&db, &session, "2026-10-07".into(), "2026-10-07".into(), Some(false)).unwrap();
    let sum_days = d5.profitability.returned_cogs_cents.unwrap()
        + d6.profitability.returned_cogs_cents.unwrap()
        + d7.profitability.returned_cogs_cents.unwrap();
    assert_eq!(sum_days, 153);
}

#[test]
fn test_21_f23_single_full_return_on_two_orig_lines() {
    let (db, _dir) = setup_test_db("f23_single_full");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);

    db.with_connection(|conn| {
        conn.execute("INSERT INTO categories (id, name, slug, created_at) VALUES ('cat_1', 'Loose', 'loose', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO customers (id, name, phone, current_credit_cents, is_active, created_at, updated_at) VALUES ('c1', 'Buyer', '+919900008890', 0, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at) VALUES ('p_f23', 'Saffron', 'cat_1', 'kg', 'LOOSE', 101, 15000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at) VALUES ('s_2', 'S-2', 'c1', 15000, 15000, 0, 'PAID', ?1, '2026-10-06T10:00:00Z', '2026-10-06T10:00:00Z')", [&admin_id])?;
        conn.execute("INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents) VALUES ('si_a', 's_2', 'p_f23', 500, 15000, 101, 7500)", [])?;
        conn.execute("INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents) VALUES ('si_b', 's_2', 'p_f23', 500, 15000, 101, 7500)", [])?;
        conn.execute("INSERT INTO returns (id, return_number, return_type, reference_id, customer_id, total_amount_cents, reason, admin_user_id, created_at) VALUES ('r_full', 'R-FULL', 'CUSTOMER_RETURN', 's_2', 'c1', 15000, 'Full', ?1, '2026-10-06T11:00:00Z')", [&admin_id])?;
        conn.execute("INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents) VALUES ('ri_full', 'r_full', 'p_f23', 1000, 15000, 15000)", [])?;
        Ok(())
    }).unwrap();

    let rep = get_reports_analytics_inner(&db, &session, "2026-10-06".into(), "2026-10-06".into(), Some(false)).unwrap();
    assert_eq!(rep.profitability.gross_cogs_cents, Some(102));
    assert_eq!(rep.profitability.returned_cogs_cents, Some(102));
    assert_eq!(rep.profitability.net_cogs_cents, Some(0));
}

#[test]
fn test_22_f23_conflicting_unit_costs_remain_ambiguous() {
    let (db, _dir) = setup_test_db("f23_ambig");
    let session = AuthSession::default();
    let admin_id = setup_admin(&db, &session);

    db.with_connection(|conn| {
        conn.execute("INSERT INTO categories (id, name, slug, created_at) VALUES ('cat_1', 'Loose', 'loose', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO customers (id, name, phone, current_credit_cents, is_active, created_at, updated_at) VALUES ('c1', 'Buyer', '+919900008891', 0, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO products (id, name, category_id, unit, product_type, cost_price_cents, selling_price_cents, is_active, created_at, updated_at) VALUES ('p_amb', 'Pepper', 'cat_1', 'kg', 'LOOSE', 101, 15000, 1, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')", [])?;
        conn.execute("INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at) VALUES ('s_amb', 'S-AMB', 'c1', 15000, 15000, 0, 'PAID', ?1, '2026-10-06T10:00:00Z', '2026-10-06T10:00:00Z')", [&admin_id])?;
        // Conflicting historical costs (100 vs 101)
        conn.execute("INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents) VALUES ('si_a', 's_amb', 'p_amb', 500, 15000, 100, 7500)", [])?;
        conn.execute("INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents) VALUES ('si_b', 's_amb', 'p_amb', 500, 15000, 101, 7500)", [])?;
        conn.execute("INSERT INTO returns (id, return_number, return_type, reference_id, customer_id, total_amount_cents, reason, admin_user_id, created_at) VALUES ('r_amb', 'R-AMB', 'CUSTOMER_RETURN', 's_amb', 'c1', 7500, 'Partial', ?1, '2026-10-06T11:00:00Z')", [&admin_id])?;
        conn.execute("INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents) VALUES ('ri_amb', 'r_amb', 'p_amb', 500, 15000, 7500)", [])?;
        Ok(())
    }).unwrap();

    let rep = get_reports_analytics_inner(&db, &session, "2026-10-06".into(), "2026-10-06".into(), Some(false)).unwrap();
    assert!(!rep.profitability.has_reliable_cost);
    assert_eq!(rep.profitability.returned_cogs_cents, None);
    assert_eq!(rep.profitability.operating_profit_cents, None);
}
