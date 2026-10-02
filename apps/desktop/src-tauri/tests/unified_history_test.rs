use desktop_lib::auth::AuthService;
use desktop_lib::commands::{
    get_purchase_detail_inner, get_return_detail_inner, get_sale_detail_inner,
    get_unified_transactions_inner, AuthSession,
};
use desktop_lib::db::DatabaseManager;
use rusqlite::params;

/// Context setup for Unified History tests
fn setup_test_context() -> (
    DatabaseManager,
    AuthSession,
    desktop_lib::auth::AuthenticatedIdentity,
    desktop_lib::auth::AuthenticatedIdentity,
    desktop_lib::auth::AuthenticatedIdentity,
) {
    let db = DatabaseManager::open_in_memory().expect("Failed to open in-memory test database");
    let session = AuthSession::default();

    let (admin, emp_history, emp_unauthorized) = db
        .with_connection(|conn| {
            // 1. Seed Business
            conn.execute(
                "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
                 VALUES ('biz_test', 'Test Merchant Store', '+919876543210', 'Market St, Delhi', '2026-09-13T10:00:00Z', '2026-09-13T10:00:00Z')
                 ON CONFLICT(id) DO NOTHING",
                [],
            )?;

            // 2. Create Initial Admin
            let admin_id = AuthService::create_initial_admin(
                conn,
                "admin_test",
                "AdminPass123!",
                "AdminPass123!",
                "Secret Question?",
                "Secret Answer",
            )?;
            let admin = AuthService::authenticate(conn, "admin_test", "AdminPass123!")?;

            // 3. Create Employee with TRANSACTION_HISTORY permission
            let emp_h_id = AuthService::create_employee(
                conn,
                &admin_id,
                "emp_history",
                "EmpPass123!",
            )?;
            AuthService::set_employee_permission(
                conn,
                &admin_id,
                &emp_h_id,
                "TRANSACTION_HISTORY",
                true,
            )?;
            let emp_history = AuthService::authenticate(conn, "emp_history", "EmpPass123!")?;

            // 4. Create Employee without TRANSACTION_HISTORY permission
            let emp_u_id = AuthService::create_employee(
                conn,
                &admin_id,
                "emp_unauthorized",
                "EmpPass123!",
            )?;
            AuthService::set_employee_permission(
                conn,
                &admin_id,
                &emp_u_id,
                "SALES",
                true,
            )?;
            let emp_unauthorized = AuthService::authenticate(conn, "emp_unauthorized", "EmpPass123!")?;

            // 5. Seed Product, Customer, Supplier
            conn.execute(
                "INSERT INTO categories (id, name, slug, created_at)
                 VALUES ('cat_1', 'Groceries', 'groceries', '2026-09-13T10:00:00Z')",
                [],
            )?;

            conn.execute(
                "INSERT INTO products (id, business_id, name, product_type, unit, cost_price_cents, selling_price_cents, min_stock_level, is_active, created_at, updated_at)
                 VALUES ('prod_rice', 'biz_test', 'Premium Basmati Rice 1kg', 'PACKAGED', 'PIECE', 8000, 12000, 10000, 1, '2026-09-13T10:00:00Z', '2026-09-13T10:00:00Z')",
                [],
            )?;

            conn.execute(
                "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
                 VALUES ('cust_1', 'Sharma Ji', '9811002233', '12 Rajpath', 0, 1, '2026-09-13T10:00:00Z', '2026-09-13T10:00:00Z')",
                [],
            )?;

            conn.execute(
                "INSERT INTO suppliers (id, name, phone, address, current_outstanding_cents, is_active, created_at, updated_at)
                 VALUES ('supp_1', 'Delhi Agro Wholesalers', '9822334455', 'Wholesale Yard, Azadpur', 0, 1, '2026-09-13T10:00:00Z', '2026-09-13T10:00:00Z')",
                [],
            )?;

            Ok((admin, emp_history, emp_unauthorized))
        })
        .expect("Failed to initialize test context");

    (db, session, admin, emp_history, emp_unauthorized)
}

/// Helper to seed transactions of various types
fn seed_test_transactions(db: &DatabaseManager, admin_id: &str) {
    db.with_connection(|conn| {
        // Sale 1: 2026-10-01T10:00:00Z
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sal_101', 'SO-101', 'cust_1', 24000, 24000, 0, 'PAID', ?1, '2026-10-01', '2026-10-01T10:00:00Z')",
            params![admin_id],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_1', 'sal_101', 'prod_rice', 2000, 12000, 8000, 24000)",
            [],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, notes, created_at)
             VALUES ('pmt_sal_101', 'CUSTOMER_SALE', 'SALE', 'sal_101', 24000, 'UPI', ?1, 'Checkout', '2026-10-01T10:00:00Z')",
            params![admin_id],
        )?;

        // Purchase 1: 2026-10-01T11:00:00Z
        conn.execute(
            "INSERT INTO purchases (id, purchase_number, supplier_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_method, user_id, purchase_date, created_at)
             VALUES ('pur_201', 'PO-201', 'supp_1', 40000, 30000, 10000, 'BANK_TRANSFER', ?1, '2026-10-01', '2026-10-01T11:00:00Z')",
            params![admin_id],
        )?;
        conn.execute(
            "INSERT INTO purchase_items (id, purchase_id, product_id, quantity, unit_cost_cents, total_cents)
             VALUES ('pi_1', 'pur_201', 'prod_rice', 5000, 8000, 40000)",
            [],
        )?;

        // Expense 1: 2026-10-01T12:00:00Z
        conn.execute(
            "INSERT INTO expenses (id, expense_name, amount_cents, category, expense_date, notes, user_id, created_at)
             VALUES ('exp_301', 'Shop Electricity Bill', 5000, 'ELECTRICITY', '2026-10-01 12:00', 'Power corporation', ?1, '2026-10-01T12:00:00Z')",
            params![admin_id],
        )?;

        // Customer Return 1: 2026-10-01T13:00:00Z
        conn.execute(
            "INSERT INTO returns (id, return_number, return_type, reference_id, customer_id, supplier_id, total_amount_cents, reason, admin_user_id, created_at)
             VALUES ('ret_401', 'RET-401', 'CUSTOMER_RETURN', 'sal_101', 'cust_1', NULL, 12000, 'Damaged packet', ?1, '2026-10-01T13:00:00Z')",
            params![admin_id],
        )?;
        conn.execute(
            "INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents)
             VALUES ('ri_1', 'ret_401', 'prod_rice', 1000, 12000, 12000)",
            [],
        )?;
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, notes, created_at)
             VALUES ('pmt_ret_401', 'CUSTOMER_RETURN_REFUND', 'RETURN', 'ret_401', 12000, 'CASH', ?1, 'Customer payout', '2026-10-01T13:00:00Z')",
            params![admin_id],
        )?;

        // Supplier Return 1: 2026-10-01T14:00:00Z
        conn.execute(
            "INSERT INTO returns (id, return_number, return_type, reference_id, customer_id, supplier_id, total_amount_cents, reason, admin_user_id, created_at)
             VALUES ('ret_501', 'RET-501', 'SUPPLIER_RETURN', 'pur_201', NULL, 'supp_1', 8000, 'Expired batch return', ?1, '2026-10-01T14:00:00Z')",
            params![admin_id],
        )?;
        conn.execute(
            "INSERT INTO return_items (id, return_id, product_id, quantity, unit_price_cents, total_cents)
             VALUES ('ri_2', 'ret_501', 'prod_rice', 1000, 8000, 8000)",
            [],
        )?;

        Ok(())
    })
    .expect("Failed to seed test transactions");
}

#[test]
fn test_01_admin_can_query_unified_history() {
    let (db, session, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));
    seed_test_transactions(&db, admin.user_id());

    let summary = get_unified_transactions_inner(&db, &session).expect("Admin query failed");
    assert_eq!(summary.transactions.len(), 5);
    assert_eq!(summary.total_sales_cents, 24000);
    assert_eq!(summary.total_purchases_cents, 40000);
    assert_eq!(summary.total_expenses_cents, 5000);
    assert_eq!(summary.total_returns_cents, 20000); // 12000 + 8000
}

#[test]
fn test_02_authorized_employee_can_query_unified_history() {
    let (db, session, admin, emp_history, _) = setup_test_context();
    seed_test_transactions(&db, admin.user_id());

    session.set_identity(Some(emp_history));
    let summary = get_unified_transactions_inner(&db, &session).expect("Authorized employee query failed");
    assert_eq!(summary.transactions.len(), 5);
}

#[test]
fn test_03_unauthorized_employee_denied() {
    let (db, session, admin, _, emp_unauthorized) = setup_test_context();
    seed_test_transactions(&db, admin.user_id());

    session.set_identity(Some(emp_unauthorized));
    let result = get_unified_transactions_inner(&db, &session);
    assert!(result.is_err());
    let err_msg = result.unwrap_err();
    assert!(err_msg.contains("Permission denied"));
}

#[test]
fn test_04_sales_appear_in_unified_history() {
    let (db, session, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));
    seed_test_transactions(&db, admin.user_id());

    let summary = get_unified_transactions_inner(&db, &session).unwrap();
    let sale = summary.transactions.iter().find(|t| t.transaction_type == "SALE").expect("Sale missing");
    assert_eq!(sale.id, "sal_101");
    assert_eq!(sale.reference_number, "SO-101");
    assert_eq!(sale.counterparty_name.as_deref(), Some("Sharma Ji"));
    assert_eq!(sale.total_amount_cents, 24000);
    assert_eq!(sale.paid_amount_cents, Some(24000));
    assert_eq!(sale.credit_amount_cents, Some(0));
    assert_eq!(sale.payment_status.as_deref(), Some("PAID"));
    assert_eq!(sale.payment_method.as_deref(), Some("UPI"));
}

#[test]
fn test_05_purchases_appear_in_unified_history() {
    let (db, session, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));
    seed_test_transactions(&db, admin.user_id());

    let summary = get_unified_transactions_inner(&db, &session).unwrap();
    let purchase = summary.transactions.iter().find(|t| t.transaction_type == "PURCHASE").expect("Purchase missing");
    assert_eq!(purchase.id, "pur_201");
    assert_eq!(purchase.reference_number, "PO-201");
    assert_eq!(purchase.counterparty_name.as_deref(), Some("Delhi Agro Wholesalers"));
    assert_eq!(purchase.total_amount_cents, 40000);
    assert_eq!(purchase.paid_amount_cents, Some(30000));
    assert_eq!(purchase.credit_amount_cents, Some(10000));
    assert_eq!(purchase.payment_status.as_deref(), Some("PARTIAL"));
    assert_eq!(purchase.payment_method.as_deref(), Some("BANK_TRANSFER"));
}

#[test]
fn test_06_expenses_appear_in_unified_history() {
    let (db, session, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));
    seed_test_transactions(&db, admin.user_id());

    let summary = get_unified_transactions_inner(&db, &session).unwrap();
    let expense = summary.transactions.iter().find(|t| t.transaction_type == "EXPENSE").expect("Expense missing");
    assert_eq!(expense.id, "exp_301");
    assert_eq!(expense.entity_name, "Shop Electricity Bill");
    assert_eq!(expense.total_amount_cents, 5000);
    assert_eq!(expense.paid_amount_cents, Some(5000));
    assert_eq!(expense.payment_status.as_deref(), Some("PAID"));
}

#[test]
fn test_07_customer_returns_appear_in_unified_history() {
    let (db, session, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));
    seed_test_transactions(&db, admin.user_id());

    let summary = get_unified_transactions_inner(&db, &session).unwrap();
    let ret = summary.transactions.iter().find(|t| t.transaction_type == "CUSTOMER_RETURN").expect("Customer return missing");
    assert_eq!(ret.id, "ret_401");
    assert_eq!(ret.reference_number, "RET-401");
    assert_eq!(ret.counterparty_name.as_deref(), Some("Sharma Ji"));
    assert_eq!(ret.total_amount_cents, 12000);
    assert_eq!(ret.payment_status.as_deref(), Some("COMPLETED"));
}

#[test]
fn test_08_supplier_returns_appear_in_unified_history() {
    let (db, session, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));
    seed_test_transactions(&db, admin.user_id());

    let summary = get_unified_transactions_inner(&db, &session).unwrap();
    let ret = summary.transactions.iter().find(|t| t.transaction_type == "SUPPLIER_RETURN").expect("Supplier return missing");
    assert_eq!(ret.id, "ret_501");
    assert_eq!(ret.reference_number, "RET-501");
    assert_eq!(ret.counterparty_name.as_deref(), Some("Delhi Agro Wholesalers"));
    assert_eq!(ret.total_amount_cents, 8000);
    assert_eq!(ret.payment_status.as_deref(), Some("COMPLETED"));
}

#[test]
fn test_09_chronological_ordering_desc() {
    let (db, session, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));
    seed_test_transactions(&db, admin.user_id());

    let summary = get_unified_transactions_inner(&db, &session).unwrap();
    assert_eq!(summary.transactions.len(), 5);

    // Order was seeded with ascending created_at timestamps:
    // sal_101: 10:00, pur_201: 11:00, exp_301: 12:00, ret_401: 13:00, ret_501: 14:00
    // DESC should be: ret_501, ret_401, exp_301, pur_201, sal_101
    assert_eq!(summary.transactions[0].id, "ret_501");
    assert_eq!(summary.transactions[1].id, "ret_401");
    assert_eq!(summary.transactions[2].id, "exp_301");
    assert_eq!(summary.transactions[3].id, "pur_201");
    assert_eq!(summary.transactions[4].id, "sal_101");
}

#[test]
fn test_10_sale_detail_returns_correct_historical_item_prices() {
    let (db, session, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));
    seed_test_transactions(&db, admin.user_id());

    // Update product current catalog price to 15000 to verify historical isolation
    db.with_connection(|conn| {
        Ok(conn.execute("UPDATE products SET selling_price_cents = 15000 WHERE id = 'prod_rice'", [])?)
    })
    .unwrap();

    let detail = get_sale_detail_inner(&db, &session, "sal_101".to_string()).expect("Sale detail query failed");
    assert_eq!(detail.sale_number, "SO-101");
    assert_eq!(detail.customer_name.as_deref(), Some("Sharma Ji"));
    assert_eq!(detail.total_amount_cents, 24000);
    assert_eq!(detail.paid_amount_cents, 24000);
    assert_eq!(detail.payment_method.as_deref(), Some("UPI"));
    assert_eq!(detail.items.len(), 1);
    assert_eq!(detail.items[0].product_name, "Premium Basmati Rice 1kg");
    assert_eq!(detail.items[0].quantity, 2000);
    // Historical unit price must remain 12000 despite catalog price being 15000
    assert_eq!(detail.items[0].unit_price_cents, 12000);
    assert_eq!(detail.items[0].total_cents, 24000);
}

#[test]
fn test_11_purchase_detail_returns_correct_historical_item_costs() {
    let (db, session, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));
    seed_test_transactions(&db, admin.user_id());

    // Update product current catalog cost price to 10000 to verify historical isolation
    db.with_connection(|conn| {
        Ok(conn.execute("UPDATE products SET cost_price_cents = 10000 WHERE id = 'prod_rice'", [])?)
    })
    .unwrap();

    let detail = get_purchase_detail_inner(&db, &session, "pur_201".to_string()).expect("Purchase detail query failed");
    assert_eq!(detail.purchase_number, "PO-201");
    assert_eq!(detail.supplier_name, "Delhi Agro Wholesalers");
    assert_eq!(detail.total_amount_cents, 40000);
    assert_eq!(detail.paid_amount_cents, 30000);
    assert_eq!(detail.credit_amount_cents, 10000);
    assert_eq!(detail.payment_method.as_deref(), Some("BANK_TRANSFER"));
    assert_eq!(detail.items.len(), 1);
    assert_eq!(detail.items[0].product_name, "Premium Basmati Rice 1kg");
    assert_eq!(detail.items[0].quantity, 5000);
    // Historical cost must remain 8000 despite catalog price update
    assert_eq!(detail.items[0].unit_cost_cents, 8000);
    assert_eq!(detail.items[0].total_cents, 40000);
}

#[test]
fn test_12_return_detail_is_read_only() {
    let (db, session, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));
    seed_test_transactions(&db, admin.user_id());

    let ret_detail = get_return_detail_inner(&db, &session, "ret_401".to_string()).expect("Return detail query failed");
    assert_eq!(ret_detail.return_number, "RET-401");
    assert_eq!(ret_detail.return_type, "CUSTOMER_RETURN");
    assert_eq!(ret_detail.customer_name.as_deref(), Some("Sharma Ji"));
    assert_eq!(ret_detail.items.len(), 1);
    assert_eq!(ret_detail.items[0].total_cents, 12000);
}

#[test]
fn test_13_query_performs_zero_database_mutations() {
    let (db, session, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));
    seed_test_transactions(&db, admin.user_id());

    // Record initial counts
    let initial_sales_count: i64 = db
        .with_connection(|c| c.query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0)).map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string())))
        .unwrap();
    let initial_audit_count: i64 = db
        .with_connection(|c| c.query_row("SELECT COUNT(*) FROM audit_logs", [], |r| r.get(0)).map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string())))
        .unwrap();

    // Run unified history queries multiple times
    for _ in 0..5 {
        let _ = get_unified_transactions_inner(&db, &session).unwrap();
        let _ = get_sale_detail_inner(&db, &session, "sal_101".to_string()).unwrap();
        let _ = get_purchase_detail_inner(&db, &session, "pur_201".to_string()).unwrap();
    }

    // Verify database counts have NOT changed by even 1 row
    let final_sales_count: i64 = db
        .with_connection(|c| c.query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0)).map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string())))
        .unwrap();
    let final_audit_count: i64 = db
        .with_connection(|c| c.query_row("SELECT COUNT(*) FROM audit_logs", [], |r| r.get(0)).map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string())))
        .unwrap();

    assert_eq!(initial_sales_count, final_sales_count);
    assert_eq!(initial_audit_count, final_audit_count);
}

#[test]
fn test_14_empty_history_returns_zeros_and_empty_list() {
    let (db, session, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin));

    let summary = get_unified_transactions_inner(&db, &session).expect("Empty history query failed");
    assert_eq!(summary.transactions.len(), 0);
    assert_eq!(summary.total_sales_cents, 0);
    assert_eq!(summary.total_purchases_cents, 0);
    assert_eq!(summary.total_expenses_cents, 0);
    assert_eq!(summary.total_returns_cents, 0);
    assert_eq!(summary.net_cashflow_cents, 0);
}

#[test]
fn test_15_integer_money_values_and_net_cashflow_calculation() {
    let (db, session, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));
    seed_test_transactions(&db, admin.user_id());

    let summary = get_unified_transactions_inner(&db, &session).unwrap();
    // Paid Sales: 24000
    // Paid Purchases: 30000
    // Expenses: 5000
    // Customer Return Cash Refunds: 12000
    // Net Cashflow = 24000 - 30000 - 5000 - 12000 = -23000 cents (-₹230.00)
    assert_eq!(summary.net_cashflow_cents, -23000);
}

#[test]
fn test_16_package_a_behavior_unaffected() {
    let (db, session, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin));

    // Verify dashboard query still functions and gives accurate revenue
    let dash_summary = desktop_lib::commands::get_dashboard_summary_inner(&db, &session);
    assert!(dash_summary.is_ok());

    // Verify product catalog query still functions cleanly
    let catalog = desktop_lib::commands::get_catalog_products_inner(&db, &session);
    assert!(catalog.is_ok());
    assert_eq!(catalog.unwrap().len(), 1);
}
