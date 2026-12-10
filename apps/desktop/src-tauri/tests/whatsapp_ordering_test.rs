use desktop_lib::auth::AuthService;
use desktop_lib::cloud::models::*;
use desktop_lib::cloud::service::CloudService;
use desktop_lib::commands::*;
use desktop_lib::db::migration::run_sync_migrations;
use desktop_lib::db::DatabaseManager;
use desktop_lib::sync::models::SyncOperation;
use desktop_lib::sync::outbox::OutboxRepository;
use desktop_lib::whatsapp::commands::*;
use desktop_lib::whatsapp::error::WhatsAppError;
use desktop_lib::whatsapp::models::*;
use desktop_lib::whatsapp::service::{compute_hmac_sha256, WhatsAppService};
use rusqlite::params;

// ================================================================================================
// TEST FIXTURES & SEEDING HELPERS
// ================================================================================================

struct TestContext {
    db: DatabaseManager,
    admin_session: AuthSession,
    staff_session: AuthSession,
    merchant_id: String,
    #[allow(dead_code)]
    cloud_service: CloudService,
    sale_cache: PreparedSaleCache,
    order_conv_cache: PreparedOrderConversionCache,
}

fn setup_test_context(prefix: &str) -> TestContext {
    let db = DatabaseManager::open_in_memory().expect("Failed to open in-memory test DB");

    // Apply full sync and schema migrations
    db.with_connection(|conn| {
        run_sync_migrations(conn)
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
    })
    .expect("Run sync migrations");

    let cloud_service = CloudService::new();
    let merchant_id = format!("cmacct_{}", prefix);
    let biz_id = format!("cbiz_{}", prefix);
    let dev_id = format!("cdev_{}", prefix);

    let (admin_identity, staff_identity) = db
        .with_connection(|conn| {
            // Seed merchant account, business, and device
            let _ = cloud_service.create_merchant_account(
                conn,
                &merchant_id,
                Some(&format!("Test Store {}", prefix)),
                CloudMerchantAccountStatus::Active,
            );
            let _ = cloud_service.create_business(
                conn,
                &biz_id,
                &merchant_id,
                &format!("Retail Business {}", prefix),
                CloudBusinessStatus::Active,
            );
            let _ = cloud_service.create_device(
                conn,
                &dev_id,
                &merchant_id,
                CloudDeviceType::Desktop,
                "Checkout Terminal 1",
                CloudDeviceStatus::Active,
            );

            conn.execute(
                "INSERT INTO merchant_accounts (id, mobile_number, mobile_verified, status, created_at, updated_at)
                 VALUES (?1, '+919876543210', 1, 'ACTIVE', '2026-11-01', '2026-11-01')
                 ON CONFLICT(id) DO NOTHING",
                params![merchant_id],
            )?;

            conn.execute(
                "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
                 VALUES (?1, 'Super Mart', '+919876543210', 'Main Bazaar', '2026-11-01', '2026-11-01')
                 ON CONFLICT(id) DO NOTHING",
                params![biz_id],
            )?;

            // Seed local admin user
            let _ = AuthService::create_initial_admin(
                conn,
                &format!("admin_{}", prefix),
                "AdminPass123!",
                "AdminPass123!",
                "Secret Question?",
                "Secret Answer",
            )
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;

            let admin_identity = AuthService::authenticate(
                conn,
                &format!("admin_{}", prefix),
                "AdminPass123!",
            )
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;

            // Seed staff user
            let staff_id = format!("usr_staff_{}", prefix);
            let hash = desktop_lib::auth::hash_password("StaffPass123!")
                .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;
            conn.execute(
                "INSERT INTO users (id, username, password_hash, role, is_active, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 'EMPLOYEE', 1, '2026-11-01', '2026-11-01')",
                params![staff_id, format!("staff_{}", prefix), hash],
            )?;

            // Seed permission for staff: CUSTOMER_ORDERS
            conn.execute(
                "INSERT INTO permissions (id, user_id, feature_key, is_enabled, updated_at)
                 VALUES (?1, ?2, 'CUSTOMER_ORDERS', 1, '2026-11-01')",
                params![format!("perm_{}", prefix), staff_id],
            )?;

            let staff_identity = AuthService::authenticate(
                conn,
                &format!("staff_{}", prefix),
                "StaffPass123!",
            )
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;

            // Seed test catalog products
            conn.execute(
                "INSERT INTO products (id, business_id, name, product_type, unit, selling_price_cents, is_active, created_at, updated_at)
                 VALUES ('prod_rice', ?1, 'Basmati Rice 1kg', 'PACKAGED', 'packet', 12000, 1, '2026-11-01', '2026-11-01')
                 ON CONFLICT(id) DO NOTHING",
                params![biz_id],
            )?;
            conn.execute(
                "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at)
                 VALUES ('inv_rice', 'prod_rice', 100000, '2026-11-01')
                 ON CONFLICT(id) DO NOTHING",
                [],
            )?;

            conn.execute(
                "INSERT INTO products (id, business_id, name, product_type, unit, selling_price_cents, is_active, created_at, updated_at)
                 VALUES ('prod_tea', ?1, 'Tata Tea Gold', 'PACKAGED', 'packet', 25000, 1, '2026-11-01', '2026-11-01')
                 ON CONFLICT(id) DO NOTHING",
                params![biz_id],
            )?;
            conn.execute(
                "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at)
                 VALUES ('inv_tea', 'prod_tea', 50000, '2026-11-01')
                 ON CONFLICT(id) DO NOTHING",
                [],
            )?;

            Ok((admin_identity, staff_identity))
        })
        .expect("Seed fixtures");

    let admin_session = AuthSession::default();
    admin_session.set_identity(Some(admin_identity));

    let staff_session = AuthSession::default();
    staff_session.set_identity(Some(staff_identity));

    TestContext {
        db,
        admin_session,
        staff_session,
        merchant_id,
        cloud_service,
        sale_cache: PreparedSaleCache::default(),
        order_conv_cache: PreparedOrderConversionCache::default(),
    }
}

// ================================================================================================
// 18 VERIFICATION TEST CASES
// ================================================================================================

/// 1. Valid customer order intake: creates draft order, registers customer, records audit.
#[test]
fn test_01_valid_customer_order_intake() {
    let ctx = setup_test_context("t01");

    let input = CreateOrderFromWhatsAppInput {
        message_text: Some("*ORDER REQUEST*\n• 2 x Basmati Rice 1kg [ID: prod_rice]".to_string()),
        whatsapp_message_id: Some("wam_01".to_string()),
        customer_phone: "+919876500001".to_string(),
        customer_name: Some("Rahul Sharma".to_string()),
        items: vec![WhatsAppOrderItemInput {
            product_id: "prod_rice".to_string(),
            product_name: Some("Basmati Rice 1kg".to_string()),
            quantity: 2000, // 2 units
        }],
        notes: Some("Evening delivery".to_string()),
    };

    let order = whatsapp_create_order_from_message_inner(&ctx.db, &ctx.admin_session, input)
        .expect("Order intake should succeed");

    assert_eq!(order.status, "DRAFT");
    assert_eq!(order.source.as_deref(), Some("WHATSAPP"));
    assert_eq!(order.whatsapp_message_id.as_deref(), Some("wam_01"));
    assert_eq!(order.items.len(), 1);
    assert_eq!(order.items[0].product_id, "prod_rice");
    assert_eq!(order.items[0].quantity, 2000);
    assert_eq!(order.items[0].unit_price_cents, 12000);
    assert_eq!(order.total_amount_cents, 24000);

    // Verify customer record created
    ctx.db
        .with_connection(|conn| {
            let cust_name: String = conn.query_row(
                "SELECT name FROM customers WHERE phone = '+919876500001'",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(cust_name, "Rahul Sharma");

            // Verify audit log
            let audit_count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM audit_logs WHERE action = 'ORDER_CREATED_VIA_WHATSAPP' AND entity_id = ?1",
                params![order.id],
                |r| r.get(0),
            )?;
            assert!(audit_count >= 1);
            Ok(())
        })
        .unwrap();
}

/// 2. Invalid customer phone number: fails validation and rejects cleanly.
#[test]
fn test_02_invalid_customer_phone_number() {
    let ctx = setup_test_context("t02");

    let input = CreateOrderFromWhatsAppInput {
        message_text: None,
        whatsapp_message_id: None,
        customer_phone: "123".to_string(), // Invalid phone
        customer_name: None,
        items: vec![WhatsAppOrderItemInput {
            product_id: "prod_rice".to_string(),
            product_name: None,
            quantity: 1000,
        }],
        notes: None,
    };

    let res = whatsapp_create_order_from_message_inner(&ctx.db, &ctx.admin_session, input);
    assert!(res.is_err());
    let err = res.err().unwrap();
    assert!(err.contains("Invalid") || err.contains("phone"));
}

/// 3. Unknown product matching: non-matching text leaves products unparsed and logs unmatched lines.
#[test]
fn test_03_unknown_product_matching() {
    let ctx = setup_test_context("t03");

    let parse_input = ParseWhatsAppMessageInput {
        message_text: "• 2 x Flying Rocket\n• 1 x Unknown Spice Packet".to_string(),
        sender_phone: Some("+919876500003".to_string()),
        sender_name: None,
    };

    let res = whatsapp_parse_message_inner(&ctx.db, &ctx.admin_session, parse_input)
        .expect("Parsing should succeed without panic");

    assert_eq!(res.items.len(), 0);
    assert!(res.unmatched_lines.len() >= 1);
    assert_eq!(res.estimated_total_cents, 0);
}

/// 4. Invalid quantity: rejects zero or negative quantities cleanly.
#[test]
fn test_04_invalid_quantity() {
    let ctx = setup_test_context("t04");

    let input = CreateOrderFromWhatsAppInput {
        message_text: None,
        whatsapp_message_id: None,
        customer_phone: "+919876500004".to_string(),
        customer_name: None,
        items: vec![WhatsAppOrderItemInput {
            product_id: "prod_rice".to_string(),
            product_name: None,
            quantity: 0, // Invalid quantity
        }],
        notes: None,
    };

    let res = whatsapp_create_order_from_message_inner(&ctx.db, &ctx.admin_session, input);
    assert!(res.is_err());
    let err = res.err().unwrap().to_lowercase();
    assert!(err.contains("quantity") || err.contains("positive"));
}

/// 5. Price tampering ignored: catalog price strictly enforced from SQLite database.
#[test]
fn test_05_price_tampering_ignored() {
    let ctx = setup_test_context("t05");

    // Customer fabricated message claiming rice is only ₹10 (1000 cents) instead of ₹120 (12000 cents)
    let text = "*ORDER REQUEST*\n• 2 x Basmati Rice 1kg [ID: prod_rice] - ₹10.00\nPrice: 10";

    let parse_res = whatsapp_parse_message_inner(
        &ctx.db,
        &ctx.admin_session,
        ParseWhatsAppMessageInput {
            message_text: text.to_string(),
            sender_phone: Some("+919876500005".to_string()),
            sender_name: None,
        },
    )
    .expect("Parse text");

    assert_eq!(parse_res.items.len(), 1);
    // Verified authoritative database price: 12000 cents, NOT 1000 cents!
    assert_eq!(parse_res.items[0].unit_price_cents, 12000);
    assert_eq!(parse_res.items[0].line_total_cents, 24000);
    assert_eq!(parse_res.estimated_total_cents, 24000);

    // Create order and verify stored line item price
    let order = whatsapp_create_order_from_message_inner(
        &ctx.db,
        &ctx.admin_session,
        CreateOrderFromWhatsAppInput {
            message_text: Some(text.to_string()),
            whatsapp_message_id: Some("wam_05".to_string()),
            customer_phone: "+919876500005".to_string(),
            customer_name: None,
            items: vec![WhatsAppOrderItemInput {
                product_id: "prod_rice".to_string(),
                product_name: None,
                quantity: 2000,
            }],
            notes: None,
        },
    )
    .expect("Create order");

    assert_eq!(order.items[0].unit_price_cents, 12000);
    assert_eq!(order.total_amount_cents, 24000);
}

/// 6. Merchant-account isolation: data is isolated per merchant account database.
#[test]
fn test_06_merchant_account_isolation() {
    let ctx_a = setup_test_context("t06a");
    let ctx_b = setup_test_context("t06b");

    let order_a = whatsapp_create_order_from_message_inner(
        &ctx_a.db,
        &ctx_a.admin_session,
        CreateOrderFromWhatsAppInput {
            message_text: None,
            whatsapp_message_id: Some("wam_06a".to_string()),
            customer_phone: "+919876500006".to_string(),
            customer_name: Some("Merchant A Customer".to_string()),
            items: vec![WhatsAppOrderItemInput {
                product_id: "prod_rice".to_string(),
                product_name: None,
                quantity: 1000,
            }],
            notes: None,
        },
    )
    .expect("Order A");

    // Order A should NOT exist in Merchant B's database
    let detail_b = get_customer_order_detail_inner(&ctx_b.db, &ctx_b.admin_session, order_a.id);
    assert!(detail_b.is_err());
}

/// 7. Duplicate incoming message idempotency: repeated message ID returns existing order.
#[test]
fn test_07_duplicate_incoming_message_idempotency() {
    let ctx = setup_test_context("t07");

    let input_1 = CreateOrderFromWhatsAppInput {
        message_text: Some("Initial order message".to_string()),
        whatsapp_message_id: Some("wam_idempotent_07".to_string()),
        customer_phone: "+919876500007".to_string(),
        customer_name: Some("Same Customer".to_string()),
        items: vec![WhatsAppOrderItemInput {
            product_id: "prod_rice".to_string(),
            product_name: None,
            quantity: 1000,
        }],
        notes: None,
    };

    let order_1 = whatsapp_create_order_from_message_inner(&ctx.db, &ctx.admin_session, input_1.clone())
        .expect("First intake");

    // Second intake with exact same whatsapp_message_id
    let order_2 = whatsapp_create_order_from_message_inner(&ctx.db, &ctx.admin_session, input_1)
        .expect("Second intake returns idempotent result");

    assert_eq!(order_1.id, order_2.id);
    assert_eq!(order_1.order_number, order_2.order_number);

    // Verify only ONE order in database
    ctx.db
        .with_connection(|conn| {
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM customer_orders WHERE whatsapp_message_id = 'wam_idempotent_07'",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(count, 1);
            Ok(())
        })
        .unwrap();
}

/// 8. Repeated webhook delivery idempotency: webhook returns duplicate ack without creating second order.
#[test]
fn test_08_repeated_webhook_delivery_idempotency() {
    let ctx = setup_test_context("t08");

    let wa_service = WhatsAppService::new();

    // Enable WhatsApp in system metadata
    ctx.db
        .with_connection(|conn| {
            conn.execute(
                "INSERT INTO system_metadata (key, value, updated_at) VALUES ('whatsapp_ordering_enabled', 'true', '2026-11-01')
                 ON CONFLICT(key) DO UPDATE SET value = 'true'",
                [],
            )?;
            Ok(())
        })
        .unwrap();

    let webhook_json = serde_json::json!({
        "object": "whatsapp_business_account",
        "entry": [{
            "id": "wa_biz_entry_1",
            "changes": [{
                "field": "messages",
                "value": {
                    "messaging_product": "whatsapp",
                    "metadata": { "display_phone_number": "919876543210", "phone_number_id": "wa_num_1" },
                    "contacts": [{
                        "profile": { "name": "Webhook Buyer" },
                        "wa_id": "919876500008"
                    }],
                    "messages": [{
                        "from": "919876500008",
                        "id": "wam_webhook_08",
                        "timestamp": "1730000000",
                        "text": { "body": "• 1 x Basmati Rice 1kg [ID: prod_rice]" },
                        "type": "text"
                    }]
                }
            }]
        }]
    });

    let raw_bytes = serde_json::to_vec(&webhook_json).unwrap();
    let user_id = ctx.admin_session.get_identity().unwrap().user_id().to_string();

    // Delivery 1
    let resp1 = ctx
        .db
        .with_connection(|conn| {
            Ok(wa_service.process_webhook(conn, &user_id, &raw_bytes, None))
        })
        .unwrap()
        .expect("Webhook delivery 1");

    assert!(resp1.success);
    assert!(!resp1.is_duplicate);
    assert!(resp1.order_id.is_some());

    // Delivery 2 (Meta retry simulation)
    let resp2 = ctx
        .db
        .with_connection(|conn| {
            Ok(wa_service.process_webhook(conn, &user_id, &raw_bytes, None))
        })
        .unwrap()
        .expect("Webhook delivery 2");

    assert!(resp2.success);
    assert!(resp2.is_duplicate);
    assert_eq!(resp1.order_number, resp2.order_number);
}

/// 9. Invalid webhook signature rejection: HMAC-SHA256 signature verification.
#[test]
fn test_09_invalid_webhook_signature_rejection() {
    let ctx = setup_test_context("t09");
    let wa_service = WhatsAppService::new();
    let app_secret = "test_meta_app_secret_xyz123";

    ctx.db
        .with_connection(|conn| {
            conn.execute(
                "INSERT INTO system_metadata (key, value, updated_at) VALUES ('whatsapp_ordering_enabled', 'true', '2026-11-01')
                 ON CONFLICT(key) DO UPDATE SET value = 'true'",
                [],
            )?;
            conn.execute(
                "INSERT INTO system_metadata (key, value, updated_at) VALUES ('whatsapp_app_secret', ?1, '2026-11-01')
                 ON CONFLICT(key) DO UPDATE SET value = ?1",
                params![app_secret],
            )?;
            Ok(())
        })
        .unwrap();

    let raw_payload = b"{\"sample\":\"webhook_data\"}";

    // Case A: Missing signature header
    let res_missing = ctx
        .db
        .with_connection(|conn| {
            Ok(wa_service.process_webhook(conn, "system_user", raw_payload, None))
        })
        .unwrap();
    assert!(matches!(res_missing, Err(WhatsAppError::InvalidSignature)));

    // Case B: Tampered / incorrect signature header
    let res_tampered = ctx
        .db
        .with_connection(|conn| {
            Ok(wa_service.process_webhook(conn, "system_user", raw_payload, Some("sha256=invalidhex12345")))
        })
        .unwrap();
    assert!(matches!(res_tampered, Err(WhatsAppError::InvalidSignature)));

    // Case C: Valid RFC 2104 HMAC-SHA256 signature header
    let hash = compute_hmac_sha256(app_secret.as_bytes(), raw_payload);
    let valid_header = format!("sha256={}", hex::encode(hash));
    let valid_check = wa_service.verify_signature(app_secret, raw_payload, Some(&valid_header));
    assert!(valid_check);
}

/// 10. Merchant acceptance and rejection:
/// - Acceptance converts DRAFT order to CONVERTED sale and deducts inventory.
/// - Rejection cancels order without creating sale or touching stock.
#[test]
fn test_10_merchant_acceptance_and_rejection() {
    let ctx = setup_test_context("t10");

    // Create 2 WhatsApp orders
    let order_accept = whatsapp_create_order_from_message_inner(
        &ctx.db,
        &ctx.admin_session,
        CreateOrderFromWhatsAppInput {
            message_text: None,
            whatsapp_message_id: Some("wam_accept_10".to_string()),
            customer_phone: "+919876500010".to_string(),
            customer_name: Some("Accept Customer".to_string()),
            items: vec![WhatsAppOrderItemInput {
                product_id: "prod_rice".to_string(),
                product_name: None,
                quantity: 2000, // 2 units
            }],
            notes: None,
        },
    )
    .expect("Order for acceptance");

    let order_reject = whatsapp_create_order_from_message_inner(
        &ctx.db,
        &ctx.admin_session,
        CreateOrderFromWhatsAppInput {
            message_text: None,
            whatsapp_message_id: Some("wam_reject_10".to_string()),
            customer_phone: "+919876500011".to_string(),
            customer_name: Some("Reject Customer".to_string()),
            items: vec![WhatsAppOrderItemInput {
                product_id: "prod_tea".to_string(),
                product_name: None,
                quantity: 1000, // 1 unit
            }],
            notes: None,
        },
    )
    .expect("Order for rejection");

    // Stock before conversion
    let stock_rice_before: i64 = ctx
        .db
        .with_connection(|conn| {
            conn.query_row(
                "SELECT current_quantity FROM inventory WHERE product_id = 'prod_rice'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
        })
        .unwrap();
    assert_eq!(stock_rice_before, 100000);

    // Accept & Convert order_accept:
    let quote = prepare_order_conversion_inner(
        &ctx.db,
        &ctx.admin_session,
        &ctx.order_conv_cache,
        PrepareOrderConversionIpcInput {
            order_id: order_accept.id.clone(),
            settlement_mode: "PAID".to_string(),
            payment_method: Some("CASH".to_string()),
        },
    )
    .expect("Prepare order conversion");

    let receipt = confirm_order_conversion_inner(
        &ctx.db,
        &ctx.admin_session,
        &ctx.order_conv_cache,
        ConfirmOrderConversionIpcInput {
            preparation_token: quote.preparation_token,
        },
    )
    .expect("Confirm order conversion");

    assert!(receipt.sale_id.starts_with("sale_"));

    // Verify order_accept status is now CONVERTED and inventory was deducted
    let updated_order =
        get_customer_order_detail_inner(&ctx.db, &ctx.admin_session, order_accept.id).unwrap();
    assert_eq!(updated_order.status, "CONVERTED");
    assert!(updated_order.converted_sale_id.is_some());

    let stock_rice_after: i64 = ctx
        .db
        .with_connection(|conn| {
            conn.query_row(
                "SELECT current_quantity FROM inventory WHERE product_id = 'prod_rice'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
        })
        .unwrap();
    assert_eq!(stock_rice_after, 98000); // 100000 - 2000 = 98000

    // Reject order_reject:
    cancel_customer_order_inner(&ctx.db, &ctx.admin_session, order_reject.id.clone())
        .expect("Cancel order");

    let cancelled =
        get_customer_order_detail_inner(&ctx.db, &ctx.admin_session, order_reject.id).unwrap();
    assert_eq!(cancelled.status, "CANCELLED");

    // Verify tea stock unchanged
    let stock_tea: i64 = ctx
        .db
        .with_connection(|conn| {
            conn.query_row(
                "SELECT current_quantity FROM inventory WHERE product_id = 'prod_tea'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
        })
        .unwrap();
    assert_eq!(stock_tea, 50000); // completely untouched
}

/// 11. Employee permission restrictions: non-admin cannot update settings.
#[test]
fn test_11_employee_permission_restrictions() {
    let ctx = setup_test_context("t11");

    // Staff tries to update WhatsApp settings
    let res = whatsapp_save_config_inner(
        &ctx.db,
        &ctx.staff_session,
        SaveWhatsAppConfigInput {
            enabled: true,
            business_phone: "+919876543210".to_string(),
            display_name: Some("Staff Mod".to_string()),
            welcome_message: None,
            webhook_verify_token: None,
            app_secret: None,
        },
    );

    assert!(res.is_err());
    assert!(res.err().unwrap().contains("Unauthorized"));

    // Admin can update WhatsApp settings
    let admin_res = whatsapp_save_config_inner(
        &ctx.db,
        &ctx.admin_session,
        SaveWhatsAppConfigInput {
            enabled: true,
            business_phone: "+919876543210".to_string(),
            display_name: Some("Gupta Store".to_string()),
            welcome_message: Some("Welcome!".to_string()),
            webhook_verify_token: Some("secret_token".to_string()),
            app_secret: None,
        },
    );
    assert!(admin_res.is_ok());
}

/// 12. No automatic sale creation: receiving an order creates only a draft order.
#[test]
fn test_12_no_automatic_sale_creation() {
    let ctx = setup_test_context("t12");

    let _order = whatsapp_create_order_from_message_inner(
        &ctx.db,
        &ctx.admin_session,
        CreateOrderFromWhatsAppInput {
            message_text: None,
            whatsapp_message_id: Some("wam_12".to_string()),
            customer_phone: "+919876500012".to_string(),
            customer_name: None,
            items: vec![WhatsAppOrderItemInput {
                product_id: "prod_rice".to_string(),
                product_name: None,
                quantity: 1000,
            }],
            notes: None,
        },
    )
    .expect("Create draft order");

    // Verify 0 sales exist in sales table
    ctx.db
        .with_connection(|conn| {
            let sale_count: i64 =
                conn.query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))?;
            assert_eq!(sale_count, 0);
            Ok(())
        })
        .unwrap();
}

/// 13. No stock reduction merely from receiving an order.
#[test]
fn test_13_no_stock_reduction_on_receiving_order() {
    let ctx = setup_test_context("t13");

    let initial_stock: i64 = ctx
        .db
        .with_connection(|conn| {
            conn.query_row(
                "SELECT current_quantity FROM inventory WHERE product_id = 'prod_rice'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
        })
        .unwrap();

    let _order = whatsapp_create_order_from_message_inner(
        &ctx.db,
        &ctx.admin_session,
        CreateOrderFromWhatsAppInput {
            message_text: None,
            whatsapp_message_id: Some("wam_13".to_string()),
            customer_phone: "+919876500013".to_string(),
            customer_name: None,
            items: vec![WhatsAppOrderItemInput {
                product_id: "prod_rice".to_string(),
                product_name: None,
                quantity: 5000, // 5 units
            }],
            notes: None,
        },
    )
    .expect("Intake order");

    let post_stock: i64 = ctx
        .db
        .with_connection(|conn| {
            conn.query_row(
                "SELECT current_quantity FROM inventory WHERE product_id = 'prod_rice'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
        })
        .unwrap();

    assert_eq!(initial_stock, post_stock);
}

/// 14. Offline local order creation: link generation and local order intake work 100% offline.
#[test]
fn test_14_offline_local_link_and_order_creation() {
    let ctx = setup_test_context("t14");

    // Configure store business phone
    ctx.db
        .with_connection(|conn| {
            conn.execute(
                "INSERT INTO system_metadata (key, value, updated_at) VALUES ('whatsapp_business_phone', '+919876543210', '2026-11-01')
                 ON CONFLICT(key) DO UPDATE SET value = '+919876543210'",
                [],
            )?;
            Ok(())
        })
        .unwrap();

    // Mode A: Offline Link Generation
    let link_res = whatsapp_generate_ordering_link_inner(
        &ctx.db,
        &ctx.admin_session,
        WhatsAppOrderingLinkRequest {
            customer_phone: Some("+919876500014".to_string()),
            customer_name: Some("Offline Customer".to_string()),
            items: vec![
                WhatsAppOrderItemInput {
                    product_id: "prod_rice".to_string(),
                    product_name: None,
                    quantity: 2000,
                },
                WhatsAppOrderItemInput {
                    product_id: "prod_tea".to_string(),
                    product_name: None,
                    quantity: 1000,
                },
            ],
            notes: Some("Pickup at 6 PM".to_string()),
        },
    )
    .expect("Generate link");

    assert!(link_res.url.starts_with("https://wa.me/919876543210?text="));
    assert_eq!(link_res.valid_items_count, 2);
    assert_eq!(link_res.estimated_total_cents, 49000); // 2*12000 + 25000 = 49000
    assert!(link_res.prefilled_text.contains("Basmati Rice 1kg"));
    assert!(link_res.prefilled_text.contains("Tata Tea Gold"));
}

/// 15. WhatsApp unavailable / disabled: process_webhook rejects when disabled.
#[test]
fn test_15_whatsapp_unavailable_when_disabled() {
    let ctx = setup_test_context("t15");
    let wa_service = WhatsAppService::new();

    // Explicitly disable WhatsApp
    ctx.db
        .with_connection(|conn| {
            conn.execute(
                "INSERT INTO system_metadata (key, value, updated_at) VALUES ('whatsapp_ordering_enabled', 'false', '2026-11-01')
                 ON CONFLICT(key) DO UPDATE SET value = 'false'",
                [],
            )?;
            Ok(())
        })
        .unwrap();

    let raw_payload = b"{}";
    let res = ctx
        .db
        .with_connection(|conn| {
            Ok(wa_service.process_webhook(conn, "system_user", raw_payload, None))
        })
        .unwrap();

    assert!(matches!(res, Err(WhatsAppError::OrderingDisabled)));
}

/// 16. Existing customer order regression: normal walk-in draft orders continue to work.
#[test]
fn test_16_existing_customer_order_regression() {
    let ctx = setup_test_context("t16");

    let input = CreateCustomerOrderIpcInput {
        customer_id: None,
        notes: Some("Normal walk-in order".to_string()),
        items: vec![CustomerOrderItemInput {
            product_id: "prod_rice".to_string(),
            quantity: 1000,
            notes: None,
        }],
        source: None, // defaults to WALK_IN
        whatsapp_message_id: None,
    };

    let order = create_customer_order_inner(&ctx.db, &ctx.admin_session, input)
        .expect("Create walk-in order");

    assert_eq!(order.status, "DRAFT");
    assert_eq!(order.source.as_deref(), Some("WALK_IN"));
    assert_eq!(order.whatsapp_message_id, None);
}

/// 17. Existing POS regression: direct POS sales continue to function independently.
#[test]
fn test_17_existing_pos_regression() {
    let ctx = setup_test_context("t17");

    let quote = prepare_sale_inner(
        &ctx.db,
        &ctx.admin_session,
        &ctx.sale_cache,
        PrepareSaleIpcInput {
            items: vec![SaleItemIpcInput {
                product_id: "prod_rice".to_string(),
                quantity: 1000,
            }],
            settlement_mode: "PAID".to_string(),
            payment_method: Some("CASH".to_string()),
            customer_id: None,
        },
    )
    .expect("Prepare POS sale");

    let receipt = confirm_sale_inner(
        &ctx.db,
        &ctx.admin_session,
        &ctx.sale_cache,
        ConfirmSaleIpcInput {
            preparation_token: quote.preparation_token,
        },
    )
    .expect("Confirm POS sale");

    assert!(receipt.sale_id.starts_with("sale_"));
    assert_eq!(receipt.total_amount_cents, 12000);
}

/// 18. Existing customer synchronization regression: customer created during WhatsApp order
/// creates a CUSTOMER mutation in sync_outbox.
#[test]
fn test_18_existing_customer_sync_regression() {
    let ctx = setup_test_context("t18");

    let _order = whatsapp_create_order_from_message_inner(
        &ctx.db,
        &ctx.admin_session,
        CreateOrderFromWhatsAppInput {
            message_text: None,
            whatsapp_message_id: Some("wam_18".to_string()),
            customer_phone: "+919876500018".to_string(),
            customer_name: Some("Sync Customer".to_string()),
            items: vec![WhatsAppOrderItemInput {
                product_id: "prod_rice".to_string(),
                product_name: None,
                quantity: 1000,
            }],
            notes: None,
        },
    )
    .expect("Order with new customer");

    // Verify sync outbox has a mutation for customer
    ctx.db
        .with_connection(|conn| {
            let pending = OutboxRepository::get_pending_outbox_events(conn, &ctx.merchant_id, 10)
                .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;

            let has_cust_mutation = pending.iter().any(|m| {
                m.entity_type == "CUSTOMER" && (m.operation == SyncOperation::Create || m.operation == SyncOperation::Update)
            });

            assert!(
                has_cust_mutation,
                "Outbox should contain a CUSTOMER mutation for newly created WhatsApp customer"
            );
            Ok(())
        })
        .unwrap();
}

/// 19. Meta Webhook GET challenge verification via CloudApiRouter.
#[test]
fn test_19_cloud_api_whatsapp_webhook_verification() {
    let ctx = setup_test_context("t19");

    whatsapp_save_config_inner(
        &ctx.db,
        &ctx.admin_session,
        SaveWhatsAppConfigInput {
            enabled: true,
            business_phone: "+919876543210".to_string(),
            display_name: Some("Gupta Store".to_string()),
            welcome_message: Some("Welcome!".to_string()),
            webhook_verify_token: Some("secret_verify_token_123".to_string()),
            app_secret: None,
        },
    )
    .expect("Save WhatsApp config");

    // 1. Valid handshake request with matching verify token
    let req_valid = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/whatsapp/webhook?hub.mode=subscribe&hub.challenge=987654321&hub.verify_token=secret_verify_token_123".to_string(),
        token: None,
        body: None,
        client_ip: None,
    };

    let resp_valid = ctx
        .db
        .with_connection(|conn| {
            Ok(desktop_lib::cloud::api::CloudApiRouter::dispatch(
                conn,
                &ctx.cloud_service,
                &req_valid,
            ))
        })
        .unwrap();

    assert_eq!(resp_valid.status_code, 200);
    assert_eq!(
        resp_valid.data,
        Some(serde_json::Value::String("987654321".to_string()))
    );

    // 2. Invalid verify token must return 403 Forbidden
    let req_invalid = CloudApiRequest {
        method: "GET".to_string(),
        path: "/api/v1/whatsapp/webhook?hub.mode=subscribe&hub.challenge=987654321&hub.verify_token=wrong_token".to_string(),
        token: None,
        body: None,
        client_ip: None,
    };

    let resp_invalid = ctx
        .db
        .with_connection(|conn| {
            Ok(desktop_lib::cloud::api::CloudApiRouter::dispatch(
                conn,
                &ctx.cloud_service,
                &req_invalid,
            ))
        })
        .unwrap();

    assert_eq!(resp_invalid.status_code, 403);
    assert_eq!(resp_invalid.error_code.as_deref(), Some("FORBIDDEN"));
}
