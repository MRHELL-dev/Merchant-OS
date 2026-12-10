use desktop_lib::auth::AuthService;
use desktop_lib::cloud::models::*;
use desktop_lib::cloud::service::CloudService;
use desktop_lib::commands::*;
use desktop_lib::db::migration::run_sync_migrations;
use desktop_lib::db::DatabaseManager;
use desktop_lib::notification::commands::*;
use desktop_lib::notification::models::*;
use desktop_lib::notification::NotificationService;
use desktop_lib::whatsapp::commands::*;
use desktop_lib::whatsapp::models::*;
use rusqlite::params;

// ================================================================================================
// TEST FIXTURES & SEEDING HELPERS
// ================================================================================================

struct TestContext {
    db: DatabaseManager,
    admin_session: AuthSession,
    staff_session: AuthSession,
    staff_no_perm_session: AuthSession,
    #[allow(dead_code)]
    merchant_id: String,
}

fn setup_test_context(prefix: &str) -> TestContext {
    let db = DatabaseManager::open_in_memory().expect("Failed to open in-memory test DB");

    // Apply full sync and schema migrations through V16 (Order Notifications)
    db.with_connection(|conn| {
        run_sync_migrations(conn)
            .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))
    })
    .expect("Run sync migrations");

    let cloud_service = CloudService::new();
    let merchant_id = format!("cmacct_{}", prefix);
    let biz_id = format!("cbiz_{}", prefix);
    let dev_id = format!("cdev_{}", prefix);

    let (admin_identity, staff_identity, staff_no_perm_identity) = db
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

            // Seed staff user WITH CUSTOMER_ORDERS permission
            let staff_id = format!("usr_staff_{}", prefix);
            let hash = desktop_lib::auth::hash_password("StaffPass123!")
                .map_err(|e| desktop_lib::engine::EngineError::DatabaseError(e.to_string()))?;
            conn.execute(
                "INSERT INTO users (id, username, password_hash, role, is_active, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 'EMPLOYEE', 1, '2026-11-01', '2026-11-01')",
                params![staff_id, format!("staff_{}", prefix), hash],
            )?;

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

            // Seed staff user WITHOUT permissions
            let staff_noperm_id = format!("usr_noperm_{}", prefix);
            conn.execute(
                "INSERT INTO users (id, username, password_hash, role, is_active, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 'EMPLOYEE', 1, '2026-11-01', '2026-11-01')",
                params![staff_noperm_id, format!("noperm_{}", prefix), hash],
            )?;

            let staff_no_perm_identity = AuthService::authenticate(
                conn,
                &format!("noperm_{}", prefix),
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

            // Seed test customer
            conn.execute(
                "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
                 VALUES ('cust_sharma', 'Ramesh Sharma', '+919876543211', 'Sector 14', 0, 1, '2026-11-01', '2026-11-01')
                 ON CONFLICT(id) DO NOTHING",
                [],
            )?;

            Ok((admin_identity, staff_identity, staff_no_perm_identity))
        })
        .expect("Seed fixtures");

    let admin_session = AuthSession::default();
    admin_session.set_identity(Some(admin_identity));

    let staff_session = AuthSession::default();
    staff_session.set_identity(Some(staff_identity));

    let staff_no_perm_session = AuthSession::default();
    staff_no_perm_session.set_identity(Some(staff_no_perm_identity));

    TestContext {
        db,
        admin_session,
        staff_session,
        staff_no_perm_session,
        merchant_id,
    }
}

// ================================================================================================
// VERIFICATION TEST SUITE
// ================================================================================================

/// 1. Notification creation for a new local customer order.
#[test]
fn test_01_local_order_generates_notification() {
    let ctx = setup_test_context("t01");

    let input = CreateCustomerOrderIpcInput {
        customer_id: Some("cust_sharma".to_string()),
        notes: Some("Please pack carefully".to_string()),
        items: vec![
            CustomerOrderItemInput {
                product_id: "prod_rice".to_string(),
                quantity: 2000, // 2 units
                notes: None,
            },
            CustomerOrderItemInput {
                product_id: "prod_tea".to_string(),
                quantity: 1000, // 1 unit
                notes: None,
            },
        ],
        source: Some("WALK_IN".to_string()),
        whatsapp_message_id: None,
    };

    let order = create_customer_order_inner(&ctx.db, &ctx.admin_session, input)
        .expect("Create local order");

    // Verify notification was created automatically
    let notifs = get_notifications_inner(&ctx.db, &ctx.admin_session, None)
        .expect("Fetch notifications");

    assert_eq!(notifs.unread_count, 1);
    assert_eq!(notifs.notifications.len(), 1);

    let n = &notifs.notifications[0];
    assert_eq!(n.entity_id, order.id);
    assert_eq!(n.order_number, order.order_number);
    assert_eq!(n.order_source, "WALK_IN");
    assert_eq!(n.status, "UNREAD");
    assert_eq!(n.customer_name.as_deref(), Some("Ramesh Sharma"));
    assert_eq!(n.customer_phone.as_deref(), Some("+919876543211"));
    assert!(n.title.contains("New Customer Order"));
    assert!(n.title.contains(&order.order_number));
    assert!(n.items_summary.contains("2x Basmati Rice 1kg (packet)"));
    assert!(n.items_summary.contains("1x Tata Tea Gold (packet)"));
    assert_eq!(n.total_amount_cents, 49000); // 2*12000 + 25000 = 49000
    assert!(n.read_at.is_none());
    assert!(n.dismissed_at.is_none());
}

/// 2. Notification creation for an accepted WhatsApp order.
#[test]
fn test_02_whatsapp_order_generates_notification() {
    let ctx = setup_test_context("t02");

    let input = CreateOrderFromWhatsAppInput {
        message_text: Some("Basmati Rice x 1".to_string()),
        whatsapp_message_id: Some("wamid.HBgLOTE5ODc2NTAwMDFNAA==".to_string()),
        customer_phone: "+919876500014".to_string(),
        customer_name: Some("WhatsApp Customer Anita".to_string()),
        items: vec![WhatsAppOrderItemInput {
            product_id: "prod_rice".to_string(),
            product_name: None,
            quantity: 1000,
        }],
        notes: Some("Leave at gate".to_string()),
    };

    let order = whatsapp_create_order_from_message_inner(&ctx.db, &ctx.admin_session, input)
        .expect("Create order from WhatsApp");

    let notifs = get_notifications_inner(&ctx.db, &ctx.admin_session, None)
        .expect("Fetch notifications");

    assert_eq!(notifs.unread_count, 1);
    let n = &notifs.notifications[0];
    assert_eq!(n.entity_id, order.id);
    assert_eq!(n.order_source, "WHATSAPP");
    assert!(n.title.contains("New WhatsApp Order"));
    assert_eq!(n.customer_phone.as_deref(), Some("+919876500014"));
    assert_eq!(n.customer_name.as_deref(), Some("WhatsApp Customer Anita"));
    assert_eq!(n.total_amount_cents, 12000);
}

/// 3. Correct customer and product details in notification.
#[test]
fn test_03_correct_customer_and_product_details() {
    let ctx = setup_test_context("t03");

    let input = CreateCustomerOrderIpcInput {
        customer_id: None, // Walk-in customer without ID
        notes: None,
        items: vec![CustomerOrderItemInput {
            product_id: "prod_tea".to_string(),
            quantity: 3000,
            notes: None,
        }],
        source: None, // defaults to WALK_IN
        whatsapp_message_id: None,
    };

    let order = create_customer_order_inner(&ctx.db, &ctx.admin_session, input)
        .expect("Create walk-in order");

    let notifs = get_notifications_inner(&ctx.db, &ctx.admin_session, None).unwrap();
    let n = &notifs.notifications[0];

    assert_eq!(n.entity_id, order.id);
    assert_eq!(n.customer_name, None);
    assert!(n.message.contains("Walk-in Customer"));
    assert_eq!(n.items_summary, "3x Tata Tea Gold (packet)");
    assert_eq!(n.total_amount_cents, 75000);
}

/// 4. Correct order reference, status, and creation timestamp.
#[test]
fn test_04_order_reference_and_timestamp() {
    let ctx = setup_test_context("t04");

    let input = CreateCustomerOrderIpcInput {
        customer_id: Some("cust_sharma".to_string()),
        notes: None,
        items: vec![CustomerOrderItemInput {
            product_id: "prod_rice".to_string(),
            quantity: 1000,
            notes: None,
        }],
        source: Some("LOCAL".to_string()),
        whatsapp_message_id: None,
    };

    let order = create_customer_order_inner(&ctx.db, &ctx.admin_session, input).unwrap();
    let notifs = get_notifications_inner(&ctx.db, &ctx.admin_session, None).unwrap();
    let n = &notifs.notifications[0];

    assert_eq!(n.order_number, order.order_number);
    assert_eq!(n.entity_id, order.id);
    assert!(!n.created_at.is_empty());
    assert_eq!(n.status, "UNREAD");
}

/// 5. Unread and read states: marking a notification as read updates status and preserves order.
#[test]
fn test_05_unread_and_read_states() {
    let ctx = setup_test_context("t05");

    let input = CreateCustomerOrderIpcInput {
        customer_id: Some("cust_sharma".to_string()),
        notes: None,
        items: vec![CustomerOrderItemInput {
            product_id: "prod_rice".to_string(),
            quantity: 1000,
            notes: None,
        }],
        source: Some("WALK_IN".to_string()),
        whatsapp_message_id: None,
    };

    let order = create_customer_order_inner(&ctx.db, &ctx.admin_session, input).unwrap();

    let notifs_before = get_notifications_inner(&ctx.db, &ctx.admin_session, None).unwrap();
    assert_eq!(notifs_before.unread_count, 1);
    let notif_id = &notifs_before.notifications[0].id;

    // Mark as read
    let marked = mark_notification_as_read_inner(
        &ctx.db,
        &ctx.admin_session,
        MarkNotificationReadInput {
            notification_id: notif_id.clone(),
        },
    )
    .expect("Mark read");
    assert!(marked);

    let notifs_after = get_notifications_inner(&ctx.db, &ctx.admin_session, None).unwrap();
    assert_eq!(notifs_after.unread_count, 0);
    assert_eq!(notifs_after.notifications[0].status, "READ");
    assert!(notifs_after.notifications[0].read_at.is_some());

    // Verify order in customer_orders is untouched
    let order_detail = get_customer_order_detail_inner(&ctx.db, &ctx.admin_session, order.id)
        .expect("Order must remain intact");
    assert_eq!(order_detail.status, "DRAFT");
}

/// 6. Mark all notifications as read.
#[test]
fn test_06_mark_all_notifications_as_read() {
    let ctx = setup_test_context("t06");

    // Create 3 orders
    for _ in 0..3 {
        let input = CreateCustomerOrderIpcInput {
            customer_id: Some("cust_sharma".to_string()),
            notes: None,
            items: vec![CustomerOrderItemInput {
                product_id: "prod_rice".to_string(),
                quantity: 1000,
                notes: None,
            }],
            source: Some("WALK_IN".to_string()),
            whatsapp_message_id: None,
        };
        create_customer_order_inner(&ctx.db, &ctx.admin_session, input).unwrap();
    }

    let before = get_notifications_inner(&ctx.db, &ctx.admin_session, None).unwrap();
    assert_eq!(before.unread_count, 3);

    let updated_count = mark_all_notifications_as_read_inner(&ctx.db, &ctx.admin_session).unwrap();
    assert_eq!(updated_count, 3);

    let after = get_notifications_inner(&ctx.db, &ctx.admin_session, None).unwrap();
    assert_eq!(after.unread_count, 0);
    for n in &after.notifications {
        assert_eq!(n.status, "READ");
    }
}

/// 7. Opening a notification navigates to the correct real order in SQLite.
#[test]
fn test_07_opening_notification_navigates_to_correct_order() {
    let ctx = setup_test_context("t07");

    let input = CreateCustomerOrderIpcInput {
        customer_id: Some("cust_sharma".to_string()),
        notes: Some("Special instructions: Express packaging".to_string()),
        items: vec![CustomerOrderItemInput {
            product_id: "prod_tea".to_string(),
            quantity: 2000,
            notes: None,
        }],
        source: Some("WALK_IN".to_string()),
        whatsapp_message_id: None,
    };

    let created_order = create_customer_order_inner(&ctx.db, &ctx.admin_session, input).unwrap();
    let notifs = get_notifications_inner(&ctx.db, &ctx.admin_session, None).unwrap();
    let notif = &notifs.notifications[0];

    // Follow notification's entity_id to open the actual order
    let resolved_order = get_customer_order_detail_inner(
        &ctx.db,
        &ctx.admin_session,
        notif.entity_id.clone(),
    )
    .expect("Resolve order from notification reference");

    assert_eq!(resolved_order.id, created_order.id);
    assert_eq!(resolved_order.order_number, created_order.order_number);
    assert_eq!(resolved_order.notes.as_deref(), Some("Special instructions: Express packaging"));
    assert_eq!(resolved_order.total_amount_cents, 50000);
    assert_eq!(resolved_order.status, "DRAFT");
}

/// 8. Dismissing a notification preserves the underlying order intact.
#[test]
fn test_08_dismissing_notification_preserves_order() {
    let ctx = setup_test_context("t08");

    let input = CreateCustomerOrderIpcInput {
        customer_id: Some("cust_sharma".to_string()),
        notes: None,
        items: vec![CustomerOrderItemInput {
            product_id: "prod_rice".to_string(),
            quantity: 1000,
            notes: None,
        }],
        source: Some("WALK_IN".to_string()),
        whatsapp_message_id: None,
    };

    let order = create_customer_order_inner(&ctx.db, &ctx.admin_session, input).unwrap();
    let notifs = get_notifications_inner(&ctx.db, &ctx.admin_session, None).unwrap();
    let notif_id = notifs.notifications[0].id.clone();

    // Dismiss the notification
    let dismissed = dismiss_notification_inner(
        &ctx.db,
        &ctx.admin_session,
        DismissNotificationInput {
            notification_id: notif_id,
        },
    )
    .expect("Dismiss notification");
    assert!(dismissed);

    // Active notification list no longer includes dismissed notification
    let notifs_after = get_notifications_inner(&ctx.db, &ctx.admin_session, None).unwrap();
    assert_eq!(notifs_after.unread_count, 0);
    assert_eq!(notifs_after.notifications.len(), 0);

    // Underlying customer order remains strictly intact and queryable
    let order_detail = get_customer_order_detail_inner(&ctx.db, &ctx.admin_session, order.id)
        .expect("Underlying order must not be deleted");
    assert_eq!(order_detail.status, "DRAFT");
    assert_eq!(order_detail.items.len(), 1);
}

/// 9. Duplicate event handling: repeated order processing does not generate duplicate notifications.
#[test]
fn test_09_duplicate_event_handling_idempotency() {
    let ctx = setup_test_context("t09");

    let wa_msg_id = "wamid.DUPLICATE_DELIVERY_09";
    let input = CreateOrderFromWhatsAppInput {
        message_text: Some("1 basmati rice".to_string()),
        whatsapp_message_id: Some(wa_msg_id.to_string()),
        customer_phone: "+919876500099".to_string(),
        customer_name: Some("Idempotency Test".to_string()),
        items: vec![WhatsAppOrderItemInput {
            product_id: "prod_rice".to_string(),
            product_name: None,
            quantity: 1000,
        }],
        notes: None,
    };

    // First intake
    let order_first = whatsapp_create_order_from_message_inner(
        &ctx.db,
        &ctx.admin_session,
        input.clone(),
    )
    .expect("First intake");

    // Repeated delivery of the same webhook payload
    let order_second = whatsapp_create_order_from_message_inner(
        &ctx.db,
        &ctx.admin_session,
        input,
    )
    .expect("Repeated intake");

    assert_eq!(order_first.id, order_second.id);

    // Check notifications table
    let notifs = get_notifications_inner(&ctx.db, &ctx.admin_session, None).unwrap();
    assert_eq!(notifs.notifications.len(), 1, "Exactly one notification must exist");
    assert_eq!(notifs.unread_count, 1);

    // Direct service idempotency check: calling create_order_notification again returns existing
    let direct_res = ctx
        .db
        .with_connection(|conn| {
            NotificationService::create_order_notification(conn, &order_first)
                .map_err(desktop_lib::engine::EngineError::DatabaseError)
        })
        .unwrap();

    assert!(direct_res.is_some());
    assert_eq!(direct_res.unwrap().id, notifs.notifications[0].id);
}

/// 10. Updating an existing order does not accidentally generate another new-order notification.
#[test]
fn test_10_order_update_does_not_create_notification() {
    let ctx = setup_test_context("t10");

    let input = CreateCustomerOrderIpcInput {
        customer_id: Some("cust_sharma".to_string()),
        notes: Some("Initial note".to_string()),
        items: vec![CustomerOrderItemInput {
            product_id: "prod_rice".to_string(),
            quantity: 1000,
            notes: None,
        }],
        source: Some("WALK_IN".to_string()),
        whatsapp_message_id: None,
    };

    let order = create_customer_order_inner(&ctx.db, &ctx.admin_session, input).unwrap();

    let notifs_count_before = get_notifications_inner(&ctx.db, &ctx.admin_session, None)
        .unwrap()
        .notifications
        .len();
    assert_eq!(notifs_count_before, 1);

    // Update the customer order
    let update_input = UpdateCustomerOrderIpcInput {
        order_id: order.id,
        customer_id: Some("cust_sharma".to_string()),
        notes: Some("Updated note: urgent delivery".to_string()),
        items: vec![CustomerOrderItemInput {
            product_id: "prod_rice".to_string(),
            quantity: 2000,
            notes: None,
        }],
    };

    update_customer_order_inner(&ctx.db, &ctx.admin_session, update_input)
        .expect("Update customer order");

    let notifs_count_after = get_notifications_inner(&ctx.db, &ctx.admin_session, None)
        .unwrap()
        .notifications
        .len();
    assert_eq!(
        notifs_count_after, 1,
        "Order update must NOT create a new order notification"
    );
}

/// 11. Employee RBAC permissions: authorized employee can view; unauthorized employee is rejected.
#[test]
fn test_11_employee_permissions_enforced() {
    let ctx = setup_test_context("t11");

    let input = CreateCustomerOrderIpcInput {
        customer_id: Some("cust_sharma".to_string()),
        notes: None,
        items: vec![CustomerOrderItemInput {
            product_id: "prod_rice".to_string(),
            quantity: 1000,
            notes: None,
        }],
        source: Some("WALK_IN".to_string()),
        whatsapp_message_id: None,
    };

    create_customer_order_inner(&ctx.db, &ctx.admin_session, input).unwrap();

    // Staff WITH CUSTOMER_ORDERS permission can view notifications
    let staff_res = get_notifications_inner(&ctx.db, &ctx.staff_session, None);
    assert!(staff_res.is_ok());
    assert_eq!(staff_res.unwrap().notifications.len(), 1);

    // Staff WITHOUT CUSTOMER_ORDERS or DASHBOARD permission is rejected
    let noperm_res = get_notifications_inner(&ctx.db, &ctx.staff_no_perm_session, None);
    assert!(noperm_res.is_err());
    assert!(noperm_res.err().unwrap().contains("Unauthorized"));
}

/// 12. Merchant account isolation: notification contains correct merchant_id.
#[test]
fn test_12_merchant_account_isolation() {
    let ctx = setup_test_context("t12");

    let input = CreateCustomerOrderIpcInput {
        customer_id: Some("cust_sharma".to_string()),
        notes: None,
        items: vec![CustomerOrderItemInput {
            product_id: "prod_rice".to_string(),
            quantity: 1000,
            notes: None,
        }],
        source: Some("WALK_IN".to_string()),
        whatsapp_message_id: None,
    };

    create_customer_order_inner(&ctx.db, &ctx.admin_session, input).unwrap();

    let notifs = get_notifications_inner(&ctx.db, &ctx.admin_session, None).unwrap();
    let n = &notifs.notifications[0];
    assert_eq!(n.merchant_id.as_deref(), Some(&ctx.merchant_id[..]));
}

/// 13. Offline notification creation: operates completely without network or internet.
#[test]
fn test_13_offline_notification_creation() {
    let ctx = setup_test_context("t13");

    // In-memory SQLite DB with zero network socket usage
    let input = CreateCustomerOrderIpcInput {
        customer_id: Some("cust_sharma".to_string()),
        notes: Some("Pure offline order".to_string()),
        items: vec![CustomerOrderItemInput {
            product_id: "prod_tea".to_string(),
            quantity: 1000,
            notes: None,
        }],
        source: Some("WALK_IN".to_string()),
        whatsapp_message_id: None,
    };

    let order = create_customer_order_inner(&ctx.db, &ctx.admin_session, input).unwrap();
    let notifs = get_notifications_inner(&ctx.db, &ctx.admin_session, None).unwrap();

    assert_eq!(notifs.notifications.len(), 1);
    assert_eq!(notifs.notifications[0].entity_id, order.id);
    assert_eq!(notifs.notifications[0].status, "UNREAD");
}

/// 14. Existing WhatsApp ordering regression: WhatsApp link generation still functions perfectly.
#[test]
fn test_14_whatsapp_ordering_regression() {
    let ctx = setup_test_context("t14");

    let link_res = whatsapp_generate_ordering_link_inner(
        &ctx.db,
        &ctx.admin_session,
        WhatsAppOrderingLinkRequest {
            customer_phone: Some("+919876500014".to_string()),
            customer_name: Some("Regression Customer".to_string()),
            items: vec![WhatsAppOrderItemInput {
                product_id: "prod_rice".to_string(),
                product_name: None,
                quantity: 2000,
            }],
            notes: Some("Regression test".to_string()),
        },
    )
    .expect("Generate link");

    assert!(link_res.url.starts_with("https://wa.me/919876543210?text="));
    assert_eq!(link_res.valid_items_count, 1);
    assert_eq!(link_res.estimated_total_cents, 24000);
}
