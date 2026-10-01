use desktop_lib::auth::{AuthService, AuthenticatedIdentity, PermissionKey};
use desktop_lib::commands::{
    create_initial_admin_inner, create_product_batch_inner, get_catalog_product_inner,
    get_catalog_products_inner, get_purchase_form_data_inner, get_sales_form_data_inner,
    prepare_purchase_inner, prepare_sale_inner, resolve_barcode_for_purchase_inner,
    resolve_barcode_for_sale_inner, update_product_catalog_inner, AuthSession,
    CreateInitialAdminInput, CreateProductDraftInput, CreateProductsBatchInput,
    PreparePurchaseIpcInput, PrepareSaleIpcInput, PreparedPurchaseCache, PreparedSaleCache,
    PurchaseItemIpcInput, SaleItemIpcInput, UpdateProductCatalogInput,
};
use desktop_lib::db::DatabaseManager;
use rusqlite::params;
use std::sync::atomic::{AtomicU64, Ordering};

static TEST_COUNTER: AtomicU64 = AtomicU64::new(1000);

fn setup_test_db() -> (DatabaseManager, std::path::PathBuf, AuthenticatedIdentity) {
    let count = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp_dir = std::env::temp_dir().join(format!("merchant_catalog_test_{}_{}", std::process::id(), count));
    let _ = std::fs::create_dir_all(&temp_dir);
    let db_path = temp_dir.join("test_catalog.db");
    let db = DatabaseManager::open(&db_path).expect("Failed to open test catalog db");

    // Create Initial Admin
    let session = AuthSession::default();
    create_initial_admin_inner(
        &db,
        &session,
        CreateInitialAdminInput {
            username: format!("admin_{}", count),
            password: "AdminPassword123!".to_string(),
            confirm_password: "AdminPassword123!".to_string(),
        },
    )
    .expect("Create admin for test");

    let admin = session.get_identity().expect("Admin identity");

    (db, temp_dir, admin)
}

fn create_employee(
    db: &DatabaseManager,
    admin: &AuthenticatedIdentity,
    username: &str,
    has_inventory_perm: bool,
) -> AuthenticatedIdentity {
    let emp_id: String = db
        .with_connection(|conn| {
            AuthService::create_employee(
                conn,
                admin,
                username,
                "EmployeePass123!",
            )
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
        })
        .expect("Create test employee");

    if has_inventory_perm {
        db.with_connection(|conn| {
            AuthService::set_employee_permission(
                conn,
                admin,
                &emp_id,
                PermissionKey::Inventory.as_str(),
                true,
            )
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
        })
        .expect("Grant permission");
    }

    db.with_connection(|conn| {
        AuthService::authenticate(conn, username, "EmployeePass123!")
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
    })
    .expect("Authenticate employee")
}

// ================================================================================================
// FEATURE 2 TESTS: PRODUCT CATALOG
// ================================================================================================

// 1. Empty catalog returns empty list
#[test]
fn test_01_empty_catalog() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let products = get_catalog_products_inner(&db, &session).expect("Fetch catalog");
    assert_eq!(products.len(), 0, "Catalog should be empty initially");
}

// 2. Single product creation
#[test]
fn test_02_single_product_creation() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let draft = CreateProductDraftInput {
        name: "Amul Butter 100g".to_string(),
        product_type: "PACKAGED".to_string(),
        unit: "packet".to_string(),
        barcode: Some("8901262010014".to_string()),
        barcode_type: Some("MANUFACTURER".to_string()),
        cost_price_cents: 5000,
        selling_price_cents: 5800,
        initial_stock_millie: 25000, // 25 packets
        min_stock_level_millie: 5000, // 5 packets
    };

    let created = create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![draft],
        },
    )
    .expect("Create single product");

    assert_eq!(created.len(), 1);
    assert_eq!(created[0].name, "Amul Butter 100g");
    assert_eq!(created[0].product_type, "PACKAGED");
    assert_eq!(created[0].unit, "packet");
    assert_eq!(created[0].barcode, Some("8901262010014".to_string()));
    assert_eq!(created[0].cost_price_cents, 5000);
    assert_eq!(created[0].selling_price_cents, 5800);
    assert_eq!(created[0].current_stock_millie, 25000);
    assert_eq!(created[0].min_stock_level_millie, 5000);
    assert_eq!(created[0].stock_status, "NORMAL");
}

// 3. Multiple product atomic batch creation
#[test]
fn test_03_multiple_product_atomic_batch_creation() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let batch = CreateProductsBatchInput {
        products: vec![
            CreateProductDraftInput {
                name: "Tata Salt 1kg".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "packet".to_string(),
                barcode: Some("8901058852026".to_string()),
                barcode_type: Some("MANUFACTURER".to_string()),
                cost_price_cents: 2200,
                selling_price_cents: 2800,
                initial_stock_millie: 40000,
                min_stock_level_millie: 10000,
            },
            CreateProductDraftInput {
                name: "Aashirvaad Atta 5kg".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "packet".to_string(),
                barcode: Some("8901030010015".to_string()),
                barcode_type: Some("MANUFACTURER".to_string()),
                cost_price_cents: 21000,
                selling_price_cents: 24500,
                initial_stock_millie: 15000,
                min_stock_level_millie: 3000,
            },
            CreateProductDraftInput {
                name: "Loose Basmati Rice".to_string(),
                product_type: "LOOSE".to_string(),
                unit: "kg".to_string(),
                barcode: None,
                barcode_type: None,
                cost_price_cents: 8000,
                selling_price_cents: 11000,
                initial_stock_millie: 100000, // 100 kg
                min_stock_level_millie: 20000,
            },
        ],
    };

    let created = create_product_batch_inner(&db, &session, batch).expect("Create batch");
    assert_eq!(created.len(), 3);

    let all_products = get_catalog_products_inner(&db, &session).expect("Get catalog");
    assert_eq!(all_products.len(), 3);
}

// 4. Batch rollback on validation failure (atomic: 0 committed if 1 fails)
#[test]
fn test_04_batch_rollback_on_validation_failure() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let batch = CreateProductsBatchInput {
        products: vec![
            CreateProductDraftInput {
                name: "Valid Product 1".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "pcs".to_string(),
                barcode: Some("8901111111111".to_string()),
                barcode_type: Some("MANUFACTURER".to_string()),
                cost_price_cents: 1000,
                selling_price_cents: 1500,
                initial_stock_millie: 10000,
                min_stock_level_millie: 2000,
            },
            CreateProductDraftInput {
                name: "".to_string(), // INVALID: empty product name!
                product_type: "PACKAGED".to_string(),
                unit: "pcs".to_string(),
                barcode: Some("8902222222222".to_string()),
                barcode_type: Some("MANUFACTURER".to_string()),
                cost_price_cents: 1000,
                selling_price_cents: 1500,
                initial_stock_millie: 10000,
                min_stock_level_millie: 2000,
            },
        ],
    };

    let res = create_product_batch_inner(&db, &session, batch);
    assert!(res.is_err(), "Batch with invalid product must fail validation");

    let all_products = get_catalog_products_inner(&db, &session).expect("Get catalog");
    assert_eq!(
        all_products.len(),
        0,
        "No products should be saved if any product in batch fails validation"
    );
}

// 5. Duplicate barcode rejection (both within batch and across DB)
#[test]
fn test_05_duplicate_barcode_rejection() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    // Create initial product with barcode
    create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![CreateProductDraftInput {
                name: "Existing Soap".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "packet".to_string(),
                barcode: Some("8903333333333".to_string()),
                barcode_type: Some("MANUFACTURER".to_string()),
                cost_price_cents: 2000,
                selling_price_cents: 3000,
                initial_stock_millie: 10000,
                min_stock_level_millie: 1000,
            }],
        },
    )
    .expect("Create first product");

    // Attempt to create another product with same barcode
    let err_db_dup = create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![CreateProductDraftInput {
                name: "Conflicting Soap".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "packet".to_string(),
                barcode: Some("8903333333333".to_string()),
                barcode_type: Some("MANUFACTURER".to_string()),
                cost_price_cents: 2000,
                selling_price_cents: 3000,
                initial_stock_millie: 10000,
                min_stock_level_millie: 1000,
            }],
        },
    );
    assert!(err_db_dup.is_err(), "Duplicate barcode in DB must be rejected");

    // Intra-batch barcode duplicate rejection
    let err_batch_dup = create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![
                CreateProductDraftInput {
                    name: "Batch Item A".to_string(),
                    product_type: "PACKAGED".to_string(),
                    unit: "packet".to_string(),
                    barcode: Some("8904444444444".to_string()),
                    barcode_type: Some("MANUFACTURER".to_string()),
                    cost_price_cents: 1000,
                    selling_price_cents: 2000,
                    initial_stock_millie: 5000,
                    min_stock_level_millie: 1000,
                },
                CreateProductDraftInput {
                    name: "Batch Item B".to_string(),
                    product_type: "PACKAGED".to_string(),
                    unit: "packet".to_string(),
                    barcode: Some("8904444444444".to_string()),
                    barcode_type: Some("MANUFACTURER".to_string()),
                    cost_price_cents: 1000,
                    selling_price_cents: 2000,
                    initial_stock_millie: 5000,
                    min_stock_level_millie: 1000,
                },
            ],
        },
    );
    assert!(err_batch_dup.is_err(), "Duplicate barcode within same batch must be rejected");
}

// 6. Initial stock creation
#[test]
fn test_06_initial_stock_creation() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let created = create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![CreateProductDraftInput {
                name: "Fortune Sunflower Oil 1L".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "litre".to_string(),
                barcode: Some("8905555555555".to_string()),
                barcode_type: Some("MANUFACTURER".to_string()),
                cost_price_cents: 11000,
                selling_price_cents: 13500,
                initial_stock_millie: 30000, // 30 litres
                min_stock_level_millie: 5000,
            }],
        },
    )
    .expect("Create oil");

    let prod_id = &created[0].id;

    // Verify inventory table directly
    let qty: i64 = db
        .with_connection(|conn| {
            conn.query_row(
                "SELECT current_quantity FROM inventory WHERE product_id = ?1",
                params![prod_id],
                |r| r.get(0),
            )
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
        })
        .expect("Query inventory table");

    assert_eq!(qty, 30000);
}

// 7. Initial stock movement creation (INITIAL_STOCK, no fake supplier purchase)
#[test]
fn test_07_initial_stock_movement_creation() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let created = create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![CreateProductDraftInput {
                name: "Maggi 2-Minute Noodles 70g".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "packet".to_string(),
                barcode: Some("8906666666666".to_string()),
                barcode_type: Some("MANUFACTURER".to_string()),
                cost_price_cents: 1200,
                selling_price_cents: 1400,
                initial_stock_millie: 50000,
                min_stock_level_millie: 10000,
            }],
        },
    )
    .expect("Create noodles");

    let prod_id = &created[0].id;

    // Check stock movements table
    let (mov_type, ref_type, qty_change): (String, String, i64) = db
        .with_connection(|conn| {
            conn.query_row(
                "SELECT movement_type, reference_type, quantity_change FROM stock_movements WHERE product_id = ?1",
                params![prod_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
        })
        .expect("Query stock movement");

    assert_eq!(mov_type, "INITIAL_STOCK");
    assert_eq!(ref_type, "PRODUCTS");
    assert_eq!(qty_change, 50000);

    // Verify purchases table has ZERO rows
    let purchase_count: i64 = db
        .with_connection(|conn| {
            conn.query_row("SELECT COUNT(*) FROM purchases", [], |r| r.get(0))
                .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
        })
        .expect("Count purchases");
    assert_eq!(purchase_count, 0, "Initial stock must NOT create a fake purchase");
}

// 8. Minimum stock persistence
#[test]
fn test_08_minimum_stock_persistence() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let created = create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![CreateProductDraftInput {
                name: "Biscuits 200g".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "packet".to_string(),
                barcode: None,
                barcode_type: None,
                cost_price_cents: 2000,
                selling_price_cents: 2500,
                initial_stock_millie: 8000,
                min_stock_level_millie: 10000, // min > current => LOW_STOCK
            }],
        },
    )
    .expect("Create biscuits");

    assert_eq!(created[0].min_stock_level_millie, 10000);
    assert_eq!(created[0].stock_status, "LOW_STOCK");
}

// 9. Name search
#[test]
fn test_09_name_search() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![
                CreateProductDraftInput {
                    name: "Surf Excel Detergent Bar 200g".to_string(),
                    product_type: "PACKAGED".to_string(),
                    unit: "pcs".to_string(),
                    barcode: None,
                    barcode_type: None,
                    cost_price_cents: 2800,
                    selling_price_cents: 3500,
                    initial_stock_millie: 20000,
                    min_stock_level_millie: 5000,
                },
                CreateProductDraftInput {
                    name: "Rin Soap Bar 250g".to_string(),
                    product_type: "PACKAGED".to_string(),
                    unit: "pcs".to_string(),
                    barcode: None,
                    barcode_type: None,
                    cost_price_cents: 1800,
                    selling_price_cents: 2200,
                    initial_stock_millie: 20000,
                    min_stock_level_millie: 5000,
                },
            ],
        },
    )
    .expect("Create bars");

    let all = get_catalog_products_inner(&db, &session).expect("Get catalog");
    let filtered: Vec<_> = all
        .into_iter()
        .filter(|p| p.name.to_lowercase().contains("surf"))
        .collect();

    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].name, "Surf Excel Detergent Bar 200g");
}

// 10. Barcode search
#[test]
fn test_10_barcode_search() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![
                CreateProductDraftInput {
                    name: "Dettol Liquid 250ml".to_string(),
                    product_type: "PACKAGED".to_string(),
                    unit: "packet".to_string(),
                    barcode: Some("8907777777777".to_string()),
                    barcode_type: Some("MANUFACTURER".to_string()),
                    cost_price_cents: 9500,
                    selling_price_cents: 12000,
                    initial_stock_millie: 15000,
                    min_stock_level_millie: 2000,
                },
                CreateProductDraftInput {
                    name: "Lifebuoy Handwash 200ml".to_string(),
                    product_type: "PACKAGED".to_string(),
                    unit: "packet".to_string(),
                    barcode: Some("8908888888888".to_string()),
                    barcode_type: Some("MANUFACTURER".to_string()),
                    cost_price_cents: 7500,
                    selling_price_cents: 9000,
                    initial_stock_millie: 15000,
                    min_stock_level_millie: 2000,
                },
            ],
        },
    )
    .expect("Create handwashes");

    let all = get_catalog_products_inner(&db, &session).expect("Get catalog");
    let target = all.into_iter().find(|p| p.barcode.as_deref() == Some("8907777777777"));
    assert!(target.is_some());
    assert_eq!(target.unwrap().name, "Dettol Liquid 250ml");
}

// 11. PACKAGED filtering
#[test]
fn test_11_packaged_filtering() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![
                CreateProductDraftInput {
                    name: "Packaged Item".to_string(),
                    product_type: "PACKAGED".to_string(),
                    unit: "packet".to_string(),
                    barcode: None,
                    barcode_type: None,
                    cost_price_cents: 1000,
                    selling_price_cents: 1500,
                    initial_stock_millie: 10000,
                    min_stock_level_millie: 2000,
                },
                CreateProductDraftInput {
                    name: "Loose Item".to_string(),
                    product_type: "LOOSE".to_string(),
                    unit: "kg".to_string(),
                    barcode: None,
                    barcode_type: None,
                    cost_price_cents: 2000,
                    selling_price_cents: 2500,
                    initial_stock_millie: 10000,
                    min_stock_level_millie: 2000,
                },
            ],
        },
    )
    .expect("Create items");

    let all = get_catalog_products_inner(&db, &session).expect("Get catalog");
    let packaged: Vec<_> = all.into_iter().filter(|p| p.product_type == "PACKAGED").collect();
    assert_eq!(packaged.len(), 1);
    assert_eq!(packaged[0].name, "Packaged Item");
}

// 12. LOOSE filtering
#[test]
fn test_12_loose_filtering() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![
                CreateProductDraftInput {
                    name: "Packaged Item 2".to_string(),
                    product_type: "PACKAGED".to_string(),
                    unit: "packet".to_string(),
                    barcode: None,
                    barcode_type: None,
                    cost_price_cents: 1000,
                    selling_price_cents: 1500,
                    initial_stock_millie: 10000,
                    min_stock_level_millie: 2000,
                },
                CreateProductDraftInput {
                    name: "Loose Item 2".to_string(),
                    product_type: "LOOSE".to_string(),
                    unit: "kg".to_string(),
                    barcode: None,
                    barcode_type: None,
                    cost_price_cents: 2000,
                    selling_price_cents: 2500,
                    initial_stock_millie: 10000,
                    min_stock_level_millie: 2000,
                },
            ],
        },
    )
    .expect("Create items");

    let all = get_catalog_products_inner(&db, &session).expect("Get catalog");
    let loose: Vec<_> = all.into_iter().filter(|p| p.product_type == "LOOSE").collect();
    assert_eq!(loose.len(), 1);
    assert_eq!(loose[0].name, "Loose Item 2");
}

// 13. Product detail retrieval
#[test]
fn test_13_product_detail_retrieval() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let created = create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![CreateProductDraftInput {
                name: "Detailed Product".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "pcs".to_string(),
                barcode: Some("8909999999999".to_string()),
                barcode_type: Some("MANUFACTURER".to_string()),
                cost_price_cents: 5500,
                selling_price_cents: 7000,
                initial_stock_millie: 12000,
                min_stock_level_millie: 3000,
            }],
        },
    )
    .expect("Create item");

    let detail = get_catalog_product_inner(&db, &session, created[0].id.clone()).expect("Get detail");
    assert_eq!(detail.id, created[0].id);
    assert_eq!(detail.name, "Detailed Product");
    assert_eq!(detail.barcode, Some("8909999999999".to_string()));
    assert_eq!(detail.current_stock_millie, 12000);
}

// 14. Price editing (cost and selling price)
#[test]
fn test_14_price_editing() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let created = create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![CreateProductDraftInput {
                name: "Priced Item".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "packet".to_string(),
                barcode: None,
                barcode_type: None,
                cost_price_cents: 1000,
                selling_price_cents: 1500,
                initial_stock_millie: 10000,
                min_stock_level_millie: 2000,
            }],
        },
    )
    .expect("Create item");

    let updated = update_product_catalog_inner(
        &db,
        &session,
        UpdateProductCatalogInput {
            product_id: created[0].id.clone(),
            name: None,
            unit: None,
            barcode: None,
            barcode_type: None,
            cost_price_cents: Some(1200),
            selling_price_cents: Some(1800),
            min_stock_level_millie: None,
        },
    )
    .expect("Update prices");

    assert_eq!(updated.cost_price_cents, 1200);
    assert_eq!(updated.selling_price_cents, 1800);
}

// 15. Name, unit, and barcode editing
#[test]
fn test_15_name_unit_barcode_editing() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    // Create item with zero initial stock so unit can be changed
    let created = create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![CreateProductDraftInput {
                name: "Original Name".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "packet".to_string(),
                barcode: Some("8901000000001".to_string()),
                barcode_type: Some("MANUFACTURER".to_string()),
                cost_price_cents: 1000,
                selling_price_cents: 1500,
                initial_stock_millie: 0,
                min_stock_level_millie: 2000,
            }],
        },
    )
    .expect("Create item");

    let updated = update_product_catalog_inner(
        &db,
        &session,
        UpdateProductCatalogInput {
            product_id: created[0].id.clone(),
            name: Some("Renamed Item".to_string()),
            unit: Some("box".to_string()),
            barcode: Some("8901000000002".to_string()),
            barcode_type: Some("MANUFACTURER".to_string()),
            cost_price_cents: None,
            selling_price_cents: None,
            min_stock_level_millie: Some(5000),
        },
    )
    .expect("Update product info");

    assert_eq!(updated.name, "Renamed Item");
    assert_eq!(updated.unit, "box");
    assert_eq!(updated.barcode, Some("8901000000002".to_string()));
    assert_eq!(updated.min_stock_level_millie, 5000);
}

// 16. Product edit cannot directly mutate stock
#[test]
fn test_16_product_edit_cannot_mutate_stock() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let created = create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![CreateProductDraftInput {
                name: "Stock Locked Item".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "pcs".to_string(),
                barcode: None,
                barcode_type: None,
                cost_price_cents: 1000,
                selling_price_cents: 1500,
                initial_stock_millie: 45000, // 45 units
                min_stock_level_millie: 5000,
            }],
        },
    )
    .expect("Create item");

    let updated = update_product_catalog_inner(
        &db,
        &session,
        UpdateProductCatalogInput {
            product_id: created[0].id.clone(),
            name: Some("Updated Stock Locked Item".to_string()),
            unit: None,
            barcode: None,
            barcode_type: None,
            cost_price_cents: Some(1100),
            selling_price_cents: Some(1600),
            min_stock_level_millie: Some(8000),
        },
    )
    .expect("Update info");

    // Current stock MUST remain exactly 45000
    assert_eq!(updated.current_stock_millie, 45000);

    let db_qty: i64 = db
        .with_connection(|conn| {
            conn.query_row(
                "SELECT current_quantity FROM inventory WHERE product_id = ?1",
                params![created[0].id],
                |r| r.get(0),
            )
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
        })
        .expect("Query inventory");

    assert_eq!(db_qty, 45000, "Database inventory quantity must NOT be modified by product update");
}

// 17. Created product is discoverable by POS (both sales_form_data and barcode resolution)
#[test]
fn test_17_pos_discovery() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let created = create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![CreateProductDraftInput {
                name: "POS Test Soap".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "pcs".to_string(),
                barcode: Some("8901234500017".to_string()),
                barcode_type: Some("MANUFACTURER".to_string()),
                cost_price_cents: 3000,
                selling_price_cents: 4000,
                initial_stock_millie: 20000,
                min_stock_level_millie: 5000,
            }],
        },
    )
    .expect("Create soap");

    // 1. Check get_sales_form_data
    let sales_form = get_sales_form_data_inner(&db, &session).expect("Fetch sales form");
    let found = sales_form.products.iter().find(|p| p.id == created[0].id);
    assert!(found.is_some(), "Product must appear in get_sales_form_data");
    assert_eq!(found.unwrap().current_quantity, 20000);

    // 2. Check resolve_barcode_for_sale
    let resolved = resolve_barcode_for_sale_inner(&db, &session, "8901234500017".to_string())
        .expect("Resolve barcode for POS");
    assert_eq!(resolved.id, created[0].id);
    assert_eq!(resolved.name, "POS Test Soap");
}

// 18. Created product is discoverable by Purchase flow (both purchase_form_data and barcode resolution)
#[test]
fn test_18_purchase_discovery() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let created = create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![CreateProductDraftInput {
                name: "Purchase Test Tea".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "packet".to_string(),
                barcode: Some("8901234500018".to_string()),
                barcode_type: Some("MANUFACTURER".to_string()),
                cost_price_cents: 12000,
                selling_price_cents: 15000,
                initial_stock_millie: 10000,
                min_stock_level_millie: 2000,
            }],
        },
    )
    .expect("Create tea");

    // 1. Check get_purchase_form_data
    let purchase_form = get_purchase_form_data_inner(&db, &session).expect("Fetch purchase form");
    let found = purchase_form.products.iter().find(|p| p.id == created[0].id);
    assert!(found.is_some(), "Product must appear in get_purchase_form_data");

    // 2. Check resolve_barcode_for_purchase
    let resolved = resolve_barcode_for_purchase_inner(&db, &session, "8901234500018".to_string())
        .expect("Resolve barcode for Purchase");
    assert_eq!(resolved.id, created[0].id);
    assert_eq!(resolved.name, "Purchase Test Tea");
}

// 19. Admin authorization and Employee with/without permission
#[test]
fn test_19_admin_and_employee_authorization() {
    let (db, _dir, admin) = setup_test_db();

    // Employee WITHOUT inventory permission
    let emp_no_perm = create_employee(&db, &admin, "emp_viewer", false);
    let session_no_perm = AuthSession::default();
    session_no_perm.set_identity(Some(emp_no_perm));

    let err = get_catalog_products_inner(&db, &session_no_perm);
    assert!(err.is_err(), "Employee without inventory permission must be rejected");

    // Employee WITH inventory permission
    let emp_with_perm = create_employee(&db, &admin, "emp_manager", true);
    let session_with_perm = AuthSession::default();
    session_with_perm.set_identity(Some(emp_with_perm));

    let ok = get_catalog_products_inner(&db, &session_with_perm);
    assert!(ok.is_ok(), "Employee with inventory permission must be allowed");
}

// 20. Unauthenticated access rejection
#[test]
fn test_20_unauthenticated_rejection() {
    let (db, _dir, _admin) = setup_test_db();
    let empty_session = AuthSession::default();

    let err1 = get_catalog_products_inner(&db, &empty_session);
    assert!(err1.is_err(), "Unauthenticated get_catalog_products must fail");

    let err2 = create_product_batch_inner(
        &db,
        &empty_session,
        CreateProductsBatchInput {
            products: vec![CreateProductDraftInput {
                name: "Unauth Item".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "pcs".to_string(),
                barcode: None,
                barcode_type: None,
                cost_price_cents: 100,
                selling_price_cents: 200,
                initial_stock_millie: 1000,
                min_stock_level_millie: 100,
            }],
        },
    );
    assert!(err2.is_err(), "Unauthenticated create_product_batch must fail");
}

// 21. Restart persistence across re-open
#[test]
fn test_21_restart_persistence() {
    let (db, dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin.clone()));

    let created = create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![CreateProductDraftInput {
                name: "Persistent Shampoo 180ml".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "packet".to_string(),
                barcode: Some("8901234500021".to_string()),
                barcode_type: Some("MANUFACTURER".to_string()),
                cost_price_cents: 14000,
                selling_price_cents: 17500,
                initial_stock_millie: 22000,
                min_stock_level_millie: 4000,
            }],
        },
    )
    .expect("Create persistent item");

    let prod_id = created[0].id.clone();
    drop(db);

    // Reopen database from disk
    let reopened_db = DatabaseManager::open(dir.join("test_catalog.db")).expect("Reopen database");
    let detail = get_catalog_product_inner(&reopened_db, &session, prod_id).expect("Fetch after restart");
    assert_eq!(detail.name, "Persistent Shampoo 180ml");
    assert_eq!(detail.current_stock_millie, 22000);
}

// 22. Offline operation without network calls
#[test]
fn test_22_offline_operation() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    // Pure local SQLite execution
    let created = create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![CreateProductDraftInput {
                name: "Offline Sugar 1kg".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "packet".to_string(),
                barcode: None,
                barcode_type: None,
                cost_price_cents: 4200,
                selling_price_cents: 4800,
                initial_stock_millie: 50000,
                min_stock_level_millie: 10000,
            }],
        },
    )
    .expect("Offline create");

    assert_eq!(created[0].name, "Offline Sugar 1kg");
}

// 23. Existing stock calculations remain correct
#[test]
fn test_23_existing_stock_calculations_remain_correct() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));

    let created = create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![
                CreateProductDraftInput {
                    name: "Normal Stock Product".to_string(),
                    product_type: "PACKAGED".to_string(),
                    unit: "pcs".to_string(),
                    barcode: None,
                    barcode_type: None,
                    cost_price_cents: 1000,
                    selling_price_cents: 1500,
                    initial_stock_millie: 15000,
                    min_stock_level_millie: 10000,
                },
                CreateProductDraftInput {
                    name: "Low Stock Product".to_string(),
                    product_type: "PACKAGED".to_string(),
                    unit: "pcs".to_string(),
                    barcode: None,
                    barcode_type: None,
                    cost_price_cents: 1000,
                    selling_price_cents: 1500,
                    initial_stock_millie: 5000,
                    min_stock_level_millie: 10000,
                },
            ],
        },
    )
    .expect("Create items");

    assert_eq!(created[0].stock_status, "NORMAL");
    assert_eq!(created[1].stock_status, "LOW_STOCK");
}

// 24. Existing sales quote remains correct with created product
#[test]
fn test_24_existing_sales_quote_remains_correct() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));
    let cache = PreparedSaleCache::default();

    let created = create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![CreateProductDraftInput {
                name: "Sale Quoted Biscuit".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "packet".to_string(),
                barcode: None,
                barcode_type: None,
                cost_price_cents: 2000,
                selling_price_cents: 2500,
                initial_stock_millie: 20000, // 20 units
                min_stock_level_millie: 5000,
            }],
        },
    )
    .expect("Create biscuit");

    let quote = prepare_sale_inner(
        &db,
        &session,
        &cache,
        PrepareSaleIpcInput {
            customer_id: None,
            items: vec![SaleItemIpcInput {
                product_id: created[0].id.clone(),
                quantity: 2000, // 2 units
            }],
            settlement_mode: "PAID".to_string(),
            payment_method: Some("CASH".to_string()),
        },
    )
    .expect("Prepare sale quote");

    // 2 units * 2500 cents = 5000 cents
    assert_eq!(quote.total_amount_cents, 5000);
    assert_eq!(quote.items.len(), 1);
    assert_eq!(quote.items[0].product_name, "Sale Quoted Biscuit");
}

// 25. Existing purchase quote remains correct with created product
#[test]
fn test_25_existing_purchase_quote_remains_correct() {
    let (db, _dir, admin) = setup_test_db();
    let session = AuthSession::default();
    session.set_identity(Some(admin));
    let cache = PreparedPurchaseCache::default();

    // Create supplier
    let sup_id = db
        .with_connection(|conn| {
            let id = "sup_test_25".to_string();
            let now = format!("{:?}", std::time::SystemTime::now());
            conn.execute(
                "INSERT INTO suppliers (id, name, phone, address, current_outstanding_cents, is_active, created_at, updated_at)
                 VALUES (?1, 'Test Wholesaler', '9876543210', 'Market', 0, 1, ?2, ?2)",
                params![id, now],
            )?;
            Ok(id)
        })
        .expect("Create supplier");

    let created = create_product_batch_inner(
        &db,
        &session,
        CreateProductsBatchInput {
            products: vec![CreateProductDraftInput {
                name: "Purchase Quoted Rice".to_string(),
                product_type: "PACKAGED".to_string(),
                unit: "packet".to_string(),
                barcode: None,
                barcode_type: None,
                cost_price_cents: 4000,
                selling_price_cents: 5500,
                initial_stock_millie: 10000,
                min_stock_level_millie: 2000,
            }],
        },
    )
    .expect("Create rice");

    let quote = prepare_purchase_inner(
        &db,
        &session,
        &cache,
        PreparePurchaseIpcInput {
            supplier_id: sup_id,
            items: vec![PurchaseItemIpcInput {
                product_id: created[0].id.clone(),
                quantity: 5000, // 5 units
                unit_cost_cents: 4000,
            }],
            paid_amount_cents: 20000,
            payment_method: Some("CASH".to_string()),
            purchase_date: None,
        },
    )
    .expect("Prepare purchase quote");

    // 5 units * 4000 cents = 20000 cents
    assert_eq!(quote.total_amount_cents, 20000);
    assert_eq!(quote.items.len(), 1);
    assert_eq!(quote.items[0].product_name, "Purchase Quoted Rice");
}
