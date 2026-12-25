use desktop_lib::auth::AuthService;
use desktop_lib::commands::{
    confirm_customer_return_inner, confirm_purchase_inner, confirm_sale_inner,
    confirm_stock_correction_inner, confirm_supplier_return_inner, get_catalog_products_inner,
    get_stock_corrections_form_data_inner, get_stock_corrections_summary_inner,
    prepare_customer_return_inner, prepare_purchase_inner, prepare_sale_inner,
    prepare_stock_correction_inner, prepare_supplier_return_inner, AuthSession,
    ConfirmCustomerReturnIpcInput, ConfirmPurchaseIpcInput, ConfirmSaleIpcInput,
    ConfirmStockCorrectionPayload, ConfirmSupplierReturnIpcInput, PrepareCustomerReturnIpcInput,
    PreparePurchaseIpcInput, PrepareSaleIpcInput, PrepareStockCorrectionPayload,
    PrepareSupplierReturnIpcInput, PreparedPurchaseCache, PreparedReturnCache, PreparedSaleCache,
    PreparedStockCorrectionCache, PurchaseItemIpcInput, ReturnItemInput, SaleItemIpcInput,
};
use desktop_lib::db::DatabaseManager;
use desktop_lib::engine::commands::{
    AuthoritativeReturnItem, Prepared, PreparedStockCorrection, PreparedSupplierReturn,
};
use desktop_lib::engine::TransactionEngine;

/// Helper to set up a clean in-memory database with seeded business, users, products, and inventory.
fn setup_test_context() -> (
    DatabaseManager,
    AuthSession,
    PreparedStockCorrectionCache,
    desktop_lib::auth::AuthenticatedIdentity,
    desktop_lib::auth::AuthenticatedIdentity,
    desktop_lib::auth::AuthenticatedIdentity,
) {
    let db = DatabaseManager::open_in_memory().expect("Failed to open test database");
    let session = AuthSession::default();
    let cache = PreparedStockCorrectionCache::default();

    let (admin, admin_two, employee) = db
        .with_connection(|conn| {
            // 1. Seed Business
            conn.execute(
                "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
                 VALUES ('biz_test', 'Test Kirana Store', '+919876543210', 'Main Bazaar, Delhi', '2026-09-13T10:00:00Z', '2026-09-13T10:00:00Z')
                 ON CONFLICT(id) DO NOTHING",
                [],
            )?;

            // 2. Create Initial Admin
            let admin_id = AuthService::create_initial_admin(
                conn,
                "admin_super",
                "AdminSecret123!",
                "AdminSecret123!",
                "Security Question?",
                "Security Answer",
            )?;
            let admin = AuthService::authenticate(conn, "admin_super", "AdminSecret123!")?;

            // 3. Create Second Admin (for session isolation tests)
            let admin_two_id = AuthService::create_employee(
                conn,
                &admin_id,
                "admin_two",
                "AdminTwoPass123!",
            )?;
            conn.execute(
                "UPDATE users SET role = 'ADMIN' WHERE id = ?1",
                rusqlite::params![admin_two_id],
            )?;
            let admin_two = AuthService::authenticate(conn, "admin_two", "AdminTwoPass123!")?;

            // 4. Create Employee (cashier with no admin rights)
            let _emp_id = AuthService::create_employee(
                conn,
                &admin_id,
                "cashier_john",
                "CashierPass123!",
            )?;
            let employee = AuthService::authenticate(conn, "cashier_john", "CashierPass123!")?;

            // 5. Seed Catalog Products & Initial Inventory
            conn.execute(
                "INSERT INTO products (id, category_id, name, unit, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
                 VALUES ('prod_rice', NULL, 'Basmati Rice 5kg', 'kg', 25000, 32000, 1, '2026-09-13T10:00:00Z', '2026-09-13T10:00:00Z')",
                [],
            )?;
            conn.execute(
                "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at)
                 VALUES ('inv_rice', 'prod_rice', 20000, '2026-09-13T10:00:00Z')",
                [],
            )?; // 20.000 kg

            conn.execute(
                "INSERT INTO products (id, category_id, name, unit, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
                 VALUES ('prod_oil', NULL, 'Mustard Oil 1L', 'L', 14000, 18000, 1, '2026-09-13T10:00:00Z', '2026-09-13T10:00:00Z')",
                [],
            )?;
            conn.execute(
                "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at)
                 VALUES ('inv_oil', 'prod_oil', 10000, '2026-09-13T10:00:00Z')",
                [],
            )?; // 10.000 L

            conn.execute(
                "INSERT INTO products (id, category_id, name, unit, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
                 VALUES ('prod_inactive', NULL, 'Discontinued Soda', 'can', 3000, 5000, 0, '2026-09-13T10:00:00Z', '2026-09-13T10:00:00Z')",
                [],
            )?;
            conn.execute(
                "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at)
                 VALUES ('inv_inactive', 'prod_inactive', 5000, '2026-09-13T10:00:00Z')",
                [],
            )?;

            Ok((admin, admin_two, employee))
        })
        .expect("Failed to seed test context");

    (db, session, cache, admin, admin_two, employee)
}

#[test]
fn test_01_prepare_positive_stock_correction_success() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));

    let input = PrepareStockCorrectionPayload {
        product_id: "prod_rice".to_string(),
        quantity_change: 5000, // +5.000 kg (MISCOUNT found extra inventory)
        reason: "MISCOUNT".to_string(),
        note: "Physical stock audit found 1 extra unopened bag".to_string(),
    };

    let quote = prepare_stock_correction_inner(&db, &session, &cache, input)
        .expect("Failed to prepare positive stock correction");

    assert!(!quote.preparation_token.is_empty());
    assert_eq!(quote.product_id, "prod_rice");
    assert_eq!(quote.product_name, "Basmati Rice 5kg");
    assert_eq!(quote.quantity_change, 5000);
    assert_eq!(quote.quantity_before, 20000);
    assert_eq!(quote.quantity_after, 25000);
    assert_eq!(quote.reason, "MISCOUNT");
    assert_eq!(quote.admin_username, "admin_super");

    // Invariant: Read-only preparation boundary must not mutate database inventory
    db.with_connection(|conn| {
        let current_stock: i64 = conn.query_row(
            "SELECT current_quantity FROM inventory WHERE product_id = 'prod_rice'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(current_stock, 20000, "Preparation must not mutate database inventory");
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM stock_corrections", [], |r| r.get(0))?;
        assert_eq!(count, 0, "No stock_corrections row before confirmation");
        Ok(())
    })
    .unwrap();
}

#[test]
fn test_02_confirm_positive_stock_correction_success() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));

    let input = PrepareStockCorrectionPayload {
        product_id: "prod_rice".to_string(),
        quantity_change: 5000,
        reason: "MISCOUNT".to_string(),
        note: "Physical stock audit found extra bag".to_string(),
    };

    let quote = prepare_stock_correction_inner(&db, &session, &cache, input).unwrap();

    let confirm_input = ConfirmStockCorrectionPayload {
        preparation_token: quote.preparation_token.clone(),
    };

    let receipt = confirm_stock_correction_inner(&db, &session, &cache, confirm_input)
        .expect("Confirmation failed");

    assert_eq!(receipt.correction_id, quote.correction_id);
    assert_eq!(receipt.quantity_before, 20000);
    assert_eq!(receipt.quantity_after, 25000);
    assert_eq!(receipt.quantity_change, 5000);

    // Verify DB mutations: inventory updated, stock_corrections row inserted, stock_movements row inserted, audit_logs row inserted
    db.with_connection(|conn| {
        let stock: i64 = conn.query_row(
            "SELECT current_quantity FROM inventory WHERE product_id = 'prod_rice'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(stock, 25000, "Inventory must reflect +5000 delta");

        let (corr_product, corr_delta, corr_reason, corr_note, corr_admin): (String, i64, String, String, String) = conn.query_row(
            "SELECT product_id, quantity_change, reason, note, admin_user_id FROM stock_corrections WHERE id = ?1",
            rusqlite::params![receipt.correction_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;
        assert_eq!(corr_product, "prod_rice");
        assert_eq!(corr_delta, 5000);
        assert_eq!(corr_reason, "MISCOUNT");
        assert_eq!(corr_note, "Physical stock audit found extra bag");
        assert_eq!(corr_admin, admin.user_id());

        let (mov_type, ref_type, mov_delta, mov_before, mov_after): (String, String, i64, i64, i64) = conn.query_row(
            "SELECT movement_type, reference_type, quantity_change, quantity_before, quantity_after FROM stock_movements WHERE reference_id = ?1",
            rusqlite::params![receipt.correction_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;
        assert_eq!(mov_type, "CORRECTION");
        assert_eq!(ref_type, "STOCK_CORRECTIONS");
        assert_eq!(mov_delta, 5000);
        assert_eq!(mov_before, 20000);
        assert_eq!(mov_after, 25000);

        let audit_action: String = conn.query_row(
            "SELECT action FROM audit_logs WHERE entity_id = ?1",
            rusqlite::params![receipt.correction_id],
            |r| r.get(0),
        )?;
        assert_eq!(audit_action, "STOCK_CORRECTION");

        Ok(())
    })
    .unwrap();
}

#[test]
fn test_03_prepare_and_confirm_negative_stock_correction_damage() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));

    let input = PrepareStockCorrectionPayload {
        product_id: "prod_oil".to_string(),
        quantity_change: -3000, // -3.000 L (bottle broke during shelving)
        reason: "DAMAGED".to_string(),
        note: "3 bottles dropped and shattered during shelf stacking".to_string(),
    };

    let quote = prepare_stock_correction_inner(&db, &session, &cache, input).unwrap();
    assert_eq!(quote.quantity_before, 10000);
    assert_eq!(quote.quantity_after, 7000);
    assert_eq!(quote.quantity_change, -3000);
    assert_eq!(quote.reason, "DAMAGED");

    let receipt = confirm_stock_correction_inner(
        &db,
        &session,
        &cache,
        ConfirmStockCorrectionPayload {
            preparation_token: quote.preparation_token,
        },
    )
    .unwrap();

    assert_eq!(receipt.quantity_after, 7000);

    db.with_connection(|conn| {
        let stock: i64 = conn.query_row(
            "SELECT current_quantity FROM inventory WHERE product_id = 'prod_oil'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(stock, 7000);
        Ok(())
    })
    .unwrap();
}

#[test]
fn test_04_rejection_insufficient_stock_negative_delta() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));

    // Available is 10000, trying to deduct 15000
    let input = PrepareStockCorrectionPayload {
        product_id: "prod_oil".to_string(),
        quantity_change: -15000,
        reason: "LOST".to_string(),
        note: "Attempted reduction exceeds available stock".to_string(),
    };

    let result = prepare_stock_correction_inner(&db, &session, &cache, input);
    assert!(result.is_err());
    let err_msg = result.err().unwrap();
    assert!(err_msg.contains("Insufficient stock") || err_msg.contains("insufficient"));

    // DB state must be untouched
    db.with_connection(|conn| {
        let stock: i64 = conn.query_row(
            "SELECT current_quantity FROM inventory WHERE product_id = 'prod_oil'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(stock, 10000);
        Ok(())
    })
    .unwrap();
}

#[test]
fn test_05_rejection_zero_delta() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));

    let input = PrepareStockCorrectionPayload {
        product_id: "prod_oil".to_string(),
        quantity_change: 0,
        reason: "MISCOUNT".to_string(),
        note: "Zero delta should fail".to_string(),
    };

    let result = prepare_stock_correction_inner(&db, &session, &cache, input);
    assert!(result.is_err());
    assert!(result.err().unwrap().contains("cannot be zero"));
}

#[test]
fn test_06_rejection_invalid_reason() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));

    let input = PrepareStockCorrectionPayload {
        product_id: "prod_rice".to_string(),
        quantity_change: -1000,
        reason: "STOLEN_BY_ALIENS".to_string(),
        note: "Invalid reason".to_string(),
    };

    let result = prepare_stock_correction_inner(&db, &session, &cache, input);
    assert!(result.is_err());
    assert!(result.err().unwrap().contains("Invalid correction reason"));
}

#[test]
fn test_07_rejection_empty_note() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));

    let input = PrepareStockCorrectionPayload {
        product_id: "prod_rice".to_string(),
        quantity_change: -1000,
        reason: "EXPIRED".to_string(),
        note: "   ".to_string(), // Blank
    };

    let result = prepare_stock_correction_inner(&db, &session, &cache, input);
    assert!(result.is_err());
    assert!(result.err().unwrap().contains("explanatory note is required"));
}

#[test]
fn test_08_rejection_inactive_product() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));

    let input = PrepareStockCorrectionPayload {
        product_id: "prod_inactive".to_string(),
        quantity_change: 1000,
        reason: "MISCOUNT".to_string(),
        note: "Testing inactive product".to_string(),
    };

    let result = prepare_stock_correction_inner(&db, &session, &cache, input);
    assert!(result.is_err());
    assert!(result.err().unwrap().contains("inactive"));
}

#[test]
fn test_09_rejection_nonexistent_product() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));

    let input = PrepareStockCorrectionPayload {
        product_id: "nonexistent_prod".to_string(),
        quantity_change: 1000,
        reason: "MISCOUNT".to_string(),
        note: "Testing nonexistent product".to_string(),
    };

    let result = prepare_stock_correction_inner(&db, &session, &cache, input);
    assert!(result.is_err());
    assert!(result.err().unwrap().contains("not found"));
}

#[test]
fn test_10_authorization_employee_denied_prepare() {
    let (db, session, cache, _, _, employee) = setup_test_context();
    session.set_identity(Some(employee.clone()));

    let input = PrepareStockCorrectionPayload {
        product_id: "prod_rice".to_string(),
        quantity_change: -1000,
        reason: "DAMAGED".to_string(),
        note: "Employee attempting correction".to_string(),
    };

    let result = prepare_stock_correction_inner(&db, &session, &cache, input);
    assert!(result.is_err());
    assert!(result.err().unwrap().contains("Only administrators"));
}

#[test]
fn test_11_authorization_employee_denied_confirm() {
    let (db, session, cache, admin, _, employee) = setup_test_context();

    // Admin prepares quote
    session.set_identity(Some(admin.clone()));
    let quote = prepare_stock_correction_inner(
        &db,
        &session,
        &cache,
        PrepareStockCorrectionPayload {
            product_id: "prod_rice".to_string(),
            quantity_change: -1000,
            reason: "EXPIRED".to_string(),
            note: "Expired pack".to_string(),
        },
    )
    .unwrap();

    // Switch to employee session
    session.set_identity(Some(employee.clone()));
    let result = confirm_stock_correction_inner(
        &db,
        &session,
        &cache,
        ConfirmStockCorrectionPayload {
            preparation_token: quote.preparation_token,
        },
    );
    assert!(result.is_err());
    assert!(result.err().unwrap().contains("Only administrators"));
}

#[test]
fn test_12_anti_replay_single_use_token() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));

    let quote = prepare_stock_correction_inner(
        &db,
        &session,
        &cache,
        PrepareStockCorrectionPayload {
            product_id: "prod_rice".to_string(),
            quantity_change: 2000,
            reason: "MISCOUNT".to_string(),
            note: "Audit reconciliation".to_string(),
        },
    )
    .unwrap();

    // First confirmation succeeds
    let confirm_input = ConfirmStockCorrectionPayload {
        preparation_token: quote.preparation_token.clone(),
    };
    let res1 = confirm_stock_correction_inner(&db, &session, &cache, confirm_input.clone());
    assert!(res1.is_ok());

    // Replay attempt fails immediately because token is consumed single-use
    let res2 = confirm_stock_correction_inner(&db, &session, &cache, confirm_input);
    assert!(res2.is_err());
    assert!(res2.err().unwrap().contains("Invalid, expired, or already-used"));

    // Inventory must have incremented exactly once (+2000), NOT duplicated (+4000)
    db.with_connection(|conn| {
        let stock: i64 = conn.query_row(
            "SELECT current_quantity FROM inventory WHERE product_id = 'prod_rice'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(stock, 22000, "Replay must not duplicate stock delta");
        Ok(())
    })
    .unwrap();
}

#[test]
fn test_13_session_isolation_different_user_cannot_confirm() {
    let (db, session, cache, admin1, admin2, _) = setup_test_context();

    // Admin 1 prepares quote
    session.set_identity(Some(admin1.clone()));
    let quote = prepare_stock_correction_inner(
        &db,
        &session,
        &cache,
        PrepareStockCorrectionPayload {
            product_id: "prod_oil".to_string(),
            quantity_change: -1000,
            reason: "LOST".to_string(),
            note: "Shrinkage missing bottle".to_string(),
        },
    )
    .unwrap();

    // Admin 2 attempts to confirm Admin 1's token
    session.set_identity(Some(admin2.clone()));
    let result = confirm_stock_correction_inner(
        &db,
        &session,
        &cache,
        ConfirmStockCorrectionPayload {
            preparation_token: quote.preparation_token.clone(),
        },
    );
    assert!(result.is_err(), "Different user must not be able to confirm another user's quote");
    assert!(result.err().unwrap().contains("Invalid, expired, or already-used"));
}

#[test]
fn test_14_logout_cache_invalidation() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));

    let quote = prepare_stock_correction_inner(
        &db,
        &session,
        &cache,
        PrepareStockCorrectionPayload {
            product_id: "prod_oil".to_string(),
            quantity_change: -2000,
            reason: "EXPIRED".to_string(),
            note: "Discarded expired oil".to_string(),
        },
    )
    .unwrap();

    // Explicit logout clears stock corrections for this user
    desktop_lib::commands::logout_inner(&session).unwrap();

    // Confirmation now fails
    session.set_identity(Some(admin.clone()));
    let result = confirm_stock_correction_inner(
        &db,
        &session,
        &cache,
        ConfirmStockCorrectionPayload {
            preparation_token: quote.preparation_token,
        },
    );
    assert!(result.is_err());
    assert!(result.err().unwrap().contains("Invalid, expired, or already-used"));
}

#[test]
fn test_15_live_revalidation_concurrent_stock_depletion() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin.clone()));

    // Available is 10000. Prepare to remove 8000 (leaves 2000).
    let quote = prepare_stock_correction_inner(
        &db,
        &session,
        &cache,
        PrepareStockCorrectionPayload {
            product_id: "prod_oil".to_string(),
            quantity_change: -8000,
            reason: "DAMAGED".to_string(),
            note: "Bulk damage in transport".to_string(),
        },
    )
    .unwrap();

    // Concurrent event: A sale or POS transaction drops stock to 4000 before confirmation
    db.with_connection(|conn| {
        conn.execute(
            "UPDATE inventory SET current_quantity = 4000 WHERE product_id = 'prod_oil'",
            [],
        )?;
        Ok(())
    })
    .unwrap();

    // Confirming quote (-8000 on current 4000) would yield -4000.
    // Live revalidation must detect this and reject the confirmation atomically!
    let result = confirm_stock_correction_inner(
        &db,
        &session,
        &cache,
        ConfirmStockCorrectionPayload {
            preparation_token: quote.preparation_token,
        },
    );
    assert!(result.is_err(), "Confirmation must fail live revalidation if stock dropped");
    let err_str = result.err().unwrap();
    assert!(err_str.contains("Insufficient stock") || err_str.contains("Available"));

    // DB state must be maintained at 4000, no partial changes
    db.with_connection(|conn| {
        let stock: i64 = conn.query_row(
            "SELECT current_quantity FROM inventory WHERE product_id = 'prod_oil'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(stock, 4000);
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM stock_corrections", [], |r| r.get(0))?;
        assert_eq!(count, 0);
        Ok(())
    })
    .unwrap();
}

#[test]
fn test_16_get_stock_corrections_form_data() {
    let (db, session, _, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin));

    let form_data = get_stock_corrections_form_data_inner(&db, &session)
        .expect("Failed to fetch form data");

    // Only active products returned ('prod_rice' and 'prod_oil'), 'prod_inactive' omitted
    assert_eq!(form_data.products.len(), 2);
    let rice = form_data.products.iter().find(|p| p.id == "prod_rice").unwrap();
    assert_eq!(rice.name, "Basmati Rice 5kg");
    assert_eq!(rice.current_quantity, 20000);
    assert_eq!(rice.unit, "kg");
}

#[test]
fn test_17_get_stock_corrections_summary() {
    let (db, session, cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin));

    // Initially summary is empty
    let summary_before = get_stock_corrections_summary_inner(&db, &session).unwrap();
    assert_eq!(summary_before.total_corrections_count, 0);

    // Apply two corrections
    let q1 = prepare_stock_correction_inner(
        &db,
        &session,
        &cache,
        PrepareStockCorrectionPayload {
            product_id: "prod_rice".to_string(),
            quantity_change: 3000,
            reason: "MISCOUNT".to_string(),
            note: "First correction".to_string(),
        },
    )
    .unwrap();
    confirm_stock_correction_inner(
        &db,
        &session,
        &cache,
        ConfirmStockCorrectionPayload {
            preparation_token: q1.preparation_token,
        },
    )
    .unwrap();

    let q2 = prepare_stock_correction_inner(
        &db,
        &session,
        &cache,
        PrepareStockCorrectionPayload {
            product_id: "prod_oil".to_string(),
            quantity_change: -1000,
            reason: "EXPIRED".to_string(),
            note: "Second correction".to_string(),
        },
    )
    .unwrap();
    confirm_stock_correction_inner(
        &db,
        &session,
        &cache,
        ConfirmStockCorrectionPayload {
            preparation_token: q2.preparation_token,
        },
    )
    .unwrap();

    let summary_after = get_stock_corrections_summary_inner(&db, &session).unwrap();
    assert_eq!(summary_after.total_corrections_count, 2);
    assert_eq!(summary_after.corrections.len(), 2);

    // Verify ordering: newest first
    assert_eq!(summary_after.corrections[0].product_id, "prod_oil");
    assert_eq!(summary_after.corrections[0].reason, "EXPIRED");
    assert_eq!(summary_after.corrections[1].product_id, "prod_rice");
    assert_eq!(summary_after.corrections[1].reason, "MISCOUNT");
}

#[test]
fn test_18_full_inventory_lifecycle_across_all_five_operations() {
    let (db, session, corr_cache, admin, _, _) = setup_test_context();
    session.set_identity(Some(admin));

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO suppliers (id, name, phone, address, current_outstanding_cents, is_active, created_at, updated_at)
             VALUES ('sup_life', 'ABC Traders', '+919999900011', 'Delhi', 0, 1, '2026-09-13T10:00:00Z', '2026-09-13T10:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .unwrap();

    // Starting stock of prod_rice is 20,000 millie (20 kg)
    let pur_cache = PreparedPurchaseCache::default();
    let sale_cache = PreparedSaleCache::default();
    let ret_cache = PreparedReturnCache::default();

    // 1. Purchase +10,000 -> 30,000
    let p_q = prepare_purchase_inner(
        &db,
        &session,
        &pur_cache,
        PreparePurchaseIpcInput {
            supplier_id: "sup_life".to_string(),
            items: vec![PurchaseItemIpcInput {
                product_id: "prod_rice".to_string(),
                quantity: 10000,
                unit_cost_cents: 8000,
            }],
            paid_amount_cents: 80000,
            payment_method: Some("CASH".to_string()),
            purchase_date: None,
        },
    )
    .unwrap();
    confirm_purchase_inner(
        &db,
        &session,
        &pur_cache,
        ConfirmPurchaseIpcInput {
            preparation_token: p_q.preparation_token.clone(),
        },
    )
    .unwrap();
    // Repeated confirm with same token must fail without double-incrementing
    assert!(confirm_purchase_inner(
        &db,
        &session,
        &pur_cache,
        ConfirmPurchaseIpcInput {
            preparation_token: p_q.preparation_token,
        },
    )
    .is_err());

    // 2. Sale -3,000 -> 27,000
    let s_q = prepare_sale_inner(
        &db,
        &session,
        &sale_cache,
        PrepareSaleIpcInput {
            customer_id: None,
            items: vec![SaleItemIpcInput {
                product_id: "prod_rice".to_string(),
                quantity: 3000,
            }],
            settlement_mode: "PAID".to_string(),
            payment_method: Some("CASH".to_string()),
        },
    )
    .unwrap();
    confirm_sale_inner(
        &db,
        &session,
        &sale_cache,
        ConfirmSaleIpcInput {
            preparation_token: s_q.preparation_token,
        },
    )
    .unwrap();

    // 3. Customer return +1,000 -> 28,000
    let cr_q = prepare_customer_return_inner(
        &db,
        &session,
        &ret_cache,
        PrepareCustomerReturnIpcInput {
            customer_id: None,
            reference_sale_id: None,
            items: vec![ReturnItemInput {
                product_id: "prod_rice".to_string(),
                quantity: 1000,
                notes: None,
            }],
            reason: "Returned bag".to_string(),
            refund_payment_method: Some("CASH".to_string()),
        },
    )
    .unwrap();
    confirm_customer_return_inner(
        &db,
        &session,
        &ret_cache,
        ConfirmCustomerReturnIpcInput {
            preparation_token: cr_q.preparation_token,
        },
    )
    .unwrap();

    // 4. Supplier return -2,000 -> 26,000
    let sr_q = prepare_supplier_return_inner(
        &db,
        &session,
        &ret_cache,
        PrepareSupplierReturnIpcInput {
            supplier_id: Some("sup_life".to_string()),
            reference_purchase_id: None,
            items: vec![ReturnItemInput {
                product_id: "prod_rice".to_string(),
                quantity: 2000,
                notes: None,
            }],
            reason: "Batch quality return".to_string(),
        },
    )
    .unwrap();
    confirm_supplier_return_inner(
        &db,
        &session,
        &ret_cache,
        ConfirmSupplierReturnIpcInput {
            preparation_token: sr_q.preparation_token,
        },
    )
    .unwrap();

    // 5. Manual stock correction -1,500 -> 24,500
    let sc_q = prepare_stock_correction_inner(
        &db,
        &session,
        &corr_cache,
        PrepareStockCorrectionPayload {
            product_id: "prod_rice".to_string(),
            quantity_change: -1500,
            reason: "MISCOUNT".to_string(),
            note: "Shelf count verification".to_string(),
        },
    )
    .unwrap();
    let sc_receipt = confirm_stock_correction_inner(
        &db,
        &session,
        &corr_cache,
        ConfirmStockCorrectionPayload {
            preparation_token: sc_q.preparation_token,
        },
    )
    .unwrap();
    assert_eq!(sc_receipt.quantity_before, 26000);
    assert_eq!(sc_receipt.quantity_after, 24500);

    // Verify authoritative catalog query, form data query, and SQLite ledger sum agree (24,500)
    let catalog = get_catalog_products_inner(&db, &session).unwrap();
    let rice_cat = catalog.iter().find(|p| p.id == "prod_rice").unwrap();
    assert_eq!(rice_cat.current_stock_millie, 24500);

    let corr_form = get_stock_corrections_form_data_inner(&db, &session).unwrap();
    let rice_corr = corr_form.products.iter().find(|p| p.id == "prod_rice").unwrap();
    assert_eq!(rice_corr.current_quantity, 24500);

    db.with_connection(|conn| {
        let mov_sum: i64 = conn.query_row(
            "SELECT COALESCE(SUM(quantity_change), 0) FROM stock_movements WHERE product_id = 'prod_rice'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(mov_sum, 4500); // +10000 - 3000 + 1000 - 2000 - 1500
        Ok(())
    })
    .unwrap();
}

#[test]
fn test_19_execute_stock_correction_and_supplier_return_atomic_tx_rollback() {
    let (db, _session, _, admin, _, _) = setup_test_context();

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO suppliers (id, name, phone, address, current_outstanding_cents, is_active, created_at, updated_at)
             VALUES ('sup_tx', 'Roll Traders', '+919999900099', 'Delhi', 50000, 1, '2026-09-13T10:00:00Z', '2026-09-13T10:00:00Z')",
            [],
        )?;

        // 1. Stale pre-computed correction payload where DB stock is already lower than requested reduction
        let stale_corr = Prepared::new(PreparedStockCorrection {
            correction_id: "corr_stale_tx".to_string(),
            product_id: "prod_oil".to_string(),
            quantity_change: -15000, // prod_oil only has 10000
            quantity_before: 20000,
            quantity_after: 5000,
            reason: "DAMAGED".to_string(),
            note: "Stale check".to_string(),
            admin_user_id: admin.user_id().to_string(),
        })
        .confirm(&admin);

        let err_corr = TransactionEngine::execute_stock_correction(conn, stale_corr)
            .expect_err("Atomic TX must reject stale negative correction");
        assert!(format!("{err_corr:?}").contains("InsufficientStock"));

        // Verify complete rollback: inventory untouched and zero stock_corrections / movements
        let stock: i64 = conn.query_row(
            "SELECT current_quantity FROM inventory WHERE product_id = 'prod_oil'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(stock, 10000);
        let corr_cnt: i64 = conn.query_row("SELECT COUNT(*) FROM stock_corrections", [], |r| r.get(0))?;
        assert_eq!(corr_cnt, 0);

        // 2. Direct execute_supplier_return exceeding stock must roll back returns, return_items & supplier balance
        let bad_sup_ret = Prepared::new(PreparedSupplierReturn {
            return_id: "ret_bad_tx".to_string(),
            return_number: "RET-BAD-1".to_string(),
            supplier_id: "sup_tx".to_string(),
            reference_purchase_id: None,
            items: vec![AuthoritativeReturnItem {
                product_id: "prod_oil".to_string(),
                quantity: 12000, // exceeds 10000
                unit_price_cents: 15000,
                line_total_cents: 180000,
            }],
            total_amount_cents: 180000,
            balance_before_cents: 50000,
            balance_after_cents: -130000,
            reason: "Excess".to_string(),
            admin_user_id: admin.user_id().to_string(),
        })
        .confirm(&admin);

        let err_sup = TransactionEngine::execute_supplier_return(conn, bad_sup_ret)
            .expect_err("Atomic TX must reject excess supplier return");
        assert!(format!("{err_sup:?}").contains("InsufficientStock"));

        let ret_cnt: i64 = conn.query_row("SELECT COUNT(*) FROM returns", [], |r| r.get(0))?;
        assert_eq!(ret_cnt, 0);
        let sup_bal: i64 = conn.query_row(
            "SELECT current_outstanding_cents FROM suppliers WHERE id = 'sup_tx'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(sup_bal, 50000);
        Ok(())
    })
    .unwrap();
}
