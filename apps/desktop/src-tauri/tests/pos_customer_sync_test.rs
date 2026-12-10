use desktop_lib::auth::AuthService;
use desktop_lib::cloud::models::*;
use desktop_lib::cloud::service::CloudService;
use desktop_lib::commands::*;
use desktop_lib::db::migration::run_sync_migrations;
use desktop_lib::db::DatabaseManager;
use desktop_lib::engine::commands::*;
use desktop_lib::engine::transaction::TransactionEngine;
use desktop_lib::engine::BusinessEngine;
use desktop_lib::sync::models::*;
use desktop_lib::sync::outbox::OutboxRepository;
use desktop_lib::sync::service::SyncService;
use desktop_lib::sync::worker::{SyncWorker, WorkerHealthStatus};
use rusqlite::params;

// ================================================================================================
// TEST FIXTURES & SEEDING HELPERS
// ================================================================================================

struct TestContext {
    db: DatabaseManager,
    session: AuthSession,
    sale_cache: PreparedSaleCache,
    cloud_service: CloudService,
    sync_service: SyncService,
    merchant_account: CloudMerchantAccount,
    #[allow(dead_code)]
    device: CloudDevice,
    auth_token: String,
}

fn setup_test_context(prefix: &str) -> TestContext {
    let db = DatabaseManager::open_in_memory().expect("Failed to open in-memory test DB");

    // Apply full sync migrations
    db.with_connection(|conn| {
        run_sync_migrations(conn)
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
    })
    .expect("Run sync migrations");

    let cloud_service = CloudService::new();
    let sync_service = SyncService::new();

    let merchant_id = format!("cmacct_{}", prefix);
    let biz_id = format!("cbiz_{}", prefix);
    let dev_id = format!("cdev_{}", prefix);
    let user_id = format!("cuser_{}", prefix);

    let (merchant_account, device, token) = db
        .with_connection(|conn| {
            let acct = cloud_service
                .create_merchant_account(
                    conn,
                    &merchant_id,
                    Some(&format!("Test Store {}", prefix)),
                    CloudMerchantAccountStatus::Active,
                )
                .map_err(|e| {
                    eprintln!("Failed at create_merchant_account: {:?}", e);
                    desktop_lib::engine::EngineError::DatabaseError(e.to_string())
                })?;

            let biz = cloud_service
                .create_business(
                    conn,
                    &biz_id,
                    &merchant_id,
                    &format!("Retail Business {}", prefix),
                    CloudBusinessStatus::Active,
                )
                .map_err(|e| {
                    eprintln!("Failed at create_business: {:?}", e);
                    desktop_lib::engine::EngineError::DatabaseError(e.to_string())
                })?;

            let cuser = cloud_service
                .create_business_user(
                    conn,
                    &format!("cbu_{}", prefix),
                    &merchant_id,
                    &biz_id,
                    &user_id,
                    CloudUserRole::Owner,
                    CloudBusinessUserStatus::Active,
                )
                .map_err(|e| {
                    eprintln!("Failed at create_business_user: {:?}", e);
                    desktop_lib::engine::EngineError::DatabaseError(e.to_string())
                })?;

            let dev = cloud_service
                .create_device(
                    conn,
                    &dev_id,
                    &merchant_id,
                    CloudDeviceType::Desktop,
                    "Checkout Terminal 1",
                    CloudDeviceStatus::Active,
                )
                .map_err(|e| {
                    eprintln!("Failed at create_device: {:?}", e);
                    desktop_lib::engine::EngineError::DatabaseError(e.to_string())
                })?;

            let session_auth = cloud_service
                .create_test_session(conn, &merchant_id, &biz_id, &cuser.id, &dev_id, CloudUserRole::Owner)
                .map_err(|e| {
                    eprintln!("Failed at create_test_session: {:?}", e);
                    desktop_lib::engine::EngineError::DatabaseError(e.to_string())
                })?;

            // Seed local identity tables
            conn.execute(
                "INSERT INTO merchant_accounts (id, mobile_number, mobile_verified, status, created_at, updated_at)
                 VALUES (?1, '+919876543210', 1, 'ACTIVE', '2026-11-01', '2026-11-01')
                 ON CONFLICT(id) DO NOTHING",
                params![acct.id],
            ).map_err(|e| {
                eprintln!("Failed at INSERT INTO merchant_accounts: {:?}", e);
                e
            })?;

            conn.execute(
                "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
                 VALUES (?1, 'Retail Store', '+919876543210', 'Main Market', '2026-11-01', '2026-11-01')
                 ON CONFLICT(id) DO NOTHING",
                params![biz.id],
            ).map_err(|e| {
                eprintln!("Failed at INSERT INTO businesses: {:?}", e);
                e
            })?;

            conn.execute(
                "INSERT INTO devices (id, merchant_account_id, device_type, device_name, status, registered_at, last_seen_at)
                 VALUES (?1, ?2, 'DESKTOP', 'Counter POS 1', 'ACTIVE', '2026-11-01', '2026-11-01')
                 ON CONFLICT(id) DO NOTHING",
                params![dev.id, acct.id],
            ).map_err(|e| {
                eprintln!("Failed at INSERT INTO devices: {:?}", e);
                e
            })?;

            // Seed local user and permissions
            let _admin_id = AuthService::create_initial_admin(
                conn,
                "admin_test",
                "AdminPass123!",
                "AdminPass123!",
                "Secret Question?",
                "Secret Answer",
            ).map_err(|e| {
                eprintln!("Failed at create_initial_admin: {:?}", e);
                e
            })?;

            // Seed a test product and inventory for credit sales
            conn.execute(
                "INSERT INTO products (id, business_id, name, product_type, unit, selling_price_cents, is_active, created_at, updated_at)
                 VALUES ('prod_rice', ?1, 'Basmati Rice 1kg', 'PACKAGED', 'packet', 12000, 1, '2026-11-01', '2026-11-01')
                 ON CONFLICT(id) DO NOTHING",
                params![biz.id],
            ).map_err(|e| {
                eprintln!("Failed at INSERT INTO products: {:?}", e);
                e
            })?;

            conn.execute(
                "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at)
                 VALUES ('inv_rice', 'prod_rice', 100000, '2026-11-01')
                 ON CONFLICT(id) DO NOTHING",
                [],
            ).map_err(|e| {
                eprintln!("Failed at INSERT INTO inventory: {:?}", e);
                e
            })?;

            Ok((acct, dev, session_auth.token))
        })
        .map_err(|e| {
            eprintln!("CRITICAL ERROR SEEDING CONTEXT: {:?}", e);
            e
        })
        .expect("Seed local & cloud context");

    let admin_identity = db
        .with_connection(|conn| {
            AuthService::authenticate(conn, "admin_test", "AdminPass123!")
                .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
        })
        .expect("Authenticate local admin");

    let session = AuthSession::default();
    session.set_identity(Some(admin_identity));

    let sale_cache = PreparedSaleCache::default();

    TestContext {
        db,
        session,
        sale_cache,
        cloud_service,
        sync_service,
        merchant_account,
        device,
        auth_token: token,
    }
}

// ================================================================================================
// 1. ACTUAL POS CUSTOMER CREATION GENERATES OUTBOX EVENT
// ================================================================================================

#[test]
fn test_01_pos_customer_creation_generates_outbox_event() {
    let ctx = setup_test_context("create1");

    let req = CreateCustomerForSaleRequest {
        name: "Ramesh Sharma".to_string(),
        phone: Some("+919811122233".to_string()),
    };

    let cust_summary = create_customer_for_sale_inner(&ctx.db, &ctx.session, req)
        .expect("Failed to create customer from POS");

    assert_eq!(cust_summary.name, "Ramesh Sharma");
    assert_eq!(cust_summary.phone, Some("+919811122233".to_string()));
    assert_eq!(cust_summary.current_balance_cents, 0);

    // Verify row in SQLite customers table
    let cust_row: (String, String, i64) = ctx
        .db
        .with_connection(|conn| {
            let res = conn.query_row(
                "SELECT name, phone, current_credit_cents FROM customers WHERE id = ?1",
                params![cust_summary.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            Ok(res)
        })
        .expect("Customer in database");

    assert_eq!(cust_row.0, "Ramesh Sharma");
    assert_eq!(cust_row.1, "+919811122233");
    assert_eq!(cust_row.2, 0);

    // Verify corresponding sync_outbox entry was created atomically
    let outbox_entries = ctx
        .db
        .with_connection(|conn| {
            let entries = OutboxRepository::get_pending_outbox_events(conn, &ctx.merchant_account.id, 10)
                .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;
            Ok(entries)
        })
        .expect("Fetch pending outbox events");

    assert_eq!(outbox_entries.len(), 1);
    let entry = &outbox_entries[0];
    assert_eq!(entry.entity_type, "CUSTOMER");
    assert_eq!(entry.entity_id, cust_summary.id);
    assert_eq!(entry.operation, SyncOperation::Create);
    assert_eq!(entry.status, OutboxStatus::Pending);

    // Verify payload contents
    let payload: CustomerSyncPayload = serde_json::from_str(&entry.payload).expect("Parse payload");
    assert_eq!(payload.id, cust_summary.id);
    assert_eq!(payload.name, "Ramesh Sharma");
    assert_eq!(payload.phone, Some("+919811122233".to_string()));
    assert_eq!(payload.current_credit_cents, 0);
    assert_eq!(payload.version, 1);
    assert!(payload.is_active);
}

// ================================================================================================
// 2. SUPPORTED CUSTOMER UPDATES GENERATE APPROPRIATE EVENTS
// ================================================================================================

#[test]
fn test_02_customer_credit_sale_generates_update_outbox_event() {
    let ctx = setup_test_context("update1");

    // 1. Create customer
    let cust = create_customer_for_sale_inner(
        &ctx.db,
        &ctx.session,
        CreateCustomerForSaleRequest {
            name: "Suresh Gupta".to_string(),
            phone: Some("+919822233344".to_string()),
        },
    )
    .expect("Create customer");

    // 2. Execute CREDIT sale (1 packet rice = 12000 cents)
    let prep_input = PrepareSaleIpcInput {
        customer_id: Some(cust.id.clone()),
        items: vec![SaleItemIpcInput {
            product_id: "prod_rice".to_string(),
            quantity: 1000,
        }],
        settlement_mode: "CREDIT".to_string(),
        payment_method: None,
    };

    let quote = prepare_sale_inner(&ctx.db, &ctx.session, &ctx.sale_cache, prep_input)
        .expect("Prepare sale failed");
    let receipt = confirm_sale_inner(
        &ctx.db,
        &ctx.session,
        &ctx.sale_cache,
        ConfirmSaleIpcInput {
            preparation_token: quote.preparation_token,
        },
    )
    .expect("Confirm sale failed");

    assert_eq!(receipt.credit_amount_cents, 12000);

    // 3. Verify customer current_credit_cents was incremented
    let credit_cents: i64 = ctx
        .db
        .with_connection(|conn| {
            let cr = conn.query_row(
                "SELECT current_credit_cents FROM customers WHERE id = ?1",
                params![cust.id],
                |r| r.get(0),
            )?;
            Ok(cr)
        })
        .expect("Read customer credit");
    assert_eq!(credit_cents, 12000);

    // 4. Verify outbox events: should have 1 CREATE and 1 UPDATE
    let entries = ctx
        .db
        .with_connection(|conn| {
            let res = OutboxRepository::get_pending_outbox_events(conn, &ctx.merchant_account.id, 10)
                .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;
            Ok(res)
        })
        .expect("Pending outbox events");

    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].operation, SyncOperation::Create);
    assert_eq!(entries[1].operation, SyncOperation::Update);
    assert_eq!(entries[1].entity_id, cust.id);

    let update_payload: CustomerSyncPayload =
        serde_json::from_str(&entries[1].payload).expect("Parse update payload");
    assert_eq!(update_payload.current_credit_cents, 12000);
    assert_eq!(update_payload.version, 2);
}

// ================================================================================================
// 3. ARCHITECTURE LIMITATION: CUSTOMER DELETIONS ARE PROHIBITED IN POS
// ================================================================================================

#[test]
fn test_03_customer_deletion_architecture_limitation() {
    let ctx = setup_test_context("del1");

    let cust = create_customer_for_sale_inner(
        &ctx.db,
        &ctx.session,
        CreateCustomerForSaleRequest {
            name: "Permanent Customer".to_string(),
            phone: Some("+919833344455".to_string()),
        },
    )
    .expect("Create customer");

    // The retail application intentionally provides no `delete_customer` command
    // to preserve ledger, receipts, orders, and sales foreign keys.
    // However, the outbox record_customer_mutation safely handles a Delete operation if invoked:
    ctx.db
        .with_connection(|conn| {
            // Delete record manually to test handler tombstone generation
            conn.execute("DELETE FROM customers WHERE id = ?1", params![cust.id])?;
            OutboxRepository::record_customer_mutation(conn, &cust.id, SyncOperation::Delete)
                .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;
            Ok(())
        })
        .expect("Tombstone recording");

    let entries = ctx
        .db
        .with_connection(|conn| {
            let res = OutboxRepository::get_pending_outbox_events(conn, &ctx.merchant_account.id, 10)
                .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;
            Ok(res)
        })
        .expect("Pending outbox");

    assert_eq!(entries.len(), 2);
    assert_eq!(entries[1].operation, SyncOperation::Delete);
    assert_eq!(entries[1].entity_id, cust.id);
}

// ================================================================================================
// 4. CUSTOMER CREDIT-BALANCE CHANGES ARE SYNCHRONIZED ACROSS SALES, PAYMENTS & RETURNS
// ================================================================================================

#[test]
fn test_04_credit_balance_lifecycle_synchronization() {
    let ctx = setup_test_context("lifecycle1");

    // 1. Create customer
    let cust = create_customer_for_sale_inner(
        &ctx.db,
        &ctx.session,
        CreateCustomerForSaleRequest {
            name: "Anil Kapoor".to_string(),
            phone: Some("+919844455566".to_string()),
        },
    )
    .expect("Create customer");

    // 2. Initial Credit Sale: ₹120.00 (12,000 cents)
    let prep = prepare_sale_inner(
        &ctx.db,
        &ctx.session,
        &ctx.sale_cache,
        PrepareSaleIpcInput {
            customer_id: Some(cust.id.clone()),
            items: vec![SaleItemIpcInput {
                product_id: "prod_rice".to_string(),
                quantity: 1000,
            }],
            settlement_mode: "CREDIT".to_string(),
            payment_method: None,
        },
    )
    .expect("Prepare sale");
    confirm_sale_inner(
        &ctx.db,
        &ctx.session,
        &ctx.sale_cache,
        ConfirmSaleIpcInput {
            preparation_token: prep.preparation_token,
        },
    )
    .expect("Confirm sale");

    // 3. Customer Payment: Repay ₹50.00 (5,000 cents)
    let payment_req = RecordCustomerPaymentRequest {
        payment_id: "pmt_test_01".to_string(),
        customer_id: cust.id.clone(),
        amount_cents: 5000,
        payment_method: "CASH".to_string(),
        user_id: "usr_admin_1".to_string(),
        notes: Some("Partial repayment".to_string()),
    };
    let admin_identity = ctx.session.get_identity().unwrap();

    ctx.db
        .with_connection(|conn| {
            let prepared = BusinessEngine::prepare_customer_payment(conn, &admin_identity, payment_req)?;
            let confirmed = prepared.confirm(&admin_identity);
            TransactionEngine::execute_customer_payment(conn, confirmed)?;
            Ok(())
        })
        .expect("Payment execution");

    // Customer balance should now be 7,000 cents
    let balance_after_payment: i64 = ctx
        .db
        .with_connection(|conn| {
            let b = conn.query_row(
                "SELECT current_credit_cents FROM customers WHERE id = ?1",
                params![cust.id],
                |r| r.get(0),
            )?;
            Ok(b)
        })
        .expect("Query balance");
    assert_eq!(balance_after_payment, 7000);

    // 4. Cash Sale (no credit): Customer balance should not change, no outbox event
    let prep_cash = prepare_sale_inner(
        &ctx.db,
        &ctx.session,
        &ctx.sale_cache,
        PrepareSaleIpcInput {
            customer_id: Some(cust.id.clone()),
            items: vec![SaleItemIpcInput {
                product_id: "prod_rice".to_string(),
                quantity: 1000,
            }],
            settlement_mode: "PAID".to_string(),
            payment_method: Some("CASH".to_string()),
        },
    )
    .expect("Prepare cash sale");
    confirm_sale_inner(
        &ctx.db,
        &ctx.session,
        &ctx.sale_cache,
        ConfirmSaleIpcInput {
            preparation_token: prep_cash.preparation_token,
        },
    )
    .expect("Confirm cash sale");

    // Balance remains 7,000
    let balance_after_cash: i64 = ctx
        .db
        .with_connection(|conn| {
            let b = conn.query_row(
                "SELECT current_credit_cents FROM customers WHERE id = ?1",
                params![cust.id],
                |r| r.get(0),
            )?;
            Ok(b)
        })
        .expect("Query balance");
    assert_eq!(balance_after_cash, 7000);

    // 5. Verify Outbox events: exactly 3 events (1 Create + 1 Update for credit sale + 1 Update for payment)
    // The cash sale did NOT generate an extraneous customer update event.
    let entries = ctx
        .db
        .with_connection(|conn| {
            let res = OutboxRepository::get_pending_outbox_events(conn, &ctx.merchant_account.id, 10)
                .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;
            Ok(res)
        })
        .expect("Pending outbox");

    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].operation, SyncOperation::Create);
    assert_eq!(entries[1].operation, SyncOperation::Update);
    assert_eq!(entries[2].operation, SyncOperation::Update);

    let payment_outbox_payload: CustomerSyncPayload =
        serde_json::from_str(&entries[2].payload).expect("Parse payment payload");
    assert_eq!(payment_outbox_payload.current_credit_cents, 7000);
    assert_eq!(payment_outbox_payload.version, 3);
}

// ================================================================================================
// 5. ATOMIC ROLLBACK: CUSTOMER MUTATION AND OUTBOX INSERTION FAIL TOGETHER
// ================================================================================================

#[test]
fn test_05_atomic_rollback_on_failure() {
    let ctx = setup_test_context("atomic_rb");

    // 1. Create initial customer with phone
    create_customer_for_sale_inner(
        &ctx.db,
        &ctx.session,
        CreateCustomerForSaleRequest {
            name: "Initial Customer".to_string(),
            phone: Some("+919855566677".to_string()),
        },
    )
    .expect("Initial customer");

    let initial_outbox_count: i64 = ctx
        .db
        .with_connection(|conn| {
            let cnt = conn.query_row("SELECT COUNT(*) FROM sync_outbox", [], |r| r.get(0))?;
            Ok(cnt)
        })
        .expect("Outbox count");
    assert_eq!(initial_outbox_count, 1);

    // 2. Attempt to create customer with DUPLICATE phone (violates customers_phone_unique)
    let duplicate_res = create_customer_for_sale_inner(
        &ctx.db,
        &ctx.session,
        CreateCustomerForSaleRequest {
            name: "Duplicate Phone Customer".to_string(),
            phone: Some("+919855566677".to_string()),
        },
    );

    assert!(duplicate_res.is_err(), "Duplicate phone must be rejected");

    // 3. Verify total outbox count remained exactly 1 (no orphaned event persisted)
    let outbox_count_after: i64 = ctx
        .db
        .with_connection(|conn| {
            let cnt = conn.query_row("SELECT COUNT(*) FROM sync_outbox", [], |r| r.get(0))?;
            Ok(cnt)
        })
        .expect("Outbox count");
    assert_eq!(outbox_count_after, 1);

    // 4. Verify customer table has only 1 customer
    let cust_count: i64 = ctx
        .db
        .with_connection(|conn| {
            let cnt = conn.query_row("SELECT COUNT(*) FROM customers", [], |r| r.get(0))?;
            Ok(cnt)
        })
        .expect("Cust count");
    assert_eq!(cust_count, 1);
}

// ================================================================================================
// 6. OFFLINE-FIRST: LOCAL CUSTOMER OPERATIONS REMAIN FUNCTIONAL WITHOUT CLOUD
// ================================================================================================

#[test]
fn test_06_offline_operations_remain_functional() {
    let ctx = setup_test_context("offline1");

    // Create worker offline and stop it
    let worker = SyncWorker::new();
    worker.set_online(false);
    assert_eq!(worker.get_health_status(), WorkerHealthStatus::Offline);

    // Create customer and execute credit sale while completely disconnected
    let cust = create_customer_for_sale_inner(
        &ctx.db,
        &ctx.session,
        CreateCustomerForSaleRequest {
            name: "Offline Shopper".to_string(),
            phone: Some("+919866677788".to_string()),
        },
    )
    .expect("Offline customer creation succeeded");

    let prep = prepare_sale_inner(
        &ctx.db,
        &ctx.session,
        &ctx.sale_cache,
        PrepareSaleIpcInput {
            customer_id: Some(cust.id.clone()),
            items: vec![SaleItemIpcInput {
                product_id: "prod_rice".to_string(),
                quantity: 2000,
            }],
            settlement_mode: "CREDIT".to_string(),
            payment_method: None,
        },
    )
    .expect("Offline prepare sale");
    confirm_sale_inner(
        &ctx.db,
        &ctx.session,
        &ctx.sale_cache,
        ConfirmSaleIpcInput {
            preparation_token: prep.preparation_token,
        },
    )
    .expect("Offline confirm sale");

    // Verify operational SQLite data is 100% authoritative
    let credit: i64 = ctx
        .db
        .with_connection(|conn| {
            let cr = conn.query_row(
                "SELECT current_credit_cents FROM customers WHERE id = ?1",
                params![cust.id],
                |r| r.get(0),
            )?;
            Ok(cr)
        })
        .expect("Query credit");
    assert_eq!(credit, 24000);

    // Verify events remain safely in PENDING status in outbox
    let pending_count: i64 = ctx
        .db
        .with_connection(|conn| {
            let cnt = conn.query_row(
                "SELECT COUNT(*) FROM sync_outbox WHERE status = 'PENDING'",
                [],
                |r| r.get(0),
            )?;
            Ok(cnt)
        })
        .expect("Pending outbox count");
    assert_eq!(pending_count, 2);
}

// ================================================================================================
// 7. PENDING EVENTS SURVIVE CLOUD UNAVAILABILITY & RESUME ON RESTORATION
// ================================================================================================

#[test]
fn test_07_pending_events_survive_and_resume_on_reconnect() {
    let ctx = setup_test_context("survive1");

    // Queue 2 events offline
    let cust = create_customer_for_sale_inner(
        &ctx.db,
        &ctx.session,
        CreateCustomerForSaleRequest {
            name: "Pending Sync Customer".to_string(),
            phone: Some("+919877788899".to_string()),
        },
    )
    .expect("Create customer");

    let prep = prepare_sale_inner(
        &ctx.db,
        &ctx.session,
        &ctx.sale_cache,
        PrepareSaleIpcInput {
            customer_id: Some(cust.id.clone()),
            items: vec![SaleItemIpcInput {
                product_id: "prod_rice".to_string(),
                quantity: 1000,
            }],
            settlement_mode: "CREDIT".to_string(),
            payment_method: None,
        },
    )
    .expect("Prepare sale");
    confirm_sale_inner(
        &ctx.db,
        &ctx.session,
        &ctx.sale_cache,
        ConfirmSaleIpcInput {
            preparation_token: prep.preparation_token,
        },
    )
    .expect("Confirm sale");

    // Initialize worker and connect with valid token
    let worker = SyncWorker::new();
    worker.set_token(Some(ctx.auth_token.clone()));
    worker.set_online(true);
    worker.start().expect("Start worker");

    // Tick worker: should push both pending events and acknowledge them
    let tick_result = ctx
        .db
        .with_connection(|conn| {
            let res = worker.tick_with_conn(conn, None)
                .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;
            Ok(res)
        })
        .expect("Worker tick");

    assert_eq!(tick_result.pushed_count, 2);
    assert_eq!(tick_result.conflicts_count, 0);

    // Verify outbox entries are now ACKNOWLEDGED
    let pending_remaining: i64 = ctx
        .db
        .with_connection(|conn| {
            let cnt = conn.query_row(
                "SELECT COUNT(*) FROM sync_outbox WHERE status = 'PENDING'",
                [],
                |r| r.get(0),
            )?;
            Ok(cnt)
        })
        .expect("Pending check");
    assert_eq!(pending_remaining, 0);

    let ack_count: i64 = ctx
        .db
        .with_connection(|conn| {
            let cnt = conn.query_row(
                "SELECT COUNT(*) FROM sync_outbox WHERE status = 'ACKNOWLEDGED'",
                [],
                |r| r.get(0),
            )?;
            Ok(cnt)
        })
        .expect("Ack check");
    assert_eq!(ack_count, 2);
}

// ================================================================================================
// 8. AUTHENTICATION FAILURE DOES NOT BLOCK LOCAL CUSTOMER OPERATIONS
// ================================================================================================

#[test]
fn test_08_auth_failure_does_not_block_local_operations() {
    let ctx = setup_test_context("auth_fail");

    // Expire the session in cloud database to simulate legitimate session timeout
    ctx.db
        .with_connection(|conn| {
            conn.execute("UPDATE cloud_sessions SET expires_at = '2020-01-01T00:00:00Z'", [])?;
            Ok(())
        })
        .expect("Expire cloud session");

    let worker = SyncWorker::new();
    worker.set_token(Some(ctx.auth_token.clone()));
    worker.set_online(true);
    worker.start().expect("Start worker");

    // Worker tick fails with AuthRequired
    let _ = ctx.db.with_connection(|conn| {
        let _ = worker.tick_with_conn(conn, None);
        Ok(())
    });
    assert_eq!(worker.get_health_status(), WorkerHealthStatus::AuthRequired);

    // Local operations MUST continue unhindered
    let cust = create_customer_for_sale_inner(
        &ctx.db,
        &ctx.session,
        CreateCustomerForSaleRequest {
            name: "Unblocked Merchant Customer".to_string(),
            phone: Some("+919888899900".to_string()),
        },
    )
    .expect("Local operation must succeed even when cloud auth is required");

    let exists: bool = ctx
        .db
        .with_connection(|conn| {
            let ex = conn.query_row(
                "SELECT COUNT(*) FROM customers WHERE id = ?1",
                params![cust.id],
                |r| r.get::<_, i64>(0).map(|c| c > 0),
            )?;
            Ok(ex)
        })
        .expect("Query customer");
    assert!(exists);
}

// ================================================================================================
// 9. END-TO-END PUSH, PULL, AND MATERIALIZATION ACROSS TWO DEVICES
// ================================================================================================

#[test]
fn test_09_end_to_end_two_device_customer_sync() {
    let ctx = setup_test_context("twodev");

    // 1. Device 1 creates customer and credit sale at POS
    let cust = create_customer_for_sale_inner(
        &ctx.db,
        &ctx.session,
        CreateCustomerForSaleRequest {
            name: "Shared Global Customer".to_string(),
            phone: Some("+919899900011".to_string()),
        },
    )
    .expect("Create customer dev1");

    let prep = prepare_sale_inner(
        &ctx.db,
        &ctx.session,
        &ctx.sale_cache,
        PrepareSaleIpcInput {
            customer_id: Some(cust.id.clone()),
            items: vec![SaleItemIpcInput {
                product_id: "prod_rice".to_string(),
                quantity: 1000,
            }],
            settlement_mode: "CREDIT".to_string(),
            payment_method: None,
        },
    )
    .expect("Prepare sale dev1");
    confirm_sale_inner(
        &ctx.db,
        &ctx.session,
        &ctx.sale_cache,
        ConfirmSaleIpcInput {
            preparation_token: prep.preparation_token,
        },
    )
    .expect("Confirm sale dev1");

    // 2. Device 1 Sync Worker pushes events to Cloud
    let worker1 = SyncWorker::new();
    worker1.set_token(Some(ctx.auth_token.clone()));
    worker1.set_online(true);
    worker1.start().expect("Start worker");

    let tick1 = ctx
        .db
        .with_connection(|conn| {
            let res = worker1.tick_with_conn(conn, None)
                .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;
            Ok(res)
        })
        .expect("Worker 1 tick");
    assert_eq!(tick1.pushed_count, 2);

    // 3. Verify Cloud Materialized state in cloud_customers
    let cloud_cust: (String, i64, i64) = ctx
        .db
        .with_connection(|conn| {
            let res = conn.query_row(
                "SELECT name, current_credit_cents, version FROM cloud_customers WHERE id = ?1",
                params![cust.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            Ok(res)
        })
        .expect("Query cloud_customers");

    assert_eq!(cloud_cust.0, "Shared Global Customer");
    assert_eq!(cloud_cust.1, 12000);
    assert_eq!(cloud_cust.2, 3);

    // 4. Device 2: Register on cloud and pull events
    let (dev2, pull_resp) = ctx
        .db
        .with_connection(|cloud_conn| {
            let dev2 = ctx.cloud_service.create_device(
                cloud_conn,
                "cdev_term_2",
                &ctx.merchant_account.id,
                CloudDeviceType::Desktop,
                "Counter POS 2",
                CloudDeviceStatus::Active,
            ).map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;

            let dev2_session = ctx.cloud_service.create_test_session(
                cloud_conn,
                &ctx.merchant_account.id,
                "cbiz_twodev",
                "cbu_twodev",
                &dev2.id,
                CloudUserRole::Owner,
            ).map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;

            let dev2_ctx = ctx.cloud_service.validate_session(cloud_conn, &dev2_session.token)
                .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;

            // Device 2 pulls events from cloud
            let pull_resp = ctx.sync_service.process_pull(
                cloud_conn,
                &dev2_ctx,
                0,
                Some(10),
            ).map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;

            Ok((dev2, pull_resp))
        })
        .expect("Device 2 cloud pull");

    assert_eq!(pull_resp.events.len(), 2);

    // 5. Device 2 Local Database: Apply pulled cloud events into local operational store
    let dev2_db = DatabaseManager::open_in_memory().expect("Open Dev2 DB");
    dev2_db
        .with_connection(|dev2_conn| {
            run_sync_migrations(dev2_conn)
                .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;

            // Apply pulled events into Device 2's operational customers table
            let applied = ctx.sync_service.apply_pulled_events_locally(dev2_conn, &pull_resp.events, &dev2.id)
                .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;
            assert_eq!(applied, 2);

            // Verify Device 2 now has the customer with exact credit and name
            let dev2_cust: (String, String, i64) = dev2_conn.query_row(
                "SELECT name, phone, current_credit_cents FROM customers WHERE id = ?1",
                params![cust.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;

            assert_eq!(dev2_cust.0, "Shared Global Customer");
            assert_eq!(dev2_cust.1, "+919899900011");
            assert_eq!(dev2_cust.2, 12000);

            Ok(())
        })
        .expect("Device 2 materialization");
}

// ================================================================================================
// 10. REPEATED SYNCHRONIZATION DOES NOT CREATE DUPLICATE CLOUD EVENTS
// ================================================================================================

#[test]
fn test_10_repeated_synchronization_idempotency() {
    let ctx = setup_test_context("idemp_repeat");

    create_customer_for_sale_inner(
        &ctx.db,
        &ctx.session,
        CreateCustomerForSaleRequest {
            name: "Idempotent Customer".to_string(),
            phone: Some("+919800011122".to_string()),
        },
    )
    .expect("Create customer");

    let worker = SyncWorker::new();
    worker.set_token(Some(ctx.auth_token.clone()));
    worker.set_online(true);
    worker.start().expect("Start worker");

    // First push: 1 event pushed
    let tick1 = ctx
        .db
        .with_connection(|conn| {
            let res = worker.tick_with_conn(conn, None)
                .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;
            Ok(res)
        })
        .expect("Tick 1");
    assert_eq!(tick1.pushed_count, 1);

    // Manually reset outbox event back to PENDING to simulate client resend/network race
    ctx.db
        .with_connection(|conn| {
            conn.execute("UPDATE sync_outbox SET status = 'PENDING'", [])?;
            Ok(())
        })
        .expect("Reset to pending");

    // Second push: Cloud must identify duplicate event and not insert duplicate cloud_sync_events
    let tick2 = ctx
        .db
        .with_connection(|conn| {
            let res = worker.tick_with_conn(conn, None)
                .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;
            Ok(res)
        })
        .expect("Tick 2");
    assert_eq!(tick2.pushed_count, 0);
    assert_eq!(tick2.duplicate_count, 1);

    // Verify cloud has exactly 1 event and 1 customer
    let (cloud_event_count, cloud_cust_count): (i64, i64) = ctx
        .db
        .with_connection(|conn| {
            let ev: i64 = conn.query_row(
                "SELECT COUNT(*) FROM cloud_sync_events WHERE merchant_account_id = ?1",
                params![ctx.merchant_account.id],
                |r| r.get(0),
            )?;
            let cu: i64 = conn.query_row(
                "SELECT COUNT(*) FROM cloud_customers WHERE merchant_account_id = ?1",
                params![ctx.merchant_account.id],
                |r| r.get(0),
            )?;
            Ok((ev, cu))
        })
        .expect("Query cloud counts");

    assert_eq!(cloud_event_count, 1);
    assert_eq!(cloud_cust_count, 1);
}
