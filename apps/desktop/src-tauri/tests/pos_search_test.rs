use desktop_lib::auth::AuthService;
use desktop_lib::commands::{
    confirm_sale_inner, get_sales_form_data_inner, prepare_sale_inner,
    resolve_barcode_for_sale_inner, search_products_for_sale_inner, AuthSession,
    ConfirmSaleIpcInput, PrepareSaleIpcInput, PreparedSaleCache, SaleItemIpcInput,
};
use desktop_lib::db::DatabaseManager;
use rusqlite::params;

fn setup_pos_search_context() -> (
    DatabaseManager,
    AuthSession,
    PreparedSaleCache,
    desktop_lib::auth::AuthenticatedIdentity,
    desktop_lib::auth::AuthenticatedIdentity,
) {
    let db = DatabaseManager::open_in_memory().expect("Failed to open test database");
    let session = AuthSession::default();
    let cache = PreparedSaleCache::default();

    let (emp_sales, emp_purchases_only) = db
        .with_connection(|conn| {
            conn.execute(
                "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
                 VALUES ('biz_test', 'POS Search Store', '+919876543210', 'Market St', '2026-11-29', '2026-11-29')
                 ON CONFLICT(id) DO NOTHING",
                [],
            )?;

            let admin_id = AuthService::create_initial_admin(
                conn,
                "admin_pos",
                "AdminPass123!",
                "AdminPass123!",
                "Q?",
                "A",
            )?;

            let emp_sales_id =
                AuthService::create_employee(conn, &admin_id, "cashier_1", "EmpPass123!")?;
            AuthService::set_employee_permission(conn, &admin_id, &emp_sales_id, "SALES", true)?;
            let emp_sales = AuthService::authenticate(conn, "cashier_1", "EmpPass123!")?;

            let emp_p_id =
                AuthService::create_employee(conn, &admin_id, "buyer_1", "EmpPass123!")?;
            AuthService::set_employee_permission(conn, &admin_id, &emp_p_id, "PURCHASES", true)?;
            let emp_purchases_only = AuthService::authenticate(conn, "buyer_1", "EmpPass123!")?;

            // Seed customer for offline checkout test
            conn.execute(
                "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
                 VALUES ('cust_1', 'Walkin Buyer', '+919800000001', 'Main Rd', 0, 1, '2026-11-29', '2026-11-29')",
                [],
            )?;

            // Seed varied products including identical names, special chars, and inactive item
            let products = [
                ("p_rice_25", "Basmati Rice 25kg Bag", "PACKAGED", "pcs", 180000_i64, 220000_i64, 10000_i64, 1_i64),
                ("p_rice_5", "India Gate Basmati Rice", "PACKAGED", "pcs", 45000, 52000, 15000, 1),
                ("p_sugar_a", "Refined Sugar", "PACKAGED", "kg", 3800, 4500, 20000, 1),
                ("p_sugar_b", "Refined Sugar", "LOOSE", "kg", 4000, 4800, 0, 1),
                ("p_milk_pct", "100% Pure Milk", "PACKAGED", "litre", 5200, 6000, 8000, 1),
                ("p_underscore", "A_B Special Tea", "PACKAGED", "pcs", 9000, 11000, 5000, 1),
                ("p_inactive", "Discontinued Basmati Rice", "PACKAGED", "pcs", 10000, 12000, 5000, 0),
            ];

            for (idx, (id, name, ptype, unit, cost, sell, qty, active)) in products.iter().enumerate() {
                conn.execute(
                    "INSERT INTO products (id, business_id, name, product_type, unit, cost_price_cents, selling_price_cents, min_stock_level, is_active, created_at, updated_at)
                     VALUES (?1, 'biz_test', ?2, ?3, ?4, ?5, ?6, 1000, ?7, '2026-11-29', '2026-11-29')",
                    params![id, name, ptype, unit, cost, sell, active],
                )?;
                conn.execute(
                    "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at)
                     VALUES (?1, ?2, ?3, '2026-11-29')",
                    params![format!("inv_{}", idx), id, qty],
                )?;
            }

            // Barcodes (including multiple barcodes pointing to p_rice_25)
            conn.execute(
                "INSERT INTO barcode_mappings (id, product_id, barcode, created_at)
                 VALUES ('bm_1', 'p_rice_25', '890103000001', '2026-11-29T01:00:00Z')",
                [],
            )?;
            conn.execute(
                "INSERT INTO barcode_mappings (id, product_id, barcode, created_at)
                 VALUES ('bm_2', 'p_rice_25', '890103000999', '2026-11-29T02:00:00Z')",
                [],
            )?;
            conn.execute(
                "INSERT INTO barcode_mappings (id, product_id, barcode, created_at)
                 VALUES ('bm_3', 'p_sugar_a', '890200000111', '2026-11-29T01:00:00Z')",
                [],
            )?;
            conn.execute(
                "INSERT INTO barcode_mappings (id, product_id, barcode, created_at)
                 VALUES ('bm_4', 'p_sugar_b', '890200000222', '2026-11-29T01:00:00Z')",
                [],
            )?;
            conn.execute(
                "INSERT INTO barcode_mappings (id, product_id, barcode, created_at)
                 VALUES ('bm_5', 'p_inactive', '890999999999', '2026-11-29T01:00:00Z')",
                [],
            )?;

            Ok((emp_sales, emp_purchases_only))
        })
        .expect("Failed to setup POS search context");

    (db, session, cache, emp_sales, emp_purchases_only)
}

#[test]
fn test_case_insensitive_partial_name_and_whitespace_trimming() {
    let (db, session, _cache, emp_sales, _) = setup_pos_search_context();
    session.set_identity(Some(emp_sales));

    // Case-insensitive + surrounding whitespace + prefix ranking before substring
    let results = search_products_for_sale_inner(&db, &session, "  BASMATI  ".to_string(), None)
        .expect("Search should succeed");

    assert_eq!(results.len(), 2, "Inactive 'Discontinued Basmati Rice' must be excluded");
    assert_eq!(results[0].id, "p_rice_25", "Prefix match should rank before substring match");
    assert_eq!(results[0].barcode.as_deref(), Some("890103000001"));
    assert_eq!(results[1].id, "p_rice_5");
}

#[test]
fn test_exact_and_partial_barcode_search_and_scanner_trimming() {
    let (db, session, _cache, emp_sales, _) = setup_pos_search_context();
    session.set_identity(Some(emp_sales));

    // Existing scanner path trims whitespace cleanly
    let resolved =
        resolve_barcode_for_sale_inner(&db, &session, "  890103000001 \n".to_string())
            .expect("Trimmed exact barcode should resolve");
    assert_eq!(resolved.id, "p_rice_25");
    assert_eq!(resolved.barcode.as_deref(), Some("890103000001"));

    // Secondary barcode resolves same product without duplicating rows in search
    let exact_secondary =
        search_products_for_sale_inner(&db, &session, "890103000999".to_string(), None)
            .expect("Search should succeed");
    assert_eq!(exact_secondary.len(), 1);
    assert_eq!(exact_secondary[0].id, "p_rice_25");

    // Partial barcode search matches distinct items cleanly without duplicating p_rice_25
    let partial_barcode =
        search_products_for_sale_inner(&db, &session, "890103".to_string(), None)
            .expect("Partial barcode search should succeed");
    assert_eq!(partial_barcode.len(), 1);
    assert_eq!(partial_barcode[0].id, "p_rice_25");
}

#[test]
fn test_similar_and_identical_product_names_preserve_disambiguation_fields() {
    let (db, session, _cache, emp_sales, _) = setup_pos_search_context();
    session.set_identity(Some(emp_sales));

    let matches = search_products_for_sale_inner(&db, &session, "refined sugar".to_string(), None)
        .expect("Search should succeed");
    assert_eq!(matches.len(), 2);
    assert_eq!(matches[0].id, "p_sugar_a");
    assert_eq!(matches[0].barcode.as_deref(), Some("890200000111"));
    assert_eq!(matches[0].selling_price_cents, 4500);
    assert_eq!(matches[0].current_quantity, 20000);

    assert_eq!(matches[1].id, "p_sugar_b");
    assert_eq!(matches[1].barcode.as_deref(), Some("890200000222"));
    assert_eq!(matches[1].selling_price_cents, 4800);
    assert_eq!(matches[1].current_quantity, 0);
}

#[test]
fn test_sql_like_wildcards_escaped_and_empty_or_no_match_safe() {
    let (db, session, _cache, emp_sales, _) = setup_pos_search_context();
    session.set_identity(Some(emp_sales));

    // Literal '%' must only match 100% Pure Milk, not all products
    let pct_matches = search_products_for_sale_inner(&db, &session, "%".to_string(), None)
        .expect("Wildcard % search should succeed");
    assert_eq!(pct_matches.len(), 1);
    assert_eq!(pct_matches[0].id, "p_milk_pct");

    // Literal '_' must only match A_B Special Tea, not every >=1 char product
    let underscore_matches = search_products_for_sale_inner(&db, &session, "_".to_string(), None)
        .expect("Wildcard _ search should succeed");
    assert_eq!(underscore_matches.len(), 1);
    assert_eq!(underscore_matches[0].id, "p_underscore");

    // Non-matching query returns empty Vec cleanly
    let empty_matches =
        search_products_for_sale_inner(&db, &session, "nonexistent_item_xyz".to_string(), None)
            .expect("No-match search should succeed");
    assert!(empty_matches.is_empty());

    // Whitespace-only query returns bounded active products cleanly
    let blank_matches = search_products_for_sale_inner(&db, &session, "   ".to_string(), Some(3))
        .expect("Blank search should succeed");
    assert_eq!(blank_matches.len(), 3);
}

#[test]
fn test_bounded_limit_enforced_for_large_catalogs() {
    let (db, session, _cache, emp_sales, _) = setup_pos_search_context();
    session.set_identity(Some(emp_sales));

    db.with_connection(|conn| {
        for i in 0..130 {
            let id = format!("bulk_{:03}", i);
            let name = format!("Bulk Item {:03}", i);
            conn.execute(
                "INSERT INTO products (id, business_id, name, product_type, unit, cost_price_cents, selling_price_cents, min_stock_level, is_active, created_at, updated_at)
                 VALUES (?1, 'biz_test', ?2, 'PACKAGED', 'pcs', 100, 150, 0, 1, '2026-11-29', '2026-11-29')",
                params![id, name],
            )?;
        }
        Ok(())
    })
    .expect("Bulk insert should succeed");

    let default_limited = search_products_for_sale_inner(&db, &session, "Bulk Item".to_string(), None)
        .expect("Default bounded search should succeed");
    assert_eq!(default_limited.len(), 50);

    let clamped_max = search_products_for_sale_inner(&db, &session, "Bulk Item".to_string(), Some(500))
        .expect("Clamped search should succeed");
    assert_eq!(clamped_max.len(), 100);
}

#[test]
fn test_rbac_and_offline_checkout_with_searched_product() {
    let (db, session, cache, emp_sales, emp_purchases_only) = setup_pos_search_context();

    // Unauthorized role denied
    session.set_identity(Some(emp_purchases_only));
    let err = search_products_for_sale_inner(&db, &session, "Basmati".to_string(), None)
        .expect_err("PURCHASES-only user must be denied POS product search");
    assert!(
        err.to_lowercase().contains("permission")
            || err.to_lowercase().contains("denied")
            || err.to_lowercase().contains("unauthorized"),
        "Unexpected RBAC error: {}",
        err
    );

    // Authorized cashier searches offline, checks form data barcode field, and completes sale
    session.set_identity(Some(emp_sales));
    let form_data = get_sales_form_data_inner(&db, &session).expect("Form data should load");
    assert!(form_data
        .products
        .iter()
        .any(|p| p.id == "p_rice_25" && p.barcode.as_deref() == Some("890103000001")));

    let found = search_products_for_sale_inner(&db, &session, "Basmati".to_string(), Some(10))
        .expect("Search should succeed");
    let chosen = found.first().expect("Expected Basmati match");

    let quote = prepare_sale_inner(
        &db,
        &session,
        &cache,
        PrepareSaleIpcInput {
            customer_id: Some("cust_1".to_string()),
            items: vec![SaleItemIpcInput {
                product_id: chosen.id.clone(),
                quantity: 2000,
            }],
            settlement_mode: "PAID".to_string(),
            payment_method: Some("CASH".to_string()),
        },
    )
    .expect("Prepare sale should succeed");

    let receipt = confirm_sale_inner(
        &db,
        &session,
        &cache,
        ConfirmSaleIpcInput {
            preparation_token: quote.preparation_token,
        },
    )
    .expect("Confirm sale should succeed offline");

    assert_eq!(receipt.total_amount_cents, 440000);
}
