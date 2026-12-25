use desktop_lib::auth::AuthService;
use desktop_lib::commands::{
    confirm_expense_inner, get_expenses_summary_inner, prepare_expense_inner, AuthSession,
    ConfirmExpenseIpcInput, PrepareExpenseIpcInput, PreparedExpenseCache,
};
use desktop_lib::db::DatabaseManager;
use rusqlite::params;

/// Setup test database with business, initial admin, authorized and unauthorized employees,
/// and pre-existing sales, purchases, suppliers, customers, and inventory to verify non-interference.
fn setup_test_context() -> (
    DatabaseManager,
    AuthSession,
    PreparedExpenseCache,
    desktop_lib::auth::AuthenticatedIdentity,
    desktop_lib::auth::AuthenticatedIdentity,
    desktop_lib::auth::AuthenticatedIdentity,
) {
    setup_with_db(DatabaseManager::open_in_memory().unwrap())
}

fn setup_with_db(db: DatabaseManager) -> (
    DatabaseManager,
    AuthSession,
    PreparedExpenseCache,
    desktop_lib::auth::AuthenticatedIdentity,
    desktop_lib::auth::AuthenticatedIdentity,
    desktop_lib::auth::AuthenticatedIdentity,
) {
    let session = AuthSession::default();
    let cache = PreparedExpenseCache::default();

    let (admin, emp_expenses, emp_unauthorized) = db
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

            // 3. Create Employee with canonical EXPENSES permission
            let emp_e_id = AuthService::create_employee(
                conn,
                &admin_id,
                "emp_expenses",
                "EmpPass123!",
            )?;
            AuthService::set_employee_permission(
                conn,
                &admin_id,
                &emp_e_id,
                "EXPENSES",
                true,
            )?;
            let emp_expenses = AuthService::authenticate(conn, "emp_expenses", "EmpPass123!")?;

            // 4. Create Employee with SALES permission ONLY (unauthorized for EXPENSES)
            let emp_unauth_id = AuthService::create_employee(
                conn,
                &admin_id,
                "emp_sales_only",
                "EmpPass123!",
            )?;
            AuthService::set_employee_permission(
                conn,
                &admin_id,
                &emp_unauth_id,
                "SALES",
                true,
            )?;
            let emp_unauthorized = AuthService::authenticate(conn, "emp_sales_only", "EmpPass123!")?;

            // 5. Seed Pre-existing baseline data to verify non-interference:
            // - Supplier with 500,000 cents outstanding
            conn.execute(
                "INSERT INTO suppliers (id, name, phone, address, current_outstanding_cents, is_active, created_at, updated_at)
                 VALUES ('supp_base', 'Base Supplier', '+919876543210', 'Base Addr', 500000, 1, '2026-09-13T10:00:00Z', '2026-09-13T10:00:00Z')",
                [],
            )?;

            // - Customer with 250,000 cents outstanding credit
            conn.execute(
                "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
                 VALUES ('cust_base', 'Base Customer', '+919876543211', 'Base Addr', 250000, 1, '2026-09-13T10:00:00Z', '2026-09-13T10:00:00Z')",
                [],
            )?;

            // - Product with inventory
            conn.execute(
                "INSERT INTO products (id, business_id, name, product_type, unit, cost_price_cents, selling_price_cents, min_stock_level, is_active, created_at, updated_at)
                 VALUES ('prod_base', 'biz_test', 'Base Product', 'STANDARD', 'PIECE', 10000, 15000, 5000, 1, '2026-09-13T10:00:00Z', '2026-09-13T10:00:00Z')",
                [],
            )?;
            conn.execute(
                "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at)
                 VALUES ('inv_base', 'prod_base', 42000, '2026-09-13T10:00:00Z')",
                [],
            )?;

            // - Pre-existing Purchase
            conn.execute(
                "INSERT INTO purchases (id, purchase_number, supplier_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_method, purchase_date, user_id, created_at)
                 VALUES ('pur_base', 'PO-BASE-001', 'supp_base', 500000, 0, 500000, NULL, '2026-09-13', ?1, '2026-09-13T10:00:00Z')",
                params![admin.user_id()],
            )?;

            // - Pre-existing Sale
            conn.execute(
                "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
                 VALUES ('sale_base', 'INV-BASE-001', 'cust_base', 250000, 0, 250000, 'CREDIT', ?1, '2026-09-13', '2026-09-13T10:00:00Z')",
                params![admin.user_id()],
            )?;

            Ok((admin, emp_expenses, emp_unauthorized))
        })
        .expect("Test context setup failed");

    (db, session, cache, admin, emp_expenses, emp_unauthorized)
}

// ------------------------------------------------------------------------------------------------
// 1. Create Valid Expense & 2. Expense Persists Correctly & 3. Integer Money Representation
// ------------------------------------------------------------------------------------------------
#[test]
fn test_create_valid_expense_persists_in_integer_cents() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));

    let prep_input = PrepareExpenseIpcInput {
        expense_name: "Store Monthly Rent".to_string(),
        amount_cents: 1500000, // ₹15,000.00
        category: "RENT".to_string(),
        expense_date: "2026-10-01".to_string(),
        expense_time: "10:30".to_string(),
        notes: Some("Rent for October 2026".to_string()),
    };

    let quote = prepare_expense_inner(&db, &session, &cache, prep_input)
        .expect("Preparation should succeed");

    assert_eq!(quote.expense_name, "Store Monthly Rent");
    assert_eq!(quote.amount_cents, 1500000);
    assert_eq!(quote.category, "RENT");
    assert_eq!(quote.expense_date, "2026-10-01");
    assert_eq!(quote.expense_time, "10:30");

    let confirm_input = ConfirmExpenseIpcInput {
        preparation_token: quote.preparation_token,
    };

    let receipt = confirm_expense_inner(&db, &session, &cache, confirm_input)
        .expect("Confirmation should succeed");

    assert_eq!(receipt.expense_name, "Store Monthly Rent");
    assert_eq!(receipt.amount_cents, 1500000);
    assert_eq!(receipt.category, "RENT");
    assert_eq!(receipt.expense_date, "2026-10-01");
    assert_eq!(receipt.expense_time, "10:30");
    assert_eq!(receipt.user_id, admin.user_id());
    assert_eq!(receipt.notes.as_deref(), Some("Rent for October 2026"));

    // Verify persisted directly in SQLite
    db.with_connection(|conn| {
        let (id, name, amt, cat, raw_date, notes, uid): (
            String,
            String,
            i64,
            String,
            String,
            Option<String>,
            String,
        ) = conn.query_row(
            "SELECT id, expense_name, amount_cents, category, expense_date, notes, user_id
             FROM expenses WHERE id = ?1",
            params![receipt.expense_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )?;

        assert_eq!(id, receipt.expense_id);
        assert_eq!(name, "Store Monthly Rent");
        assert_eq!(amt, 1500000); // Exact integer cents
        assert_eq!(cat, "RENT");
        assert_eq!(raw_date, "2026-10-01 10:30");
        assert_eq!(notes.as_deref(), Some("Rent for October 2026"));
        assert_eq!(uid, admin.user_id());
        Ok(())
    })
    .expect("Direct DB check should succeed");
}

// ------------------------------------------------------------------------------------------------
// 4. Empty Name Rejected
// ------------------------------------------------------------------------------------------------
#[test]
fn test_empty_expense_name_rejected() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin));

    let prep_input = PrepareExpenseIpcInput {
        expense_name: "   ".to_string(),
        amount_cents: 50000,
        category: "ELECTRICITY".to_string(),
        expense_date: "2026-10-01".to_string(),
        expense_time: "14:00".to_string(),
        notes: None,
    };

    let result = prepare_expense_inner(&db, &session, &cache, prep_input);
    assert!(result.is_err());
    assert!(result.unwrap_err().contains("Expense name cannot be empty"));
}

// ------------------------------------------------------------------------------------------------
// 5. Zero Amount Rejected
// ------------------------------------------------------------------------------------------------
#[test]
fn test_zero_amount_rejected() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin));

    let prep_input = PrepareExpenseIpcInput {
        expense_name: "Zero Expense".to_string(),
        amount_cents: 0,
        category: "WATER".to_string(),
        expense_date: "2026-10-01".to_string(),
        expense_time: "14:00".to_string(),
        notes: None,
    };

    let result = prepare_expense_inner(&db, &session, &cache, prep_input);
    assert!(result.is_err());
    assert!(result.unwrap_err().contains("Expense amount must be strictly positive"));
}

// ------------------------------------------------------------------------------------------------
// 6. Negative Amount Rejected
// ------------------------------------------------------------------------------------------------
#[test]
fn test_negative_amount_rejected() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin));

    let prep_input = PrepareExpenseIpcInput {
        expense_name: "Negative Expense".to_string(),
        amount_cents: -5000,
        category: "TRANSPORT".to_string(),
        expense_date: "2026-10-01".to_string(),
        expense_time: "14:00".to_string(),
        notes: None,
    };

    let result = prepare_expense_inner(&db, &session, &cache, prep_input);
    assert!(result.is_err());
    assert!(result.unwrap_err().contains("Expense amount must be strictly positive"));
}

// ------------------------------------------------------------------------------------------------
// 7. Invalid Category Rejected
// ------------------------------------------------------------------------------------------------
#[test]
fn test_invalid_category_rejected() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin));

    let prep_input = PrepareExpenseIpcInput {
        expense_name: "Cryptocurrency Speculation".to_string(),
        amount_cents: 100000,
        category: "BITCOIN_PURCHASE".to_string(),
        expense_date: "2026-10-01".to_string(),
        expense_time: "14:00".to_string(),
        notes: None,
    };

    let result = prepare_expense_inner(&db, &session, &cache, prep_input);
    assert!(result.is_err());
    assert!(result.unwrap_err().contains("Invalid expense category"));
}

// ------------------------------------------------------------------------------------------------
// 8. Invalid Date / Time Rejected
// ------------------------------------------------------------------------------------------------
#[test]
fn test_invalid_date_and_time_rejected() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin));

    // Invalid date format
    let bad_date_input = PrepareExpenseIpcInput {
        expense_name: "Internet Bill".to_string(),
        amount_cents: 99900,
        category: "INTERNET".to_string(),
        expense_date: "01-10-2026".to_string(),
        expense_time: "10:00".to_string(),
        notes: None,
    };
    let err = prepare_expense_inner(&db, &session, &cache, bad_date_input).unwrap_err();
    assert!(err.contains("Expense date must be in YYYY-MM-DD format"));

    // Invalid day for month
    let bad_day_input = PrepareExpenseIpcInput {
        expense_name: "Internet Bill".to_string(),
        amount_cents: 99900,
        category: "INTERNET".to_string(),
        expense_date: "2026-02-31".to_string(),
        expense_time: "10:00".to_string(),
        notes: None,
    };
    let err2 = prepare_expense_inner(&db, &session, &cache, bad_day_input).unwrap_err();
    assert!(err2.contains("is invalid for month"));

    // Invalid time hours
    let bad_time_input = PrepareExpenseIpcInput {
        expense_name: "Internet Bill".to_string(),
        amount_cents: 99900,
        category: "INTERNET".to_string(),
        expense_date: "2026-10-01".to_string(),
        expense_time: "25:00".to_string(),
        notes: None,
    };
    let err3 = prepare_expense_inner(&db, &session, &cache, bad_time_input).unwrap_err();
    assert!(err3.contains("Hours must be between 00 and 23"));

    // Invalid time minutes
    let bad_min_input = PrepareExpenseIpcInput {
        expense_name: "Internet Bill".to_string(),
        amount_cents: 99900,
        category: "INTERNET".to_string(),
        expense_date: "2026-10-01".to_string(),
        expense_time: "12:75".to_string(),
        notes: None,
    };
    let err4 = prepare_expense_inner(&db, &session, &cache, bad_min_input).unwrap_err();
    assert!(err4.contains("Minutes must be between 00 and 59"));
}

// ------------------------------------------------------------------------------------------------
// 9. Unauthorized Employee Rejected & 10. Authorized Employee Allowed
// ------------------------------------------------------------------------------------------------
#[test]
fn test_unauthorized_employee_rejected_and_authorized_allowed() {
    let (db, session, cache, _, emp_expenses, emp_unauthorized) = setup_test_context();

    // 1. Unauthorized employee attempt -> Rejected
    session.set_identity(Some(emp_unauthorized));
    let unauthorized_input = PrepareExpenseIpcInput {
        expense_name: "Staff Snacks".to_string(),
        amount_cents: 25000,
        category: "TEA_SNACKS".to_string(),
        expense_date: "2026-10-01".to_string(),
        expense_time: "16:00".to_string(),
        notes: None,
    };
    let unauth_res = prepare_expense_inner(&db, &session, &cache, unauthorized_input.clone());
    assert!(unauth_res.is_err());
    assert!(unauth_res.unwrap_err().contains("Permission denied"));

    // 2. Authorized employee attempt -> Allowed
    session.set_identity(Some(emp_expenses.clone()));
    let quote = prepare_expense_inner(&db, &session, &cache, unauthorized_input)
        .expect("Authorized employee should be allowed to prepare expense");

    let confirm_res = confirm_expense_inner(
        &db,
        &session,
        &cache,
        ConfirmExpenseIpcInput {
            preparation_token: quote.preparation_token,
        },
    )
    .expect("Authorized employee should be allowed to confirm expense");

    assert_eq!(confirm_res.user_id, emp_expenses.user_id());
    assert_eq!(confirm_res.expense_name, "Staff Snacks");
    assert_eq!(confirm_res.amount_cents, 25000);
}

// ------------------------------------------------------------------------------------------------
// 11. Admin Allowed
// ------------------------------------------------------------------------------------------------
#[test]
fn test_admin_has_full_expenses_access() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));

    let prep = prepare_expense_inner(
        &db,
        &session,
        &cache,
        PrepareExpenseIpcInput {
            expense_name: "Office Generator Maintenance".to_string(),
            amount_cents: 350000,
            category: "MAINTENANCE".to_string(),
            expense_date: "2026-10-01".to_string(),
            expense_time: "11:15".to_string(),
            notes: Some("Oil change and filters".to_string()),
        },
    )
    .expect("Admin should be allowed");

    let receipt = confirm_expense_inner(
        &db,
        &session,
        &cache,
        ConfirmExpenseIpcInput {
            preparation_token: prep.preparation_token,
        },
    )
    .expect("Admin should confirm");

    assert_eq!(receipt.user_id, admin.user_id());
    assert_eq!(receipt.amount_cents, 350000);
}

// ------------------------------------------------------------------------------------------------
// 12. Review/Cancel Causes Zero Database Mutation
// ------------------------------------------------------------------------------------------------
#[test]
fn test_review_cancel_causes_no_database_mutation() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin));

    let initial_count: i64 = db
        .with_connection(|conn| {
            Ok(conn.query_row("SELECT COUNT(*) FROM expenses", [], |r| r.get(0))?)
        })
        .unwrap();

    let prep_input = PrepareExpenseIpcInput {
        expense_name: "Cancelled Quote Expense".to_string(),
        amount_cents: 800000,
        category: "UTILITIES".to_string(),
        expense_date: "2026-10-01".to_string(),
        expense_time: "15:45".to_string(),
        notes: Some("Merchant is reviewing this quote".to_string()),
    };

    let quote = prepare_expense_inner(&db, &session, &cache, prep_input)
        .expect("Preparation should succeed");

    assert!(!quote.preparation_token.is_empty());

    // Merchant decides NOT to confirm (review canceled)
    // Inspect database: count must be strictly equal to initial count
    let count_after_cancel: i64 = db
        .with_connection(|conn| {
            Ok(conn.query_row("SELECT COUNT(*) FROM expenses", [], |r| r.get(0))?)
        })
        .unwrap();

    assert_eq!(count_after_cancel, initial_count);

    // Also audit logs must have no new entries
    let audit_count: i64 = db
        .with_connection(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM audit_logs WHERE action = 'EXPENSE_RECORDED'",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();

    assert_eq!(audit_count, 0);
}

// ------------------------------------------------------------------------------------------------
// 13. Confirmation Creates Exactly One Expense & 14. Creates Audit Entry & 15. Actor Identity Correct
// ------------------------------------------------------------------------------------------------
#[test]
fn test_confirmation_creates_one_expense_and_audit_entry_with_actor() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));

    let prep = prepare_expense_inner(
        &db,
        &session,
        &cache,
        PrepareExpenseIpcInput {
            expense_name: "Packaging Boxes".to_string(),
            amount_cents: 45000,
            category: "PACKAGING".to_string(),
            expense_date: "2026-10-01".to_string(),
            expense_time: "09:00".to_string(),
            notes: Some("50 corrugated boxes".to_string()),
        },
    )
    .unwrap();

    let receipt = confirm_expense_inner(
        &db,
        &session,
        &cache,
        ConfirmExpenseIpcInput {
            preparation_token: prep.preparation_token.clone(),
        },
    )
    .unwrap();

    db.with_connection(|conn| {
        // Exactly one expense
        let exp_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM expenses WHERE id = ?1",
            params![receipt.expense_id],
            |r| r.get(0),
        )?;
        assert_eq!(exp_count, 1);

        // Audit entry exists with WHO, WHAT, WHEN
        let (audit_user_id, action, entity_type, entity_id, details): (
            String,
            String,
            String,
            String,
            String,
        ) = conn.query_row(
            "SELECT user_id, action, entity_type, entity_id, details
             FROM audit_logs
             WHERE entity_id = ?1",
            params![receipt.expense_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;

        assert_eq!(audit_user_id, admin.user_id());
        assert_eq!(action, "EXPENSE_RECORDED");
        assert_eq!(entity_type, "expenses");
        assert_eq!(entity_id, receipt.expense_id);
        assert!(details.contains("Packaging Boxes"));
        assert!(details.contains("45000"));
        assert!(details.contains(&admin.user_id()));
        Ok(())
    })
    .unwrap();

    // Replay attempt with same token must fail (Single-use token consumption)
    let replay_res = confirm_expense_inner(
        &db,
        &session,
        &cache,
        ConfirmExpenseIpcInput {
            preparation_token: prep.preparation_token,
        },
    );
    assert!(replay_res.is_err());
    assert!(replay_res.unwrap_err().contains("StaleOrInvalidPreparation"));
}

// ------------------------------------------------------------------------------------------------
// 16. Atomic Rollback on Failure
// ------------------------------------------------------------------------------------------------
#[test]
fn test_atomic_rollback_on_failure() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin));

    let prep = prepare_expense_inner(
        &db,
        &session,
        &cache,
        PrepareExpenseIpcInput {
            expense_name: "Corrupt Candidate".to_string(),
            amount_cents: 120000,
            category: "MISCELLANEOUS".to_string(),
            expense_date: "2026-10-01".to_string(),
            expense_time: "12:00".to_string(),
            notes: None,
        },
    )
    .unwrap();

    // Mutate memory cache to simulate an invalid amount at confirm time
    {
        let mut guard = cache.entries.lock().unwrap();
        for ((_, _), cached_entry) in guard.iter_mut() {
            cached_entry.amount_cents = -100;
        }
    }

    let confirm_res = confirm_expense_inner(
        &db,
        &session,
        &cache,
        ConfirmExpenseIpcInput {
            preparation_token: prep.preparation_token,
        },
    );

    assert!(confirm_res.is_err());

    // Verify 0 expenses inserted and 0 audit entries
    db.with_connection(|conn| {
        let exp_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM expenses WHERE expense_name = 'Corrupt Candidate'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(exp_count, 0);

        let audit_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM audit_logs WHERE details LIKE '%Corrupt Candidate%'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(audit_count, 0);
        Ok(())
    })
    .unwrap();
}

// ------------------------------------------------------------------------------------------------
// 17. Offline Expense Creation Works
// ------------------------------------------------------------------------------------------------
#[test]
fn test_offline_expense_creation_works() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin));

    // System runs strictly in-process with local SQLite (no network socket)
    let prep = prepare_expense_inner(
        &db,
        &session,
        &cache,
        PrepareExpenseIpcInput {
            expense_name: "Emergency Offline Generator Fuel".to_string(),
            amount_cents: 200000,
            category: "UTILITIES".to_string(),
            expense_date: "2026-10-01".to_string(),
            expense_time: "13:30".to_string(),
            notes: Some("Recorded with zero internet".to_string()),
        },
    )
    .expect("Must work offline");

    let receipt = confirm_expense_inner(
        &db,
        &session,
        &cache,
        ConfirmExpenseIpcInput {
            preparation_token: prep.preparation_token,
        },
    )
    .expect("Must confirm offline");

    assert_eq!(receipt.expense_name, "Emergency Offline Generator Fuel");
    assert_eq!(receipt.amount_cents, 200000);
}

// ------------------------------------------------------------------------------------------------
// 18. Existing Sales, 19. Existing Purchases, 20. Supplier Outstanding, 21. Customer Outstanding, 22. Inventory Remain Unchanged
// ------------------------------------------------------------------------------------------------
#[test]
fn test_expenses_do_not_alter_sales_purchases_outstanding_or_inventory() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin));

    // Read baseline values
    let (base_sales, base_purchases, base_supp_out, base_cust_cred, base_stock) = db
        .with_connection(|conn| {
            let s: i64 = conn.query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))?;
            let p: i64 = conn.query_row("SELECT COUNT(*) FROM purchases", [], |r| r.get(0))?;
            let so: i64 = conn.query_row(
                "SELECT current_outstanding_cents FROM suppliers WHERE id = 'supp_base'",
                [],
                |r| r.get(0),
            )?;
            let cc: i64 = conn.query_row(
                "SELECT current_credit_cents FROM customers WHERE id = 'cust_base'",
                [],
                |r| r.get(0),
            )?;
            let st: i64 = conn.query_row(
                "SELECT current_quantity FROM inventory WHERE product_id = 'prod_base'",
                [],
                |r| r.get(0),
            )?;
            Ok((s, p, so, cc, st))
        })
        .unwrap();

    assert_eq!(base_sales, 1);
    assert_eq!(base_purchases, 1);
    assert_eq!(base_supp_out, 500000);
    assert_eq!(base_cust_cred, 250000);
    assert_eq!(base_stock, 42000);

    // Fail on any write, including edits that preserve counts or balances.
    db.with_connection(|conn| {
        for table in [
            "sales", "sale_items", "purchases", "purchase_items", "products", "inventory",
            "stock_movements", "stock_corrections", "supplier_ledger", "customer_ledger",
            "payments", "returns", "return_items", "suppliers", "customers",
        ] {
            for action in ["INSERT", "UPDATE", "DELETE"] {
                conn.execute_batch(&format!(
                    "CREATE TEMP TRIGGER guard_{table}_{action} BEFORE {action} ON {table}
                     BEGIN SELECT RAISE(ABORT, 'Unexpected {action} on {table}'); END;"
                ))?;
            }
        }
        Ok(())
    }).unwrap();

    // Record an expense
    let prep = prepare_expense_inner(
        &db,
        &session,
        &cache,
        PrepareExpenseIpcInput {
            expense_name: "Staff Monthly Salary".to_string(),
            amount_cents: 2500000,
            category: "SALARY".to_string(),
            expense_date: "2026-10-01".to_string(),
            expense_time: "18:00".to_string(),
            notes: Some("Salary payout".to_string()),
        },
    )
    .unwrap();

    let _receipt = confirm_expense_inner(
        &db,
        &session,
        &cache,
        ConfirmExpenseIpcInput {
            preparation_token: prep.preparation_token,
        },
    )
    .unwrap();

    // Verify baseline financial metrics are 100% unchanged
    db.with_connection(|conn| {
        let s_after: i64 = conn.query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))?;
        let p_after: i64 = conn.query_row("SELECT COUNT(*) FROM purchases", [], |r| r.get(0))?;
        let so_after: i64 = conn.query_row(
            "SELECT current_outstanding_cents FROM suppliers WHERE id = 'supp_base'",
            [],
            |r| r.get(0),
        )?;
        let cc_after: i64 = conn.query_row(
            "SELECT current_credit_cents FROM customers WHERE id = 'cust_base'",
            [],
            |r| r.get(0),
        )?;
        let st_after: i64 = conn.query_row(
            "SELECT current_quantity FROM inventory WHERE product_id = 'prod_base'",
            [],
            |r| r.get(0),
        )?;

        assert_eq!(s_after, base_sales, "Sales count must not change");
        assert_eq!(p_after, base_purchases, "Purchases count must not change");
        assert_eq!(so_after, base_supp_out, "Supplier outstanding must not change");
        assert_eq!(cc_after, base_cust_cred, "Customer credit must not change");
        assert_eq!(st_after, base_stock, "Inventory stock must not change");
        Ok(())
    })
    .unwrap();
}

// ------------------------------------------------------------------------------------------------
// 23. Multiple Expenses Can Be Recorded Independently & 24. Expense History/List Returns Correct Records
// ------------------------------------------------------------------------------------------------
#[test]
fn test_multiple_expenses_recorded_independently_and_summary_list_correct() {
    let (db, session, cache, admin, emp_expenses, _) = setup_test_context();

    // Expense 1 by Admin: Electricity
    session.set_identity(Some(admin.clone()));
    let prep1 = prepare_expense_inner(
        &db,
        &session,
        &cache,
        PrepareExpenseIpcInput {
            expense_name: "Power Corporation Bill".to_string(),
            amount_cents: 750000,
            category: "ELECTRICITY".to_string(),
            expense_date: "2026-10-01".to_string(),
            expense_time: "10:00".to_string(),
            notes: Some("Substation unit 1".to_string()),
        },
    )
    .unwrap();
    let r1 = confirm_expense_inner(
        &db,
        &session,
        &cache,
        ConfirmExpenseIpcInput {
            preparation_token: prep1.preparation_token,
        },
    )
    .unwrap();

    // Expense 2 by Employee: Transport
    session.set_identity(Some(emp_expenses.clone()));
    let prep2 = prepare_expense_inner(
        &db,
        &session,
        &cache,
        PrepareExpenseIpcInput {
            expense_name: "Goods Van Fuel".to_string(),
            amount_cents: 250000,
            category: "TRANSPORT".to_string(),
            expense_date: "2026-10-01".to_string(),
            expense_time: "11:30".to_string(),
            notes: Some("Diesel 25L".to_string()),
        },
    )
    .unwrap();
    let r2 = confirm_expense_inner(
        &db,
        &session,
        &cache,
        ConfirmExpenseIpcInput {
            preparation_token: prep2.preparation_token,
        },
    )
    .unwrap();

    // Expense 3 by Admin: Water
    session.set_identity(Some(admin.clone()));
    let prep3 = prepare_expense_inner(
        &db,
        &session,
        &cache,
        PrepareExpenseIpcInput {
            expense_name: "Water Supply Bill".to_string(),
            amount_cents: 120000,
            category: "WATER".to_string(),
            expense_date: "2026-10-01".to_string(),
            expense_time: "14:15".to_string(),
            notes: None,
        },
    )
    .unwrap();
    let r3 = confirm_expense_inner(
        &db,
        &session,
        &cache,
        ConfirmExpenseIpcInput {
            preparation_token: prep3.preparation_token,
        },
    )
    .unwrap();

    // Fetch summary
    let summary = get_expenses_summary_inner(&db, &session).expect("Summary should succeed");

    assert_eq!(summary.expenses.len(), 3);
    assert_eq!(summary.total_amount_cents, 750000 + 250000 + 120000); // 1,120,000 cents (₹11,200.00)

    let ids: Vec<String> = summary.expenses.iter().map(|e| e.id.clone()).collect();
    assert!(ids.contains(&r1.expense_id));
    assert!(ids.contains(&r2.expense_id));
    assert!(ids.contains(&r3.expense_id));

    // Verify actor association in summary
    let r2_item = summary.expenses.iter().find(|e| e.id == r2.expense_id).unwrap();
    assert_eq!(r2_item.user_id, emp_expenses.user_id());
    assert_eq!(r2_item.user_name.as_deref(), Some("emp_expenses"));
    assert_eq!(r2_item.category, "TRANSPORT");
    assert_eq!(r2_item.amount_cents, 250000);
    assert_eq!(r2_item.expense_date, "2026-10-01");
    assert_eq!(r2_item.expense_time, "11:30");

    let r1_item = summary.expenses.iter().find(|e| e.id == r1.expense_id).unwrap();
    assert_eq!(r1_item.user_id, admin.user_id());
    assert_eq!(r1_item.user_name.as_deref(), Some("admin_test"));
    assert_eq!(r1_item.category, "ELECTRICITY");
    assert_eq!(r1_item.amount_cents, 750000);
}

fn expense() -> PrepareExpenseIpcInput {
    PrepareExpenseIpcInput {
        expense_name: "  चाय  ".into(),
        amount_cents: 29,
        category: "tea snacks".into(),
        expense_date: "2028-02-29".into(),
        expense_time: "08:05:03".into(),
        notes: None,
    }
}

fn token(value: &str) -> ConfirmExpenseIpcInput {
    ConfirmExpenseIpcInput { preparation_token: value.into() }
}

#[test]
fn session_change_cancellation_and_revocation_invalidate_quotes() {
    use desktop_lib::commands::{cancel_expense_inner, logout_inner};
    let (db, session, cache, admin, employee, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));
    let prepare = || prepare_expense_inner(&db, &session, &cache, expense()).unwrap().preparation_token;
    let rejected = |key: &str| assert!(confirm_expense_inner(&db, &session, &cache, token(key)).is_err());

    let cancelled = prepare();
    cancel_expense_inner(&session, &cache, token(&cancelled)).unwrap();
    rejected(&cancelled);

    // A single runtime logout must purge multiple registered caches together.
    use desktop_lib::commands::{
        prepare_supplier_payment_inner, PrepareSupplierPaymentIpcInput, PreparedSupplierPaymentCache,
    };
    let supplier_cache = PreparedSupplierPaymentCache::default();
    prepare_supplier_payment_inner(&db, &session, &supplier_cache, PrepareSupplierPaymentIpcInput {
        supplier_id: "supp_base".into(),
        amount_cents: 100,
        payment_method: "CASH".into(),
        notes: None,
    }).unwrap();
    assert_eq!(supplier_cache.entries.lock().unwrap().len(), 1);
    let stale = prepare();
    logout_inner(&session).unwrap();
    assert!(cache.entries.lock().unwrap().is_empty());
    assert!(supplier_cache.entries.lock().unwrap().is_empty());
    rejected(&stale);
    session.set_identity(Some(admin.clone()));
    rejected(&stale);
    let switched = prepare();
    session.set_identity(Some(employee.clone()));
    rejected(&switched);
    rejected(&stale);

    let revoked = prepare();
    db.with_connection(|conn| {
        AuthService::set_employee_permission(conn, &admin, employee.user_id(), "EXPENSES", false)?;
        Ok(())
    }).unwrap();
    rejected(&revoked);
    session.set_identity(Some(admin));
    assert_eq!(get_expenses_summary_inner(&db, &session).unwrap().total_count, 0);
}

#[test]
fn concurrent_confirm_commits_once_and_survives_reopen() {
    use desktop_lib::commands::get_unified_transactions_inner;
    let path = std::env::temp_dir().join(format!("expense-{}-{}.sqlite", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let (db, session, cache, admin, _, _) = setup_with_db(DatabaseManager::open_desktop(&path).unwrap());
    session.set_identity(Some(admin));
    let quote = prepare_expense_inner(&db, &session, &cache, expense()).unwrap();
    let confirm = || confirm_expense_inner(&db, &session, &cache, token(&quote.preparation_token));
    std::thread::scope(|scope| {
        let first = scope.spawn(confirm);
        let second = scope.spawn(confirm);
        assert_ne!(first.join().unwrap().is_ok(), second.join().unwrap().is_ok());
    });
    drop(db);
    let db = DatabaseManager::open_desktop(&path).unwrap();
    let summary = get_expenses_summary_inner(&db, &session).unwrap();
    assert_eq!(summary.total_amount_cents, 29);
    assert_eq!(summary.total_count, 1);
    assert_eq!(summary.expenses[0].expense_name, "चाय");
    let history = get_unified_transactions_inner(&db, &session).unwrap();
    assert_eq!(history.total_expenses_cents, 29);
    assert_eq!(history.transactions.iter().filter(|t| t.transaction_type == "EXPENSE" && t.id == quote.expense_id).count(), 1);
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn invalid_inputs_and_audit_failure_leave_no_expense() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin));
    for invalid in [
        PrepareExpenseIpcInput { expense_date: "2027-02-29".into(), ..expense() },
        PrepareExpenseIpcInput { expense_time: "8:5".into(), ..expense() },
        PrepareExpenseIpcInput { amount_cents: 1_i64 << 53, ..expense() },
    ] {
        assert!(prepare_expense_inner(&db, &session, &cache, invalid).is_err());
    }
    db.with_connection(|conn| {
        conn.execute_batch("CREATE TEMP TRIGGER fail_expense_audit BEFORE INSERT ON audit_logs
            WHEN NEW.action = 'EXPENSE_RECORDED' BEGIN SELECT RAISE(ABORT, 'audit failure'); END;")?;
        Ok(())
    }).unwrap();
    let quote = prepare_expense_inner(&db, &session, &cache, expense()).unwrap();
    let result = confirm_expense_inner(&db, &session, &cache, token(&quote.preparation_token));
    assert!(result.unwrap_err().contains("audit failure"));
    assert_eq!(get_expenses_summary_inner(&db, &session).unwrap().total_count, 0);
}
