use rusqlite::{params, Connection};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::auth::authorization::AuthorizationService;
use crate::auth::identity::AuthenticatedIdentity;
use crate::commands::CustomerOrderDetail;
use crate::db::migration::table_exists;
use super::models::{NotificationSummaryResponse, OrderNotificationItem};

pub struct NotificationService;

impl NotificationService {
    /// Constructs and persists a rich order notification for a newly created customer order.
    /// Idempotent: enforces uniqueness on (entity_type, entity_id, notification_type) to prevent duplicates.
    pub fn create_order_notification(
        conn: &Connection,
        order: &CustomerOrderDetail,
    ) -> Result<Option<OrderNotificationItem>, String> {
        if !table_exists(conn, "notifications").unwrap_or(false) {
            return Ok(None);
        }

        let entity_type = "CUSTOMER_ORDER";
        let notification_type = "ORDER_RECEIVED";
        let entity_id = &order.id;

        // 1. Idempotency check: if notification for this order event already exists, return early
        let existing_id: Option<String> = conn
            .query_row(
                "SELECT id FROM notifications WHERE entity_type = ?1 AND entity_id = ?2 AND notification_type = ?3 LIMIT 1",
                params![entity_type, entity_id, notification_type],
                |r| r.get(0),
            )
            .ok();

        if let Some(nid) = existing_id {
            // Already created; return existing notification details
            return Self::get_notification_by_id(conn, &nid).map(Some);
        }

        // 2. Build items summary
        let mut item_strings = Vec::new();
        for it in &order.items {
            let qty_str = if it.quantity % 1000 == 0 {
                format!("{}", it.quantity / 1000)
            } else {
                format!("{:.2}", it.quantity as f64 / 1000.0)
            };
            item_strings.push(format!("{}x {} ({})", qty_str, it.product_name, it.unit));
        }
        let items_summary = if item_strings.is_empty() {
            "No items".to_string()
        } else {
            item_strings.join(", ")
        };

        let is_wa = order.source.as_deref() == Some("WHATSAPP");
        let source_str = order.source.as_deref().unwrap_or("LOCAL");

        let title = if is_wa {
            format!("New WhatsApp Order: {}", order.order_number)
        } else {
            format!("New Customer Order: {}", order.order_number)
        };

        let cust_name = order.customer_name.as_deref().unwrap_or("Walk-in Customer");
        let total_rupees = format!("{:.2}", order.total_amount_cents as f64 / 100.0);
        let phone_part = order
            .customer_phone
            .as_deref()
            .map(|p| format!(" ({})", p))
            .unwrap_or_default();

        let message = format!(
            "Order {} received with {} item(s) totalling ₹{}. Customer: {}{}. Status: {}.",
            order.order_number,
            order.items.len(),
            total_rupees,
            cust_name,
            phone_part,
            order.status
        );

        let notification_id = format!(
            "notif_{}",
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        );
        let now = format!("{:?}", SystemTime::now());

        // Resolve merchant_id from active business or system context if available
        let merchant_id: Option<String> = conn
            .query_row(
                "SELECT id FROM merchant_accounts WHERE status = 'ACTIVE' LIMIT 1",
                [],
                |r| r.get(0),
            )
            .ok();

        conn.execute(
            "INSERT INTO notifications (
                id, merchant_id, user_id, title, message, notification_type, entity_type,
                entity_id, order_number, customer_name, customer_phone, order_source,
                items_summary, total_amount_cents, status, created_at, read_at, dismissed_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, 'UNREAD', ?15, NULL, NULL)
            ON CONFLICT(entity_type, entity_id, notification_type) DO NOTHING",
            params![
                notification_id,
                merchant_id,
                order.user_id,
                title,
                message,
                notification_type,
                entity_type,
                entity_id,
                order.order_number,
                order.customer_name,
                order.customer_phone,
                source_str,
                items_summary,
                order.total_amount_cents,
                now,
            ],
        ).map_err(|e| format!("Failed to insert order notification: {}", e))?;

        Self::get_notification_by_id(conn, &notification_id).map(Some)
    }

    /// Fetches a single notification record by ID.
    pub fn get_notification_by_id(
        conn: &Connection,
        notification_id: &str,
    ) -> Result<OrderNotificationItem, String> {
        conn.query_row(
            "SELECT id, merchant_id, user_id, title, message, notification_type, entity_type,
                    entity_id, order_number, customer_name, customer_phone, order_source,
                    items_summary, total_amount_cents, status, created_at, read_at, dismissed_at
             FROM notifications
             WHERE id = ?1",
            params![notification_id],
            |r| {
                Ok(OrderNotificationItem {
                    id: r.get(0)?,
                    merchant_id: r.get(1)?,
                    user_id: r.get(2)?,
                    title: r.get(3)?,
                    message: r.get(4)?,
                    notification_type: r.get(5)?,
                    entity_type: r.get(6)?,
                    entity_id: r.get(7)?,
                    order_number: r.get(8)?,
                    customer_name: r.get(9)?,
                    customer_phone: r.get(10)?,
                    order_source: r.get(11)?,
                    items_summary: r.get(12)?,
                    total_amount_cents: r.get(13)?,
                    status: r.get(14)?,
                    created_at: r.get(15)?,
                    read_at: r.get(16)?,
                    dismissed_at: r.get(17)?,
                })
            },
        )
        .map_err(|e| format!("Notification '{}' not found: {}", notification_id, e))
    }

    /// Retrieves active notifications and unread count for an authorized user.
    pub fn get_notifications(
        conn: &Connection,
        identity: &AuthenticatedIdentity,
        limit: usize,
    ) -> Result<NotificationSummaryResponse, String> {
        // Enforce RBAC: user must have CUSTOMER_ORDERS or DASHBOARD permission
        Self::check_authorization(conn, identity)?;

        if !table_exists(conn, "notifications").unwrap_or(false) {
            return Ok(NotificationSummaryResponse {
                unread_count: 0,
                notifications: Vec::new(),
            });
        }

        let unread_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM notifications WHERE status = 'UNREAD'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let fetch_limit = if limit == 0 { 50 } else { limit };

        let mut stmt = conn
            .prepare(
                "SELECT id, merchant_id, user_id, title, message, notification_type, entity_type,
                        entity_id, order_number, customer_name, customer_phone, order_source,
                        items_summary, total_amount_cents, status, created_at, read_at, dismissed_at
                 FROM notifications
                 WHERE status != 'DISMISSED'
                 ORDER BY created_at DESC, id DESC
                 LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map(params![fetch_limit as i64], |r| {
                Ok(OrderNotificationItem {
                    id: r.get(0)?,
                    merchant_id: r.get(1)?,
                    user_id: r.get(2)?,
                    title: r.get(3)?,
                    message: r.get(4)?,
                    notification_type: r.get(5)?,
                    entity_type: r.get(6)?,
                    entity_id: r.get(7)?,
                    order_number: r.get(8)?,
                    customer_name: r.get(9)?,
                    customer_phone: r.get(10)?,
                    order_source: r.get(11)?,
                    items_summary: r.get(12)?,
                    total_amount_cents: r.get(13)?,
                    status: r.get(14)?,
                    created_at: r.get(15)?,
                    read_at: r.get(16)?,
                    dismissed_at: r.get(17)?,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut items = Vec::new();
        for r in rows {
            items.push(r.map_err(|e| e.to_string())?);
        }

        Ok(NotificationSummaryResponse {
            unread_count,
            notifications: items,
        })
    }

    /// Marks a specific notification as READ. Does not modify or delete the underlying order.
    pub fn mark_as_read(
        conn: &Connection,
        identity: &AuthenticatedIdentity,
        notification_id: &str,
    ) -> Result<bool, String> {
        Self::check_authorization(conn, identity)?;

        let now = format!("{:?}", SystemTime::now());
        let affected = conn
            .execute(
                "UPDATE notifications SET status = 'READ', read_at = ?1 WHERE id = ?2 AND status = 'UNREAD'",
                params![now, notification_id],
            )
            .map_err(|e| format!("Failed to mark notification as read: {}", e))?;

        Ok(affected > 0)
    }

    /// Marks all unread notifications as READ. Does not modify or delete any customer orders.
    pub fn mark_all_as_read(
        conn: &Connection,
        identity: &AuthenticatedIdentity,
    ) -> Result<usize, String> {
        Self::check_authorization(conn, identity)?;

        let now = format!("{:?}", SystemTime::now());
        let affected = conn
            .execute(
                "UPDATE notifications SET status = 'READ', read_at = ?1 WHERE status = 'UNREAD'",
                params![now],
            )
            .map_err(|e| format!("Failed to mark all notifications as read: {}", e))?;

        Ok(affected)
    }

    /// Dismisses a notification from the active view. Non-destructive: preserves the underlying order completely.
    pub fn dismiss_notification(
        conn: &Connection,
        identity: &AuthenticatedIdentity,
        notification_id: &str,
    ) -> Result<bool, String> {
        Self::check_authorization(conn, identity)?;

        let now = format!("{:?}", SystemTime::now());
        let affected = conn
            .execute(
                "UPDATE notifications SET status = 'DISMISSED', dismissed_at = ?1 WHERE id = ?2",
                params![now, notification_id],
            )
            .map_err(|e| format!("Failed to dismiss notification: {}", e))?;

        Ok(affected > 0)
    }

    /// Helper to enforce that caller has either CUSTOMER_ORDERS or DASHBOARD permission.
    fn check_authorization(conn: &Connection, identity: &AuthenticatedIdentity) -> Result<(), String> {
        let auth_orders = AuthorizationService::authorize(conn, identity, "CUSTOMER_ORDERS");
        let auth_dash = AuthorizationService::authorize(conn, identity, "DASHBOARD");

        if auth_orders.is_err() && auth_dash.is_err() {
            return Err("Unauthorized: Viewing order notifications requires 'CUSTOMER_ORDERS' or 'DASHBOARD' permission".to_string());
        }

        Ok(())
    }
}

