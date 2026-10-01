use desktop_lib::auth::AuthService;
use desktop_lib::commands::{
    confirm_supplier_payment_inner, get_supplier_ledger_history_inner,
    get_suppliers_summary_inner, prepare_supplier_payment_inner, AuthSession,
    ConfirmSupplierPaymentIpcInput, PrepareSupplierPaymentIpcInput,
    PreparedSupplierPaymentCache,
};
use desktop_lib::db::DatabaseManager;
use rusqlite::params;
use std::sync::Arc;
use std::thread;

/// Setup test database with seed business, suppliers, purchases, and admin/employee users.
fn setup_test_context() -> (
    DatabaseManager,
    AuthSession,
    PreparedSupplierPaymentCache,
    desktop_lib::auth::AuthenticatedIdentity,
    desktop_lib::auth::AuthenticatedIdentity,
    desktop_lib::auth::AuthenticatedIdentity,
) {
    let db = DatabaseManager::open_in_memory().expect("Failed to open test database");
    let session = AuthSession::default();
    let cache = PreparedSupplierPaymentCache::default();

    let (admin, emp_suppliers, emp_unauthorized) = db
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

            // 3. Create Employee with canonical SUPPLIERS permission
            let emp_s_id = AuthService::create_employee(
                conn,
                &admin_id,
                "emp_suppliers",
                "EmpPass123!",
            )?;
            AuthService::set_employee_permission(
                conn,
                &admin_id,
                &emp_s_id,
                "SUPPLIERS",
                true,
            )?;
            let emp_suppliers = AuthService::authenticate(conn, "emp_suppliers", "EmpPass123!")?;

            // 4. Create Employee with PURCHASES permission ONLY (unauthorized for SUPPLIERS directly)
            let emp_unauth_id = AuthService::create_employee(
                conn,
                &admin_id,
                "emp_purchases_only",
                "EmpPass123!",
            )?;
            AuthService::set_employee_permission(
                conn,
                &admin_id,
                &emp_unauth_id,
                "PURCHASES",
                true,
            )?;
            let emp_unauthorized = AuthService::authenticate(conn, "emp_purchases_only", "EmpPass123!")?;

            // 5. Seed Test Suppliers:
            // - Supplier A: Agro Seeds Ltd (₹5,000.00 outstanding = 500,000 cents)
            conn.execute(
                "INSERT INTO suppliers (id, name, phone, address, current_outstanding_cents, is_active, created_at, updated_at)
                 VALUES ('supp_agro', 'Agro Seeds Ltd', '+919876543210', 'Warehouse 4, Mandi Yard', 500000, 1, '2026-09-13T10:00:00Z', '2026-09-13T10:00:00Z')",
                [],
            )?;

            // - Supplier B: Bharat Fertilizers (₹2,500.00 outstanding = 250,000 cents)
            conn.execute(
                "INSERT INTO suppliers (id, name, phone, address, current_outstanding_cents, is_active, created_at, updated_at)
                 VALUES ('supp_bharat', 'Bharat Fertilizers', '+919876543211', 'Industrial Area, Phase 2', 250000, 1, '2026-09-13T10:05:00Z', '2026-09-13T10:05:00Z')",
                [],
            )?;

            // - Supplier C: Inactive Supplier (₹1,000.00 outstanding = 100,000 cents, is_active = 0)
            conn.execute(
                "INSERT INTO suppliers (id, name, phone, address, current_outstanding_cents, is_active, created_at, updated_at)
                 VALUES ('supp_inactive', 'Inactive Supplier Co', '+919876543212', 'Old Mill Road', 100000, 0, '2026-09-13T10:10:00Z', '2026-09-13T10:10:00Z')",
                [],
            )?;

            // Initial ledger entry for Agro Seeds
            conn.execute(
                "INSERT INTO supplier_ledger (id, supplier_id, entry_type, amount_cents, balance_before_cents, balance_after_cents, reference_type, reference_id, notes, user_id, created_at)
                 VALUES ('sleg_init_agro', 'supp_agro', 'PURCHASE_CREDIT', 500000, 0, 500000, 'PURCHASE', 'purch_init_01', 'Initial purchase invoice credit', ?1, '2026-09-13T10:00:00Z')",
                params![admin.user_id()],
            )?;

            Ok((admin, emp_suppliers, emp_unauthorized))
        })
        .expect("Failed to seed test database context");

    (db, session, cache, admin, emp_suppliers, emp_unauthorized)
}

// ------------------------------------------------------------------------------------------------
// 1. FULL SUPPLIER PAYMENT
// ------------------------------------------------------------------------------------------------
#[test]
fn test_01_full_supplier_payment() {
    let (db, session, cache, admin, _emp_s, _emp_u) = setup_test_context();
    session.set_identity(Some(admin));

    // Full payment: exactly ₹5,000.00 (500,000 cents)
    let quote = prepare_supplier_payment_inner(
        &db,
        &session,
        &cache,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_agro".to_string(),
            amount_cents: 500000,
            payment_method: "BANK_TRANSFER".to_string(),
            notes: Some("Settling full outstanding balance".to_string()),
        },
    ).expect("Preparation failed");

    assert_eq!(quote.amount_cents, 500000);
    assert_eq!(quote.balance_before_cents, 500000);
    assert_eq!(quote.balance_after_cents, 0);
    assert_eq!(quote.supplier_name, "Agro Seeds Ltd");

    let receipt = confirm_supplier_payment_inner(
        &db,
        &session,
        &cache,
        ConfirmSupplierPaymentIpcInput {
            preparation_token: quote.preparation_token,
        },
    ).expect("Confirmation failed");

    assert_eq!(receipt.amount_cents, 500000);
    assert_eq!(receipt.balance_before_cents, 500000);
    assert_eq!(receipt.balance_after_cents, 0);
    assert_eq!(receipt.payment_method, "BANK_TRANSFER");
}

// ------------------------------------------------------------------------------------------------
// 2. PARTIAL SUPPLIER PAYMENT
// ------------------------------------------------------------------------------------------------
#[test]
fn test_02_partial_supplier_payment() {
    let (db, session, cache, admin, _emp_s, _emp_u) = setup_test_context();
    session.set_identity(Some(admin));

    // Partial payment: ₹2,000.00 (200,000 cents) out of ₹5,000.00
    let quote = prepare_supplier_payment_inner(
        &db,
        &session,
        &cache,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_agro".to_string(),
            amount_cents: 200000,
            payment_method: "UPI".to_string(),
            notes: Some("Partial payment instalment".to_string()),
        },
    ).expect("Preparation failed");

    assert_eq!(quote.amount_cents, 200000);
    assert_eq!(quote.balance_before_cents, 500000);
    assert_eq!(quote.balance_after_cents, 300000);

    let receipt = confirm_supplier_payment_inner(
        &db,
        &session,
        &cache,
        ConfirmSupplierPaymentIpcInput {
            preparation_token: quote.preparation_token,
        },
    ).expect("Confirmation failed");

    assert_eq!(receipt.amount_cents, 200000);
    assert_eq!(receipt.balance_before_cents, 500000);
    assert_eq!(receipt.balance_after_cents, 300000);
    assert_eq!(receipt.payment_method, "UPI");
}

// ------------------------------------------------------------------------------------------------
// 3. OUTSTANDING BECOMES ZERO AFTER FULL PAYMENT
// ------------------------------------------------------------------------------------------------
#[test]
fn test_03_outstanding_becomes_zero_after_full_payment() {
    let (db, session, cache, admin, _emp_s, _emp_u) = setup_test_context();
    session.set_identity(Some(admin));

    let quote = prepare_supplier_payment_inner(
        &db,
        &session,
        &cache,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_agro".to_string(),
            amount_cents: 500000,
            payment_method: "CASH".to_string(),
            notes: None,
        },
    ).expect("Preparation failed");

    confirm_supplier_payment_inner(
        &db,
        &session,
        &cache,
        ConfirmSupplierPaymentIpcInput {
            preparation_token: quote.preparation_token,
        },
    ).expect("Confirmation failed");

    // Verify in database: current_outstanding_cents must be exactly 0
    let bal_db: i64 = db.with_connection(|conn| {
        let b: i64 = conn.query_row(
            "SELECT current_outstanding_cents FROM suppliers WHERE id = 'supp_agro'",
            [],
            |r| r.get(0),
        )?;
        Ok(b)
    }).unwrap();

    assert_eq!(bal_db, 0, "Supplier outstanding must be zero after full payment");
}

// ------------------------------------------------------------------------------------------------
// 4. OUTSTANDING DECREASES CORRECTLY AFTER PARTIAL PAYMENT
// ------------------------------------------------------------------------------------------------
#[test]
fn test_04_outstanding_decreases_correctly_after_partial_payment() {
    let (db, session, cache, admin, _emp_s, _emp_u) = setup_test_context();
    session.set_identity(Some(admin));

    let quote = prepare_supplier_payment_inner(
        &db,
        &session,
        &cache,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_bharat".to_string(),
            amount_cents: 100000, // Pay ₹1,000 out of ₹2,500
            payment_method: "CARD".to_string(),
            notes: Some("Credit card payment".to_string()),
        },
    ).expect("Preparation failed");

    confirm_supplier_payment_inner(
        &db,
        &session,
        &cache,
        ConfirmSupplierPaymentIpcInput {
            preparation_token: quote.preparation_token,
        },
    ).expect("Confirmation failed");

    // Verify in database: balance must decrease from 250,000 to 150,000
    let bal_db: i64 = db.with_connection(|conn| {
        let b: i64 = conn.query_row(
            "SELECT current_outstanding_cents FROM suppliers WHERE id = 'supp_bharat'",
            [],
            |r| r.get(0),
        )?;
        Ok(b)
    }).unwrap();

    assert_eq!(bal_db, 150000, "Supplier outstanding must decrease to remaining balance");
}

// ------------------------------------------------------------------------------------------------
// 5. REJECT ZERO PAYMENT
// ------------------------------------------------------------------------------------------------
#[test]
fn test_05_reject_zero_payment() {
    let (db, session, cache, admin, _emp_s, _emp_u) = setup_test_context();
    session.set_identity(Some(admin));

    let res = prepare_supplier_payment_inner(
        &db,
        &session,
        &cache,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_agro".to_string(),
            amount_cents: 0,
            payment_method: "CASH".to_string(),
            notes: None,
        },
    );

    assert!(res.is_err(), "Payment amount of 0 must be rejected");
}

// ------------------------------------------------------------------------------------------------
// 6. REJECT NEGATIVE PAYMENT
// ------------------------------------------------------------------------------------------------
#[test]
fn test_06_reject_negative_payment() {
    let (db, session, cache, admin, _emp_s, _emp_u) = setup_test_context();
    session.set_identity(Some(admin));

    let res = prepare_supplier_payment_inner(
        &db,
        &session,
        &cache,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_agro".to_string(),
            amount_cents: -50000,
            payment_method: "CASH".to_string(),
            notes: None,
        },
    );

    assert!(res.is_err(), "Negative payment amount must be rejected");
}

// ------------------------------------------------------------------------------------------------
// 7. REJECT PAYMENT GREATER THAN OUTSTANDING
// ------------------------------------------------------------------------------------------------
#[test]
fn test_07_reject_payment_greater_than_outstanding() {
    let (db, session, cache, admin, _emp_s, _emp_u) = setup_test_context();
    session.set_identity(Some(admin));

    // Agro owes 500,000 cents. Attempting to pay 600,000 cents must fail.
    let res = prepare_supplier_payment_inner(
        &db,
        &session,
        &cache,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_agro".to_string(),
            amount_cents: 600000,
            payment_method: "BANK_TRANSFER".to_string(),
            notes: None,
        },
    );

    assert!(res.is_err(), "Overpayment greater than current outstanding must be rejected");
}

// ------------------------------------------------------------------------------------------------
// 8. INVALID SUPPLIER REJECTED
// ------------------------------------------------------------------------------------------------
#[test]
fn test_08_invalid_supplier_rejected() {
    let (db, session, cache, admin, _emp_s, _emp_u) = setup_test_context();
    session.set_identity(Some(admin));

    // Non-existent supplier
    let res_none = prepare_supplier_payment_inner(
        &db,
        &session,
        &cache,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_ghost".to_string(),
            amount_cents: 10000,
            payment_method: "CASH".to_string(),
            notes: None,
        },
    );
    assert!(res_none.is_err(), "Non-existent supplier must be rejected");

    // Inactive supplier
    let res_inactive = prepare_supplier_payment_inner(
        &db,
        &session,
        &cache,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_inactive".to_string(),
            amount_cents: 10000,
            payment_method: "CASH".to_string(),
            notes: None,
        },
    );
    assert!(res_inactive.is_err(), "Inactive supplier must be rejected");
}

// ------------------------------------------------------------------------------------------------
// 9. UNAUTHORIZED EMPLOYEE REJECTED
// ------------------------------------------------------------------------------------------------
#[test]
fn test_09_unauthorized_employee_rejected() {
    let (db, session, cache, admin, emp_suppliers, emp_unauth) = setup_test_context();

    // 1. Employee with PURCHASES only (unauthorized for SUPPLIERS) -> REJECTED
    session.set_identity(Some(emp_unauth));
    let err_summary = get_suppliers_summary_inner(&db, &session);
    assert!(err_summary.is_err(), "Unauthorized employee must not access supplier summary");

    let err_prep = prepare_supplier_payment_inner(
        &db,
        &session,
        &cache,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_agro".to_string(),
            amount_cents: 100000,
            payment_method: "CASH".to_string(),
            notes: None,
        },
    );
    assert!(err_prep.is_err(), "Unauthorized employee must not prepare supplier payment");

    // 2. Employee with SUPPLIERS permission -> SUCCEEDS
    session.set_identity(Some(emp_suppliers));
    let ok_summary = get_suppliers_summary_inner(&db, &session);
    assert!(ok_summary.is_ok(), "Employee with SUPPLIERS permission must succeed");

    let ok_prep = prepare_supplier_payment_inner(
        &db,
        &session,
        &cache,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_agro".to_string(),
            amount_cents: 100000,
            payment_method: "CASH".to_string(),
            notes: None,
        },
    );
    assert!(ok_prep.is_ok(), "Employee with SUPPLIERS permission must prepare payment successfully");

    // 3. Admin -> SUCCEEDS
    session.set_identity(Some(admin));
    let ok_admin = get_suppliers_summary_inner(&db, &session);
    assert!(ok_admin.is_ok(), "Admin must always be authorized");
}

// ------------------------------------------------------------------------------------------------
// 10. PAYMENT CREATES SUPPLIER LEDGER/HISTORY ENTRY
// ------------------------------------------------------------------------------------------------
#[test]
fn test_10_payment_creates_supplier_ledger_and_history_entry() {
    let (db, session, cache, admin, _emp_s, _emp_u) = setup_test_context();
    session.set_identity(Some(admin.clone()));

    let quote = prepare_supplier_payment_inner(
        &db,
        &session,
        &cache,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_agro".to_string(),
            amount_cents: 150000,
            payment_method: "BANK_TRANSFER".to_string(),
            notes: Some("NEFT Ref 998877".to_string()),
        },
    ).unwrap();

    let receipt = confirm_supplier_payment_inner(
        &db,
        &session,
        &cache,
        ConfirmSupplierPaymentIpcInput {
            preparation_token: quote.preparation_token,
        },
    ).unwrap();

    // Verify row in supplier_ledger table
    let (entry_type, ref_type, ref_id, amt, b_before, b_after, notes): (
        String,
        String,
        String,
        i64,
        i64,
        i64,
        Option<String>,
    ) = db.with_connection(|conn| {
        let row = conn.query_row(
            "SELECT entry_type, reference_type, reference_id, amount_cents, balance_before_cents, balance_after_cents, notes
             FROM supplier_ledger
             WHERE reference_id = ?1",
            params![receipt.payment_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )?;
        Ok(row)
    }).unwrap();

    assert_eq!(entry_type, "PAYMENT_MADE");
    assert_eq!(ref_type, "PAYMENT");
    assert_eq!(ref_id, receipt.payment_id);
    assert_eq!(amt, 150000);
    assert_eq!(b_before, 500000);
    assert_eq!(b_after, 350000);
    assert_eq!(notes.as_deref(), Some("NEFT Ref 998877"));

    // Verify via get_supplier_ledger_history_inner
    let history = get_supplier_ledger_history_inner(&db, &session, "supp_agro".to_string())
        .expect("Failed to get history");
    assert_eq!(history.supplier.current_outstanding_cents, 350000);
    // Entries are ordered DESC: payment is the first entry
    let first = &history.entries[0];
    assert_eq!(first.entry_type, "PAYMENT_MADE");
    assert_eq!(first.amount_cents, 150000);
    assert_eq!(first.balance_after_cents, 350000);
}

// ------------------------------------------------------------------------------------------------
// 11. PAYMENT CREATES AUDIT ENTRY
// ------------------------------------------------------------------------------------------------
#[test]
fn test_11_payment_creates_audit_entry() {
    let (db, session, cache, _admin, emp_suppliers, _emp_u) = setup_test_context();
    session.set_identity(Some(emp_suppliers.clone()));

    let quote = prepare_supplier_payment_inner(
        &db,
        &session,
        &cache,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_agro".to_string(),
            amount_cents: 100000,
            payment_method: "CASH".to_string(),
            notes: Some("Cash handover".to_string()),
        },
    ).unwrap();

    let receipt = confirm_supplier_payment_inner(
        &db,
        &session,
        &cache,
        ConfirmSupplierPaymentIpcInput {
            preparation_token: quote.preparation_token,
        },
    ).unwrap();

    // Verify audit log has caller user_id and action
    let (audit_user, audit_action, audit_entity): (String, String, String) = db.with_connection(|conn| {
        let row = conn.query_row(
            "SELECT user_id, action, entity_type FROM audit_logs WHERE entity_id = ?1",
            params![receipt.payment_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        Ok(row)
    }).unwrap();

    assert_eq!(audit_user, emp_suppliers.user_id());
    assert_eq!(audit_action, "SUPPLIER_PAYMENT");
    assert_eq!(audit_entity, "payments");
}

// ------------------------------------------------------------------------------------------------
// 12. ORIGINAL PURCHASE REMAINS UNCHANGED
// ------------------------------------------------------------------------------------------------
#[test]
fn test_12_original_purchase_remains_unchanged() {
    let (db, session, cache, admin, _emp_s, _emp_u) = setup_test_context();
    let admin_id = admin.user_id().to_string();
    session.set_identity(Some(admin));

    // Seed a historical purchase invoice for Agro Seeds
    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO purchases (id, purchase_number, supplier_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_method, user_id, purchase_date, created_at)
             VALUES ('purch_hist_01', 'PO-HIST-01', 'supp_agro', 500000, 0, 500000, 'CREDIT', ?1, '2026-09-13', '2026-09-13T10:00:00Z')",
            params![admin_id],
        )?;
        Ok(())
    }).unwrap();

    // Record a payment against the supplier dues
    let quote = prepare_supplier_payment_inner(
        &db,
        &session,
        &cache,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_agro".to_string(),
            amount_cents: 200000,
            payment_method: "BANK_TRANSFER".to_string(),
            notes: Some("Paying purchase invoice instalment".to_string()),
        },
    ).unwrap();

    confirm_supplier_payment_inner(
        &db,
        &session,
        &cache,
        ConfirmSupplierPaymentIpcInput {
            preparation_token: quote.preparation_token,
        },
    ).unwrap();

    // Verify historical purchase is 100% UNCHANGED
    let (p_tot, p_paid, p_cred, p_method): (i64, i64, i64, Option<String>) = db.with_connection(|conn| {
        let row = conn.query_row(
            "SELECT total_amount_cents, paid_amount_cents, credit_amount_cents, payment_method
             FROM purchases WHERE id = 'purch_hist_01'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        Ok(row)
    }).unwrap();

    assert_eq!(p_tot, 500000, "Original purchase total must be untouched");
    assert_eq!(p_paid, 0, "Original purchase paid amount must remain unchanged");
    assert_eq!(p_cred, 500000, "Original purchase credit amount must remain unchanged");
    assert_eq!(p_method.as_deref(), Some("CREDIT"), "Original purchase payment method must remain unchanged");
}

// ------------------------------------------------------------------------------------------------
// 13. CANCEL/REVIEW DOES NOT MUTATE DATABASE
// ------------------------------------------------------------------------------------------------
#[test]
fn test_13_cancel_review_does_not_mutate_database() {
    let (db, session, cache, admin, _emp_s, _emp_u) = setup_test_context();
    session.set_identity(Some(admin));

    // Record initial counts
    let (init_payments_count, init_ledger_count, init_audit_count, init_outstanding): (i64, i64, i64, i64) =
        db.with_connection(|conn| {
            let p_count: i64 = conn.query_row("SELECT COUNT(*) FROM payments", [], |r| r.get(0))?;
            let l_count: i64 = conn.query_row("SELECT COUNT(*) FROM supplier_ledger", [], |r| r.get(0))?;
            let a_count: i64 = conn.query_row("SELECT COUNT(*) FROM audit_logs", [], |r| r.get(0))?;
            let out: i64 = conn.query_row(
                "SELECT current_outstanding_cents FROM suppliers WHERE id = 'supp_agro'",
                [],
                |r| r.get(0),
            )?;
            Ok((p_count, l_count, a_count, out))
        }).unwrap();

    // Prepare quote (Review state in UI)
    let quote = prepare_supplier_payment_inner(
        &db,
        &session,
        &cache,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_agro".to_string(),
            amount_cents: 300000,
            payment_method: "UPI".to_string(),
            notes: Some("Reviewed but cancelled".to_string()),
        },
    ).expect("Preparation failed");

    assert_eq!(quote.amount_cents, 300000);

    // Merchant cancels: do NOT call confirm_supplier_payment_inner.
    // Verify database state is 100% IDENTICAL to initial
    let (curr_payments_count, curr_ledger_count, curr_audit_count, curr_outstanding): (i64, i64, i64, i64) =
        db.with_connection(|conn| {
            let p_count: i64 = conn.query_row("SELECT COUNT(*) FROM payments", [], |r| r.get(0))?;
            let l_count: i64 = conn.query_row("SELECT COUNT(*) FROM supplier_ledger", [], |r| r.get(0))?;
            let a_count: i64 = conn.query_row("SELECT COUNT(*) FROM audit_logs", [], |r| r.get(0))?;
            let out: i64 = conn.query_row(
                "SELECT current_outstanding_cents FROM suppliers WHERE id = 'supp_agro'",
                [],
                |r| r.get(0),
            )?;
            Ok((p_count, l_count, a_count, out))
        }).unwrap();

    assert_eq!(curr_payments_count, init_payments_count, "No payment rows should be created during review");
    assert_eq!(curr_ledger_count, init_ledger_count, "No ledger entries should be created during review");
    assert_eq!(curr_audit_count, init_audit_count, "No audit logs should be created during review");
    assert_eq!(curr_outstanding, init_outstanding, "Supplier balance must be unchanged after review cancel");
}

// ------------------------------------------------------------------------------------------------
// 14. ATOMIC ROLLBACK ON FAILURE
// ------------------------------------------------------------------------------------------------
#[test]
fn test_14_atomic_rollback_on_failure() {
    let (db, session, cache, admin, _emp_s, _emp_u) = setup_test_context();
    let admin_id = admin.user_id().to_string();
    session.set_identity(Some(admin));

    let quote = prepare_supplier_payment_inner(
        &db,
        &session,
        &cache,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_agro".to_string(),
            amount_cents: 100000,
            payment_method: "CASH".to_string(),
            notes: None,
        },
    ).unwrap();

    // Inject a conflicting duplicate payment row with same payment_id to force primary key collision
    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO payments (id, payment_type, related_entity_type, related_entity_id, amount_cents, payment_method, user_id, notes, created_at)
             VALUES (?1, 'SUPPLIER_DUES_SETTLEMENT', 'SUPPLIER', 'supp_agro', 100000, 'CASH', ?2, NULL, 'now')",
            params![quote.payment_id, admin_id],
        )?;
        Ok(())
    }).unwrap();

    // Confirmation must fail due to PK violation
    let res = confirm_supplier_payment_inner(
        &db,
        &session,
        &cache,
        ConfirmSupplierPaymentIpcInput {
            preparation_token: quote.preparation_token,
        },
    );
    assert!(res.is_err(), "Mid-transaction error must cause failure");

    // Verify supplier balance was NOT changed (clean rollback)
    let bal: i64 = db.with_connection(|conn| {
        let b = conn.query_row(
            "SELECT current_outstanding_cents FROM suppliers WHERE id = 'supp_agro'",
            [],
            |r| r.get(0),
        )?;
        Ok(b)
    }).unwrap();

    assert_eq!(bal, 500000, "Outstanding balance must remain unchanged after rollback");
}

// ------------------------------------------------------------------------------------------------
// 15. CONCURRENT / OVERPAYMENT PROTECTION
// ------------------------------------------------------------------------------------------------
#[test]
fn test_15_concurrent_overpayment_protection() {
    // Supplier has ₹1,000 balance (100,000 cents).
    // Two concurrent payment attempts of ₹700 (70,000 cents) race.
    // Exactly 1 succeeds, 1 fails with overpayment rejection.
    // Final balance must be ₹300 (30,000 cents).
    let (db, _session, _cache, admin, _emp_s, _emp_u) = setup_test_context();

    // Set supplier balance to exactly 100,000 cents
    db.with_connection(|conn| {
        conn.execute(
            "UPDATE suppliers SET current_outstanding_cents = 100000 WHERE id = 'supp_agro'",
            [],
        )?;
        Ok(())
    }).unwrap();

    let db_arc = Arc::new(db);

    // Prepare payment 1
    let session1 = AuthSession::default();
    session1.set_identity(Some(admin.clone()));
    let cache1 = PreparedSupplierPaymentCache::default();
    let quote1 = prepare_supplier_payment_inner(
        &db_arc,
        &session1,
        &cache1,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_agro".to_string(),
            amount_cents: 70000,
            payment_method: "CASH".to_string(),
            notes: Some("Concurrent thread 1".to_string()),
        },
    ).expect("Prepare 1 failed");

    // Prepare payment 2
    let session2 = AuthSession::default();
    session2.set_identity(Some(admin.clone()));
    let cache2 = PreparedSupplierPaymentCache::default();
    let quote2 = prepare_supplier_payment_inner(
        &db_arc,
        &session2,
        &cache2,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_agro".to_string(),
            amount_cents: 70000,
            payment_method: "UPI".to_string(),
            notes: Some("Concurrent thread 2".to_string()),
        },
    ).expect("Prepare 2 failed");

    let db_c1 = Arc::clone(&db_arc);
    let db_c2 = Arc::clone(&db_arc);

    let handle1 = thread::spawn(move || {
        confirm_supplier_payment_inner(
            &db_c1,
            &session1,
            &cache1,
            ConfirmSupplierPaymentIpcInput {
                preparation_token: quote1.preparation_token,
            },
        )
    });

    let handle2 = thread::spawn(move || {
        confirm_supplier_payment_inner(
            &db_c2,
            &session2,
            &cache2,
            ConfirmSupplierPaymentIpcInput {
                preparation_token: quote2.preparation_token,
            },
        )
    });

    let res1 = handle1.join().unwrap();
    let res2 = handle2.join().unwrap();

    let successes = [res1.is_ok(), res2.is_ok()].into_iter().filter(|&x| x).count();
    let failures = [res1.is_err(), res2.is_err()].into_iter().filter(|&x| x).count();

    assert_eq!(successes, 1, "Exactly one concurrent payment must succeed");
    assert_eq!(failures, 1, "Exactly one concurrent payment must fail");

    // Authoritative check on database balance
    let final_bal: i64 = db_arc.with_connection(|conn| {
        let b: i64 = conn.query_row(
            "SELECT current_outstanding_cents FROM suppliers WHERE id = 'supp_agro'",
            [],
            |r| r.get(0),
        )?;
        Ok(b)
    }).unwrap();

    assert_eq!(final_bal, 30000, "Final balance must be exactly 30,000 cents (no negative or double deduction)");
}

// ------------------------------------------------------------------------------------------------
// 16. OFFLINE PAYMENT WORKS
// ------------------------------------------------------------------------------------------------
#[test]
fn test_16_offline_payment_works() {
    let (db, session, cache, admin, _emp_s, _emp_u) = setup_test_context();
    session.set_identity(Some(admin));

    // Verify suppliers summary works offline
    let summary = get_suppliers_summary_inner(&db, &session).expect("Offline summary failed");
    assert_eq!(summary.suppliers.len(), 2); // 2 active suppliers
    assert_eq!(summary.total_outstanding_cents, 750000); // 500,000 + 250,000

    // Full offline payment lifecycle:
    // 1. Prepare
    let quote = prepare_supplier_payment_inner(
        &db,
        &session,
        &cache,
        PrepareSupplierPaymentIpcInput {
            supplier_id: "supp_agro".to_string(),
            amount_cents: 250000,
            payment_method: "CASH".to_string(),
            notes: Some("Offline store payment".to_string()),
        },
    ).expect("Offline prepare failed");

    // 2. Confirm
    let receipt = confirm_supplier_payment_inner(
        &db,
        &session,
        &cache,
        ConfirmSupplierPaymentIpcInput {
            preparation_token: quote.preparation_token,
        },
    ).expect("Offline confirm failed");

    assert_eq!(receipt.amount_cents, 250000);
    assert_eq!(receipt.balance_after_cents, 250000);

    // 3. Inspect updated ledger history offline
    let history = get_supplier_ledger_history_inner(&db, &session, "supp_agro".to_string())
        .expect("Offline history failed");
    assert_eq!(history.supplier.current_outstanding_cents, 250000);
    assert_eq!(history.entries.len(), 2);
}
