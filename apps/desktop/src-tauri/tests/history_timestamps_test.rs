use std::fs;
use std::path::PathBuf;

use desktop_lib::commands::{
    confirm_customer_return_inner, confirm_expense_inner, confirm_purchase_inner,
    confirm_sale_inner, confirm_supplier_return_inner, create_initial_admin_inner,
    create_product_batch_inner, create_supplier_for_purchase_inner, get_expenses_summary_inner,
    get_purchase_detail_inner, get_return_detail_inner, get_returns_summary_inner,
    get_sale_detail_inner, get_unified_transactions_inner, login_inner,
    prepare_customer_return_inner, prepare_expense_inner, prepare_purchase_inner,
    prepare_sale_inner, prepare_supplier_return_inner, save_business_profile_inner, AuthSession,
    ConfirmCustomerReturnIpcInput, ConfirmExpenseIpcInput, ConfirmPurchaseIpcInput,
    ConfirmSaleIpcInput, ConfirmSupplierReturnIpcInput, CreateInitialAdminInput,
    CreateProductDraftInput, CreateProductsBatchInput, CreateSupplierForPurchaseRequest,
    LoginInput, PrepareCustomerReturnIpcInput, PrepareExpenseIpcInput, PreparePurchaseIpcInput,
    PrepareSaleIpcInput, PrepareSupplierReturnIpcInput, PreparedExpenseCache,
    PreparedPurchaseCache, PreparedReturnCache, PreparedSaleCache, PurchaseItemIpcInput,
    ReturnItemInput, SaleItemIpcInput, SaveBusinessProfileInput,
};
use desktop_lib::db::time::{format_timestamp_to_iso, parse_timestamp_to_epoch_millis};
use desktop_lib::open_app_database;
use rusqlite::params;

fn make_temp_db(label: &str) -> (PathBuf, PathBuf) {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "merchant_os_timestamps_{}_{}_{}",
        label,
        std::process::id(),
        nanos
    ));
    let _ = fs::create_dir_all(&dir);
    let db_path = dir.join("merchant_os.db");
    (dir, db_path)
}

fn setup_merchant_store(
    db: &desktop_lib::db::DatabaseManager,
    session: &AuthSession,
) -> (String, String, String) {
    let admin = create_initial_admin_inner(
        db,
        session,
        CreateInitialAdminInput {
            username: "ts_owner".to_string(),
            password: "OwnerPassword#123".to_string(),
            confirm_password: "OwnerPassword#123".to_string(),
        },
    )
    .expect("Admin setup");

    save_business_profile_inner(
        db,
        session,
        SaveBusinessProfileInput {
            name: "Timestamp Retail Store".to_string(),
            phone: "+919876543210".to_string(),
            address: "Bengaluru, India".to_string(),
        },
    )
    .expect("Business profile");

    let products = create_product_batch_inner(
        db,
        session,
        CreateProductsBatchInput {
            products: vec![CreateProductDraftInput {
                name: "Atta 5kg".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "pcs".to_string(),
                barcode: None,
                barcode_type: None,
                cost_price_cents: 18000,
                selling_price_cents: 22000,
                initial_stock_millie: 20_000,
                min_stock_level_millie: 5_000,
            }],
        },
    )
    .expect("Create product");

    let supplier = create_supplier_for_purchase_inner(
        db,
        session,
        CreateSupplierForPurchaseRequest {
            name: "Metro Grain Wholesale".to_string(),
            phone: Some("+919811122233".to_string()),
        },
    )
    .expect("Create supplier");

    (admin.user_id, products[0].id.clone(), supplier.id)
}

fn assert_valid_utc_iso8601(ts: &str, context: &str) {
    assert!(
        !ts.contains("SystemTime"),
        "{} must not contain raw SystemTime debug string: {}",
        context,
        ts
    );
    assert!(
        ts.len() >= 20 && ts.ends_with('Z') && ts.contains('T'),
        "{} must be canonical UTC ISO-8601 ending in Z, got: {}",
        context,
        ts
    );
    assert!(
        parse_timestamp_to_epoch_millis(ts).is_some(),
        "{} must parse cleanly to epoch millis: {}",
        context,
        ts
    );
}

#[test]
fn test_01_new_sale_and_purchase_store_canonical_utc_iso_timestamps_and_persist_across_restart() {
    let (dir, db_path) = make_temp_db("canonical_iso_persistence");

    let (sale_id, sale_created_at, purchase_id, purchase_created_at) = {
        let db = open_app_database(&db_path).expect("Open desktop DB");
        let session = AuthSession::default();
        let purchase_cache = PreparedPurchaseCache::default();
        let sale_cache = PreparedSaleCache::default();

        let (_admin_id, prod_id, supp_id) = setup_merchant_store(&db, &session);

        // 1. Offline Purchase
        let prep_purchase = prepare_purchase_inner(
            &db,
            &session,
            &purchase_cache,
            PreparePurchaseIpcInput {
                supplier_id: supp_id,
                items: vec![PurchaseItemIpcInput {
                    product_id: prod_id.clone(),
                    quantity: 5_000,
                    unit_cost_cents: 18000,
                }],
                paid_amount_cents: 90000,
                payment_method: Some("CASH".to_string()),
                purchase_date: None,
            },
        )
        .expect("Prepare purchase");

        let purchase_receipt = confirm_purchase_inner(
            &db,
            &session,
            &purchase_cache,
            ConfirmPurchaseIpcInput {
                preparation_token: prep_purchase.preparation_token,
            },
        )
        .expect("Confirm purchase");

        assert_valid_utc_iso8601(&purchase_receipt.purchase_date, "PurchaseReceipt.purchase_date");
        assert_valid_utc_iso8601(&purchase_receipt.created_at, "PurchaseReceipt.created_at");

        // Ensure ordering gap >= 2ms so sale strictly postdates purchase
        std::thread::sleep(std::time::Duration::from_millis(5));

        // 2. Offline Sale
        let prep_sale = prepare_sale_inner(
            &db,
            &session,
            &sale_cache,
            PrepareSaleIpcInput {
                customer_id: None,
                items: vec![SaleItemIpcInput {
                    product_id: prod_id,
                    quantity: 2_000,
                }],
                settlement_mode: "PAID".to_string(),
                payment_method: Some("UPI".to_string()),
            },
        )
        .expect("Prepare sale");

        let sale_receipt = confirm_sale_inner(
            &db,
            &session,
            &sale_cache,
            ConfirmSaleIpcInput {
                preparation_token: prep_sale.preparation_token,
            },
        )
        .expect("Confirm sale");

        assert_valid_utc_iso8601(&sale_receipt.sale_date, "SaleReceipt.sale_date");
        assert_valid_utc_iso8601(&sale_receipt.created_at, "SaleReceipt.created_at");

        // 3. Inspect raw SQLite rows directly
        db.with_connection(|conn| {
            let (raw_s_date, raw_s_created): (String, String) = conn.query_row(
                "SELECT sale_date, created_at FROM sales WHERE id = ?1",
                params![sale_receipt.sale_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            assert_valid_utc_iso8601(&raw_s_date, "DB sales.sale_date");
            assert_valid_utc_iso8601(&raw_s_created, "DB sales.created_at");

            let (raw_p_date, raw_p_created): (String, String) = conn.query_row(
                "SELECT purchase_date, created_at FROM purchases WHERE id = ?1",
                params![purchase_receipt.purchase_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            assert_valid_utc_iso8601(&raw_p_date, "DB purchases.purchase_date");
            assert_valid_utc_iso8601(&raw_p_created, "DB purchases.created_at");

            Ok(())
        })
        .unwrap();

        (
            sale_receipt.sale_id,
            sale_receipt.created_at,
            purchase_receipt.purchase_id,
            purchase_receipt.created_at,
        )
    };

    // 4. Simulate App Restart: timestamps in history & details must remain identical
    {
        let db = open_app_database(&db_path).expect("Reopen DB after restart");
        let session = AuthSession::default();
        login_inner(
            &db,
            &session,
            LoginInput {
                username: "ts_owner".to_string(),
                password: "OwnerPassword#123".to_string(),
            },
        )
        .expect("Login after restart");

        let history = get_unified_transactions_inner(&db, &session).expect("Unified history");
        assert_eq!(history.transactions.len(), 2);
        // Sale happened after purchase, so sale must be first
        assert_eq!(history.transactions[0].id, sale_id);
        assert_eq!(history.transactions[0].created_at, sale_created_at);
        assert_eq!(history.transactions[1].id, purchase_id);
        assert_eq!(history.transactions[1].created_at, purchase_created_at);

        let sale_detail = get_sale_detail_inner(&db, &session, sale_id).expect("Sale detail");
        assert_eq!(sale_detail.created_at, sale_created_at);

        let purchase_detail =
            get_purchase_detail_inner(&db, &session, purchase_id).expect("Purchase detail");
        assert_eq!(purchase_detail.created_at, purchase_created_at);
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_02_historical_systemtime_offset_and_date_only_records_preserved_and_sorted_chronologically() {
    let (dir, db_path) = make_temp_db("historical_compat");
    let db = open_app_database(&db_path).expect("Open desktop DB");
    let session = AuthSession::default();

    let (admin_id, _prod_id, supp_id) = setup_merchant_store(&db, &session);

    // Seed diverse historical timestamps directly without touching or rewriting them
    // 1. Oldest: Windows FILETIME SystemTime -> 2026-09-21T03:35:31.292Z
    let win_raw = "SystemTime { intervals: 134344353312922832 }";
    // 2. Date-only ambiguous historical sale -> 2026-10-01
    let date_only_raw = "2026-10-01";
    // 3. Space-separated SQLite datetime -> 2026-10-14 19:00:00 (19:00Z)
    let space_raw = "2026-10-14 19:00:00";
    // 4. ISO with explicit +05:30 offset -> 2026-10-15T01:30:00+05:30 (= 2026-10-14T20:00:00Z, newer than #3!)
    let offset_raw = "2026-10-15T01:30:00+05:30";
    // 5. Newest: POSIX SystemTime -> 2026-11-29T16:00:00.000Z (epoch secs 1795968000)
    let posix_raw = "SystemTime { tv_sec: 1795968000, tv_nsec: 500000000 }";

    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO purchases (id, purchase_number, supplier_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_method, user_id, purchase_date, created_at)
             VALUES ('pur_win', 'PO-WIN', ?1, 10000, 10000, 0, 'CASH', ?2, ?3, ?3)",
            params![supp_id, admin_id, win_raw],
        )?;
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_date_only', 'INV-DATE', NULL, 12000, 12000, 0, 'PAID', ?1, ?2, ?2)",
            params![admin_id, date_only_raw],
        )?;
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_space', 'INV-SPACE', NULL, 13000, 13000, 0, 'PAID', ?1, ?2, ?2)",
            params![admin_id, space_raw],
        )?;
        conn.execute(
            "INSERT INTO purchases (id, purchase_number, supplier_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_method, user_id, purchase_date, created_at)
             VALUES ('pur_offset', 'PO-OFF', ?1, 14000, 14000, 0, 'UPI', ?2, ?3, ?3)",
            params![supp_id, admin_id, offset_raw],
        )?;
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_posix', 'INV-POSIX', NULL, 15000, 15000, 0, 'PAID', ?1, ?2, ?2)",
            params![admin_id, posix_raw],
        )?;
        Ok(())
    })
    .unwrap();

    let history = get_unified_transactions_inner(&db, &session).expect("Unified history");
    assert_eq!(history.transactions.len(), 5);

    // Must sort strictly in true instant chronological order descending:
    // sale_posix (2026-11-29) > pur_offset (2026-10-14T20:00Z) > sale_space (2026-10-14T19:00Z) > sale_date_only (2026-10-01) > pur_win (2026-09-21)
    let ordered_ids: Vec<&str> = history.transactions.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(
        ordered_ids,
        vec![
            "sale_posix",
            "pur_offset",
            "sale_space",
            "sale_date_only",
            "pur_win"
        ]
    );

    assert_eq!(history.transactions[0].created_at, "2026-11-29T16:00:00.500Z");
    assert_eq!(history.transactions[1].created_at, offset_raw);
    assert_eq!(history.transactions[2].created_at, "2026-10-14T19:00:00Z");
    assert_eq!(history.transactions[3].created_at, "2026-10-01");
    assert_eq!(history.transactions[4].created_at, "2026-09-21T03:35:31.292Z");

    // Verify detail endpoints match listing timestamps cleanly
    let pur_win_detail =
        get_purchase_detail_inner(&db, &session, "pur_win".to_string()).expect("Win purchase detail");
    assert_eq!(pur_win_detail.created_at, "2026-09-21T03:35:31.292Z");

    let sale_posix_detail =
        get_sale_detail_inner(&db, &session, "sale_posix".to_string()).expect("POSIX sale detail");
    assert_eq!(sale_posix_detail.created_at, "2026-11-29T16:00:00.500Z");

    // Verify original raw historical rows in SQLite were preserved untouched
    db.with_connection(|conn| {
        let raw_win_stored: String = conn.query_row(
            "SELECT created_at FROM purchases WHERE id = 'pur_win'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(raw_win_stored, win_raw);
        let raw_date_only_stored: String = conn.query_row(
            "SELECT created_at FROM sales WHERE id = 'sale_date_only'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(raw_date_only_stored, date_only_raw);
        Ok(())
    })
    .unwrap();

    // Verify helper normalization idempotency
    assert_eq!(
        format_timestamp_to_iso("2026-11-29T16:00:00.500Z"),
        "2026-11-29T16:00:00.500Z"
    );

    drop(db);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_03_expenses_and_returns_store_utc_iso_and_map_unified_history_contract() {
    let (dir, db_path) = make_temp_db("expenses_returns_and_contract");
    let db = open_app_database(&db_path).expect("Open desktop DB");
    let session = AuthSession::default();
    let expense_cache = PreparedExpenseCache::default();
    let return_cache = PreparedReturnCache::default();

    let (_admin_id, prod_id, supp_id) = setup_merchant_store(&db, &session);

    // 1. Expense (EXPENSE)
    let prep_exp = prepare_expense_inner(
        &db,
        &session,
        &expense_cache,
        PrepareExpenseIpcInput {
            expense_name: "Shop Electricity".to_string(),
            amount_cents: 125000,
            category: "ELECTRICITY".to_string(),
            expense_date: "2026-11-29".to_string(),
            expense_time: "14:30".to_string(),
            notes: None,
        },
    )
    .expect("Prepare expense");
    let exp_receipt = confirm_expense_inner(
        &db,
        &session,
        &expense_cache,
        ConfirmExpenseIpcInput {
            preparation_token: prep_exp.preparation_token,
        },
    )
    .expect("Confirm expense");
    assert_valid_utc_iso8601(&exp_receipt.created_at, "ExpenseReceipt.created_at");

    std::thread::sleep(std::time::Duration::from_millis(5));

    // 2. Customer Return (CUSTOMER_RETURN)
    let prep_cust_ret = prepare_customer_return_inner(
        &db,
        &session,
        &return_cache,
        PrepareCustomerReturnIpcInput {
            customer_id: None,
            reference_sale_id: None,
            items: vec![ReturnItemInput {
                product_id: prod_id.clone(),
                quantity: 1_000,
                notes: None,
            }],
            reason: "Damaged seal".to_string(),
            refund_payment_method: Some("CASH".to_string()),
        },
    )
    .expect("Prepare customer return");
    assert_valid_utc_iso8601(&prep_cust_ret.prepared_at, "PreparedCustomerReturnQuote.prepared_at");
    let cust_ret_receipt = confirm_customer_return_inner(
        &db,
        &session,
        &return_cache,
        ConfirmCustomerReturnIpcInput {
            preparation_token: prep_cust_ret.preparation_token,
        },
    )
    .expect("Confirm customer return");
    assert_valid_utc_iso8601(&cust_ret_receipt.created_at, "CustomerReturnReceipt.created_at");

    std::thread::sleep(std::time::Duration::from_millis(5));

    // 3. Supplier Return (SUPPLIER_RETURN)
    let prep_supp_ret = prepare_supplier_return_inner(
        &db,
        &session,
        &return_cache,
        PrepareSupplierReturnIpcInput {
            supplier_id: Some(supp_id),
            reference_purchase_id: None,
            items: vec![ReturnItemInput {
                product_id: prod_id,
                quantity: 1_000,
                notes: None,
            }],
            reason: "Short weight batch".to_string(),
        },
    )
    .expect("Prepare supplier return");
    assert_valid_utc_iso8601(&prep_supp_ret.prepared_at, "PreparedSupplierReturnQuote.prepared_at");
    let supp_ret_receipt = confirm_supplier_return_inner(
        &db,
        &session,
        &return_cache,
        ConfirmSupplierReturnIpcInput {
            preparation_token: prep_supp_ret.preparation_token,
        },
    )
    .expect("Confirm supplier return");
    assert_valid_utc_iso8601(&supp_ret_receipt.created_at, "SupplierReturnReceipt.created_at");

    // 4. Also insert one legacy Windows SystemTime sale (matching exact merchant_os.db pattern) without altering DB storage
    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('sale_legacy_win', 'INV-LEGACY', NULL, 22000, 22000, 0, 'PAID', ?1, 'SystemTime { intervals: 134404468039851742 }', 'SystemTime { intervals: 134404468068978407 }')",
            params![_admin_id],
        )?;
        Ok(())
    })
    .unwrap();

    // 5. Unified history + summaries + JSON camelCase contract verification
    let history = get_unified_transactions_inner(&db, &session).expect("Unified history");
    assert_eq!(history.transactions.len(), 4);

    for tx in &history.transactions {
        assert!(
            !tx.created_at.contains("SystemTime"),
            "UnifiedTransactionItem.created_at must be normalized: {}",
            tx.created_at
        );
        assert!(
            parse_timestamp_to_epoch_millis(&tx.created_at).is_some(),
            "UnifiedTransactionItem.created_at must parse cleanly: {}",
            tx.created_at
        );
        let json_val = serde_json::to_value(tx).expect("Serialize UnifiedTransactionItem");
        assert!(json_val.get("createdAt").is_some(), "Must serialize camelCase createdAt");
        assert!(
            json_val.get("transactionDate").is_some(),
            "Must serialize camelCase transactionDate"
        );
    }

    let legacy_sale = history
        .transactions
        .iter()
        .find(|t| t.id == "sale_legacy_win")
        .expect("Legacy sale present");
    assert_eq!(legacy_sale.created_at, "2026-11-29T17:26:46.897Z");

    let returns_summary = get_returns_summary_inner(&db, &session, None).expect("Returns summary");
    assert_eq!(returns_summary.len(), 2);
    for ret in &returns_summary {
        assert_valid_utc_iso8601(&ret.created_at, "ReturnSummaryItem.created_at");
    }

    let ret_detail =
        get_return_detail_inner(&db, &session, cust_ret_receipt.return_id).expect("Return detail");
    assert_valid_utc_iso8601(&ret_detail.created_at, "ReturnDetail.created_at");

    let exp_summary = get_expenses_summary_inner(&db, &session).expect("Expenses summary");
    assert_eq!(exp_summary.expenses.len(), 1);
    assert_valid_utc_iso8601(&exp_summary.expenses[0].created_at, "ExpenseItem.created_at");

    drop(db);
    let _ = fs::remove_dir_all(&dir);
}
