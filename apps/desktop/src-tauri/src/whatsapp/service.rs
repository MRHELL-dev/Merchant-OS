use std::time::{SystemTime, UNIX_EPOCH};
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};

use crate::commands::{
    generate_order_number, CustomerOrderDetail, CustomerOrderItemDetail,
};
use crate::identity::models::normalize_mobile_number;
use crate::whatsapp::error::WhatsAppError;
use crate::whatsapp::models::*;

pub struct WhatsAppService;

impl WhatsAppService {
    pub fn new() -> Self {
        Self
    }

    // ============================================================================================
    // 1. CONFIGURATION MANAGEMENT
    // ============================================================================================

    pub fn get_config(&self, conn: &Connection) -> Result<WhatsAppConfigDto, WhatsAppError> {
        let enabled_str: Option<String> = conn
            .query_row(
                "SELECT value FROM system_metadata WHERE key = 'whatsapp_ordering_enabled'",
                [],
                |r| r.get(0),
            )
            .ok();
        let enabled = enabled_str.map(|v| v.trim() == "true" || v.trim() == "1").unwrap_or(false);

        let phone: String = conn
            .query_row(
                "SELECT value FROM system_metadata WHERE key = 'whatsapp_business_phone'",
                [],
                |r| r.get(0),
            )
            .ok()
            .or_else(|| {
                // Fallback to store phone from businesses
                conn.query_row("SELECT phone FROM businesses LIMIT 1", [], |r| r.get(0)).ok()
            })
            .or_else(|| {
                // Fallback to merchant account mobile
                conn.query_row("SELECT mobile_number FROM merchant_accounts WHERE status = 'ACTIVE' LIMIT 1", [], |r| r.get(0)).ok()
            })
            .unwrap_or_default();

        let display_name: String = conn
            .query_row(
                "SELECT value FROM system_metadata WHERE key = 'whatsapp_display_name'",
                [],
                |r| r.get(0),
            )
            .ok()
            .or_else(|| {
                conn.query_row("SELECT name FROM businesses LIMIT 1", [], |r| r.get(0)).ok()
            })
            .unwrap_or_else(|| "Local Store".to_string());

        let welcome_message: String = conn
            .query_row(
                "SELECT value FROM system_metadata WHERE key = 'whatsapp_welcome_message'",
                [],
                |r| r.get(0),
            )
            .ok()
            .unwrap_or_else(|| {
                "Welcome to our store! Please review available products and submit your order request.".to_string()
            });

        let webhook_verify_token: Option<String> = conn
            .query_row(
                "SELECT value FROM system_metadata WHERE key = 'whatsapp_webhook_verify_token'",
                [],
                |r| r.get(0),
            )
            .ok();

        let app_secret: Option<String> = conn
            .query_row(
                "SELECT value FROM system_metadata WHERE key = 'whatsapp_app_secret'",
                [],
                |r| r.get(0),
            )
            .ok();

        let has_app_secret = app_secret.map(|s| !s.trim().is_empty()).unwrap_or(false);

        Ok(WhatsAppConfigDto {
            enabled,
            business_phone: phone,
            display_name,
            welcome_message,
            webhook_verify_token,
            has_app_secret,
        })
    }

    pub fn save_config(
        &self,
        conn: &Connection,
        input: SaveWhatsAppConfigInput,
    ) -> Result<WhatsAppConfigDto, WhatsAppError> {
        let trimmed_phone = input.business_phone.trim();
        if trimmed_phone.is_empty() {
            return Err(WhatsAppError::InvalidPhoneNumber(
                "WhatsApp business phone number cannot be empty".to_string(),
            ));
        }

        // Validate phone number format
        let normalized_phone = normalize_mobile_number(trimmed_phone)
            .map_err(|e| WhatsAppError::InvalidPhoneNumber(e.to_string()))?;

        let now = format!("{:?}", SystemTime::now());

        let enabled_val = if input.enabled { "true" } else { "false" };
        conn.execute(
            "INSERT INTO system_metadata (key, value, updated_at)
             VALUES ('whatsapp_ordering_enabled', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = ?1, updated_at = ?2",
            params![enabled_val, now],
        )?;

        conn.execute(
            "INSERT INTO system_metadata (key, value, updated_at)
             VALUES ('whatsapp_business_phone', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = ?1, updated_at = ?2",
            params![normalized_phone, now],
        )?;

        let display_name = input.display_name.as_deref().unwrap_or("Local Store").trim();
        conn.execute(
            "INSERT INTO system_metadata (key, value, updated_at)
             VALUES ('whatsapp_display_name', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = ?1, updated_at = ?2",
            params![display_name, now],
        )?;

        let welcome_message = input.welcome_message.as_deref().unwrap_or("Welcome to our store!").trim();
        conn.execute(
            "INSERT INTO system_metadata (key, value, updated_at)
             VALUES ('whatsapp_welcome_message', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = ?1, updated_at = ?2",
            params![welcome_message, now],
        )?;

        if let Some(ref token) = input.webhook_verify_token {
            let clean_token = token.trim();
            conn.execute(
                "INSERT INTO system_metadata (key, value, updated_at)
                 VALUES ('whatsapp_webhook_verify_token', ?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = ?1, updated_at = ?2",
                params![clean_token, now],
            )?;
        }

        if let Some(ref secret) = input.app_secret {
            let clean_secret = secret.trim();
            if !clean_secret.is_empty() {
                conn.execute(
                    "INSERT INTO system_metadata (key, value, updated_at)
                     VALUES ('whatsapp_app_secret', ?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = ?1, updated_at = ?2",
                    params![clean_secret, now],
                )?;
            }
        }

        self.get_config(conn)
    }

    // ============================================================================================
    // 2. ORDERING LINK GENERATION (ZERO-CREDENTIAL SOVEREIGN CHANNEL)
    // ============================================================================================

    pub fn generate_ordering_link(
        &self,
        conn: &Connection,
        req: WhatsAppOrderingLinkRequest,
    ) -> Result<WhatsAppOrderingLinkResponse, WhatsAppError> {
        let config = self.get_config(conn)?;
        let clean_phone: String = config
            .business_phone
            .chars()
            .filter(|c| c.is_ascii_digit())
            .collect();

        if clean_phone.is_empty() {
            return Err(WhatsAppError::InvalidPhoneNumber(
                "Merchant has not configured a valid WhatsApp business phone number".to_string(),
            ));
        }

        let mut lines = Vec::new();
        lines.push(format!("*ORDER REQUEST*"));
        lines.push(format!("Store: {}", config.display_name));
        lines.push("--------------------------------".to_string());

        let mut total_cents: i64 = 0;
        let mut valid_count = 0;

        for item in &req.items {
            if item.quantity <= 0 {
                continue;
            }

            // Query official database price & unit
            let product_res = conn.query_row(
                "SELECT id, name, unit, selling_price_cents, is_active FROM products WHERE id = ?1",
                params![item.product_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?)),
            );

            if let Ok((p_id, p_name, unit, price_cents, is_active)) = product_res {
                if is_active != 1 {
                    continue;
                }

                let qty_display = if item.quantity % 1000 == 0 {
                    format!("{}", item.quantity / 1000)
                } else {
                    format!("{:.2}", item.quantity as f64 / 1000.0)
                };

                let line_total = (item.quantity * price_cents) / 1000;
                total_cents += line_total;
                valid_count += 1;

                lines.push(format!(
                    "• {} x {} ({}) [ID:{}] - ₹{:.2}",
                    qty_display,
                    p_name,
                    unit,
                    p_id,
                    line_total as f64 / 100.0
                ));
            }
        }

        lines.push("--------------------------------".to_string());
        lines.push(format!("*Estimated Total:* ₹{:.2}", total_cents as f64 / 100.0));

        if let Some(ref name) = req.customer_name {
            if !name.trim().is_empty() {
                lines.push(format!("*Customer:* {}", name.trim()));
            }
        }
        if let Some(ref c_phone) = req.customer_phone {
            if !c_phone.trim().is_empty() {
                lines.push(format!("*Phone:* {}", c_phone.trim()));
            }
        }
        if let Some(ref notes) = req.notes {
            if !notes.trim().is_empty() {
                lines.push(format!("*Note:* {}", notes.trim()));
            }
        }

        lines.push("_(Order request pending merchant confirmation)_".to_string());

        let prefilled_text = lines.join("\n");
        let encoded_text = percent_encode(&prefilled_text);
        let url = format!("https://wa.me/{}?text={}", clean_phone, encoded_text);

        Ok(WhatsAppOrderingLinkResponse {
            url,
            prefilled_text,
            merchant_phone: config.business_phone,
            estimated_total_cents: total_cents,
            valid_items_count: valid_count,
        })
    }

    // ============================================================================================
    // 3. INBOUND MESSAGE PARSING & PRODUCT MATCHING
    // ============================================================================================

    pub fn parse_order_text(
        &self,
        conn: &Connection,
        text: &str,
        fallback_phone: Option<&str>,
        fallback_name: Option<&str>,
    ) -> Result<WhatsAppOrderParseResult, WhatsAppError> {
        let mut customer_phone = fallback_phone.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let mut customer_name = fallback_name.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let mut notes_collected: Vec<String> = Vec::new();
        let mut parsed_items: Vec<ParsedWhatsAppOrderItem> = Vec::new();
        let mut unmatched_lines: Vec<String> = Vec::new();

        let lines: Vec<&str> = text.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();

        for line in lines {
            let lower = line.to_lowercase();

            // Ignore header and footer markers
            if lower.contains("order request")
                || lower.starts_with("---")
                || lower.starts_with("===")
                || lower.starts_with("___")
                || lower.starts_with("store:")
                || lower.contains("pending merchant confirmation")
            {
                continue;
            }

            // Detect Customer Name
            if lower.starts_with("customer:") || lower.starts_with("name:") {
                let val = line.splitn(2, ':').nth(1).unwrap_or("").trim();
                let clean_name = val.split('(').next().unwrap_or(val).trim();
                if !clean_name.is_empty() && customer_name.is_none() {
                    customer_name = Some(clean_name.to_string());
                }
                // Check if phone was in parentheses e.g. Customer: John (+919876543210)
                if let Some(start) = val.find('(') {
                    if let Some(end) = val.find(')') {
                        let potential_phone = &val[start + 1..end];
                        if potential_phone.chars().any(|c| c.is_ascii_digit()) {
                            if let Ok(norm) = normalize_mobile_number(potential_phone) {
                                customer_phone = Some(norm);
                            }
                        }
                    }
                }
                continue;
            }

            // Detect Phone
            if lower.starts_with("phone:") || lower.starts_with("mobile:") || lower.starts_with("tel:") {
                let val = line.splitn(2, ':').nth(1).unwrap_or("").trim();
                if let Ok(norm) = normalize_mobile_number(val) {
                    customer_phone = Some(norm);
                }
                continue;
            }

            // Detect Notes
            if lower.starts_with("note:") || lower.starts_with("notes:") {
                let val = line.splitn(2, ':').nth(1).unwrap_or("").trim();
                if !val.is_empty() {
                    notes_collected.push(val.to_string());
                }
                continue;
            }

            // Discard estimated total lines (NEVER TRUST CUSTOMER-SUPPLIED PRICES)
            if lower.starts_with("estimated total:") || lower.starts_with("total:") {
                continue;
            }

            // Attempt Item Parsing:
            // 1. Check for explicit [ID: <id>] or [SKU: <id>]
            let mut resolved_product_id: Option<String> = None;
            let mut extracted_qty: i64 = 1000; // default 1 unit

            if let Some(id_start) = line.find("[ID:") {
                let pid = line[id_start + 4..id_end(line, id_start)].trim();
                resolved_product_id = Some(pid.to_string());
            } else if let Some(sku_start) = line.find("[SKU:") {
                let pid = line[sku_start + 5..id_end(line, sku_start)].trim();
                resolved_product_id = Some(pid.to_string());
            }

            // Extract quantity from line e.g. "• 2 x Parle-G" or "3x Milk" or "2 Milk"
            let clean_line = line.trim_start_matches('•').trim_start_matches('-').trim();
            let parsed_qty = extract_leading_quantity(clean_line);
            if let Some(q) = parsed_qty {
                extracted_qty = q;
            }

            // If ID was extracted directly:
            if let Some(ref pid) = resolved_product_id {
                let prod = conn.query_row(
                    "SELECT p.id, p.name, p.unit, p.selling_price_cents, COALESCE(i.current_quantity, 0)
                     FROM products p
                     LEFT JOIN inventory i ON p.id = i.product_id
                     WHERE p.id = ?1 AND p.is_active = 1",
                    params![pid],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?)),
                ).ok();

                if let Some((p_id, p_name, unit, price_cents, stock)) = prod {
                    let line_total = (extracted_qty * price_cents) / 1000;
                    parsed_items.push(ParsedWhatsAppOrderItem {
                        product_id: p_id,
                        product_name: p_name,
                        unit,
                        unit_price_cents: price_cents,
                        quantity: extracted_qty,
                        line_total_cents: line_total,
                        available_stock: stock,
                    });
                    continue;
                }
            }

            // If not matched by explicit ID tag, match by product name in database
            let search_term = extract_product_name_query(clean_line);
            if !search_term.is_empty() {
                let matched = conn.query_row(
                    "SELECT p.id, p.name, p.unit, p.selling_price_cents, COALESCE(i.current_quantity, 0)
                     FROM products p
                     LEFT JOIN inventory i ON p.id = i.product_id
                     WHERE p.is_active = 1 AND (LOWER(p.name) = LOWER(?1) OR LOWER(p.name) LIKE ?2)
                     ORDER BY length(p.name) ASC
                     LIMIT 1",
                    params![search_term, format!("%{}%", search_term.to_lowercase())],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?)),
                ).ok();

                if let Some((p_id, p_name, unit, price_cents, stock)) = matched {
                    let line_total = (extracted_qty * price_cents) / 1000;
                    parsed_items.push(ParsedWhatsAppOrderItem {
                        product_id: p_id,
                        product_name: p_name,
                        unit,
                        unit_price_cents: price_cents,
                        quantity: extracted_qty,
                        line_total_cents: line_total,
                        available_stock: stock,
                    });
                    continue;
                }
            }

            // If line cannot be matched to a product, save to unmatched lines
            unmatched_lines.push(line.to_string());
        }

        let total_cents: i64 = parsed_items.iter().map(|i| i.line_total_cents).sum();
        let notes = if notes_collected.is_empty() {
            None
        } else {
            Some(notes_collected.join("; "))
        };

        Ok(WhatsAppOrderParseResult {
            customer_phone,
            customer_name,
            items: parsed_items,
            unmatched_lines,
            notes,
            estimated_total_cents: total_cents,
            is_idempotent_duplicate: false,
            existing_order_id: None,
            existing_order_number: None,
        })
    }

    // ============================================================================================
    // 4. ORDER INTAKE & CREATION
    // ============================================================================================

    pub fn create_order_from_whatsapp(
        &self,
        conn: &Connection,
        user_id: &str,
        input: CreateOrderFromWhatsAppInput,
    ) -> Result<CustomerOrderDetail, WhatsAppError> {
        let trimmed_phone = input.customer_phone.trim();
        if trimmed_phone.is_empty() {
            return Err(WhatsAppError::InvalidPhoneNumber(
                "Customer phone number is required for WhatsApp ordering".to_string(),
            ));
        }

        let normalized_phone = normalize_mobile_number(trimmed_phone)
            .map_err(|e| WhatsAppError::InvalidPhoneNumber(e.to_string()))?;

        if input.items.is_empty() {
            return Err(WhatsAppError::EmptyOrder);
        }

        // Idempotency check: if whatsapp_message_id is supplied and already recorded, return existing order
        if let Some(ref msg_id) = input.whatsapp_message_id {
            let clean_msg_id = msg_id.trim();
            if !clean_msg_id.is_empty() {
                let existing_order: Option<String> = conn
                    .query_row(
                        "SELECT id FROM customer_orders WHERE whatsapp_message_id = ?1 LIMIT 1",
                        params![clean_msg_id],
                        |r| r.get(0),
                    )
                    .ok();

                if let Some(order_id) = existing_order {
                    return self.get_order_detail_internal(conn, &order_id);
                }
            }
        }

        // 1. Resolve or create customer
        let existing_cust_id: Option<String> = conn
            .query_row(
                "SELECT id FROM customers WHERE phone = ?1 AND is_active = 1 LIMIT 1",
                params![normalized_phone],
                |r| r.get(0),
            )
            .ok();

        let now = format!("{:?}", SystemTime::now());
        let customer_id = match existing_cust_id {
            Some(id) => id,
            None => {
                let cust_name = input.customer_name.as_deref().unwrap_or("WhatsApp Customer").trim();
                let clean_name = if cust_name.is_empty() { "WhatsApp Customer" } else { cust_name };
                let new_id = format!(
                    "cust_wa_{}",
                    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
                );

                conn.execute(
                    "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
                     VALUES (?1, ?2, ?3, NULL, 0, 1, ?4, ?4)",
                    params![new_id, clean_name, normalized_phone, now],
                )?;

                // Record sync outbox event if sync table exists
                if crate::db::migration::table_exists(conn, "sync_outbox").unwrap_or(false) {
                    let _ = crate::sync::OutboxRepository::record_customer_mutation(
                        conn,
                        &new_id,
                        crate::sync::models::SyncOperation::Create,
                    );
                }

                new_id
            }
        };

        // 2. Resolve catalog products and authoritative prices
        let mut resolved_items = Vec::new();
        for item in &input.items {
            if item.quantity <= 0 {
                return Err(WhatsAppError::InvalidQuantity(
                    format!("Product '{}' quantity must be positive", item.product_id),
                ));
            }

            let prod = conn.query_row(
                "SELECT id, name, unit, selling_price_cents, is_active FROM products WHERE id = ?1",
                params![item.product_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?)),
            ).map_err(|_| WhatsAppError::ProductNotFound(item.product_id.clone()))?;

            if prod.4 != 1 {
                return Err(WhatsAppError::ProductInactive(item.product_id.clone()));
            }

            resolved_items.push((prod.0, prod.1, prod.2, prod.3, item.quantity));
        }

        // 3. Insert customer order and order items
        let order_id = format!(
            "ord_wa_{}",
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        );
        let order_number = generate_order_number(conn)
            .map_err(|e| WhatsAppError::DatabaseError(e.to_string()))?;

        let has_source_col = crate::db::migration::column_exists(conn, "customer_orders", "source")
            .unwrap_or(false);

        let notes_combined = match (&input.notes, &input.whatsapp_message_id) {
            (Some(n), Some(mid)) => Some(format!("{} [WhatsApp Msg: {}]", n.trim(), mid.trim())),
            (Some(n), None) => Some(n.trim().to_string()),
            (None, Some(mid)) => Some(format!("[WhatsApp Msg: {}]", mid.trim())),
            (None, None) => Some("[Channel: WHATSAPP]".to_string()),
        };

        if has_source_col {
            conn.execute(
                "INSERT INTO customer_orders (id, order_number, customer_id, status, converted_sale_id, notes, source, whatsapp_message_id, user_id, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 'DRAFT', NULL, ?4, 'WHATSAPP', ?5, ?6, ?7, ?7)",
                params![order_id, order_number, customer_id, notes_combined, input.whatsapp_message_id, user_id, now],
            )?;
        } else {
            conn.execute(
                "INSERT INTO customer_orders (id, order_number, customer_id, status, converted_sale_id, notes, user_id, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 'DRAFT', NULL, ?4, ?5, ?6, ?6)",
                params![order_id, order_number, customer_id, notes_combined, user_id, now],
            )?;
        }

        for (idx, (p_id, _name, _unit, price_cents, qty)) in resolved_items.iter().enumerate() {
            let item_id = format!("item_{}_{}", order_id, idx);
            conn.execute(
                "INSERT INTO customer_order_items (id, order_id, product_id, quantity, unit_price_cents, notes)
                 VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
                params![item_id, order_id, p_id, qty, price_cents],
            )?;
        }

        // Audit log
        let audit_id = format!(
            "audit_{}_{}",
            order_id,
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        );
        let _ = conn.execute(
            "INSERT INTO audit_logs (id, user_id, action, entity_type, entity_id, details, created_at)
             VALUES (?1, ?2, 'ORDER_CREATED_VIA_WHATSAPP', 'customer_orders', ?3, ?4, ?5)",
            params![
                audit_id,
                user_id,
                order_id,
                format!("Received WhatsApp draft order {} from {}", order_number, normalized_phone),
                now,
            ],
        );

        let detail = self.get_order_detail_internal(conn, &order_id)?;

        // Automatically generate persistent order notification (offline-first & idempotent)
        let _ = crate::notification::NotificationService::create_order_notification(conn, &detail);

        Ok(detail)
    }

    fn get_order_detail_internal(
        &self,
        conn: &Connection,
        order_id: &str,
    ) -> Result<CustomerOrderDetail, WhatsAppError> {
        let has_source_col = crate::db::migration::column_exists(conn, "customer_orders", "source")
            .unwrap_or(false);

        let (id, order_number, customer_id, customer_name, customer_phone, status, converted_sale_id, notes, user_id, user_name, created_at, updated_at, source, whatsapp_message_id) =
            if has_source_col {
                conn.query_row(
                    "SELECT o.id, o.order_number, o.customer_id, c.name, c.phone, o.status,
                            o.converted_sale_id, o.notes, o.user_id, u.username, o.created_at, o.updated_at,
                            o.source, o.whatsapp_message_id
                     FROM customer_orders o
                     LEFT JOIN customers c ON o.customer_id = c.id
                     LEFT JOIN users u ON o.user_id = u.id
                     WHERE o.id = ?1",
                    params![order_id],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, Option<String>>(2)?,
                            r.get::<_, Option<String>>(3)?,
                            r.get::<_, Option<String>>(4)?,
                            r.get::<_, String>(5)?,
                            r.get::<_, Option<String>>(6)?,
                            r.get::<_, Option<String>>(7)?,
                            r.get::<_, String>(8)?,
                            r.get::<_, Option<String>>(9)?,
                            r.get::<_, String>(10)?,
                            r.get::<_, String>(11)?,
                            r.get::<_, Option<String>>(12)?,
                            r.get::<_, Option<String>>(13)?,
                        ))
                    },
                )?
            } else {
                let row = conn.query_row(
                    "SELECT o.id, o.order_number, o.customer_id, c.name, c.phone, o.status,
                            o.converted_sale_id, o.notes, o.user_id, u.username, o.created_at, o.updated_at
                     FROM customer_orders o
                     LEFT JOIN customers c ON o.customer_id = c.id
                     LEFT JOIN users u ON o.user_id = u.id
                     WHERE o.id = ?1",
                    params![order_id],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, Option<String>>(2)?,
                            r.get::<_, Option<String>>(3)?,
                            r.get::<_, Option<String>>(4)?,
                            r.get::<_, String>(5)?,
                            r.get::<_, Option<String>>(6)?,
                            r.get::<_, Option<String>>(7)?,
                            r.get::<_, String>(8)?,
                            r.get::<_, Option<String>>(9)?,
                            r.get::<_, String>(10)?,
                            r.get::<_, String>(11)?,
                            None,
                            None,
                        ))
                    },
                )?;
                row
            };

        let mut items_stmt = conn.prepare(
            "SELECT oi.id, oi.order_id, oi.product_id, p.name, p.product_type, p.unit,
                    oi.quantity, oi.unit_price_cents,
                    (oi.quantity * oi.unit_price_cents / 1000) as line_total_cents,
                    COALESCE(i.current_quantity, 0) as available_stock,
                    oi.notes
             FROM customer_order_items oi
             JOIN products p ON oi.product_id = p.id
             LEFT JOIN inventory i ON p.id = i.product_id
             WHERE oi.order_id = ?1
             ORDER BY oi.id ASC",
        )?;

        let items_rows = items_stmt.query_map(params![order_id], |r| {
            Ok(CustomerOrderItemDetail {
                id: r.get(0)?,
                order_id: r.get(1)?,
                product_id: r.get(2)?,
                product_name: r.get(3)?,
                product_type: r.get(4)?,
                unit: r.get(5)?,
                quantity: r.get(6)?,
                unit_price_cents: r.get(7)?,
                line_total_cents: r.get(8)?,
                available_stock: r.get(9)?,
                notes: r.get(10)?,
            })
        })?;

        let mut items = Vec::new();
        let mut total_amount_cents: i64 = 0;
        for it in items_rows {
            let item = it?;
            total_amount_cents += item.line_total_cents;
            items.push(item);
        }

        Ok(CustomerOrderDetail {
            id,
            order_number,
            customer_id,
            customer_name,
            customer_phone,
            status,
            total_amount_cents,
            converted_sale_id,
            converted_sale_number: None,
            notes,
            source,
            whatsapp_message_id,
            user_id,
            user_name,
            items,
            created_at,
            updated_at,
        })
    }

    // ============================================================================================
    // 5. WEBHOOK VERIFICATION & HMAC VALIDATION
    // ============================================================================================

    pub fn verify_webhook(
        &self,
        expected_token: &str,
        query_mode: Option<&str>,
        query_token: Option<&str>,
        challenge: Option<&str>,
    ) -> Result<String, WhatsAppError> {
        if query_mode != Some("subscribe") {
            return Err(WhatsAppError::VerificationFailed);
        }

        if query_token != Some(expected_token) {
            return Err(WhatsAppError::VerificationFailed);
        }

        Ok(challenge.unwrap_or("").to_string())
    }

    pub fn verify_signature(
        &self,
        app_secret: &str,
        payload_bytes: &[u8],
        signature_header: Option<&str>,
    ) -> bool {
        let sig = match signature_header {
            Some(s) if !s.trim().is_empty() => s.trim(),
            _ => return false,
        };

        let expected_hash = compute_hmac_sha256(app_secret.as_bytes(), payload_bytes);
        let expected_hex = hex::encode(expected_hash);
        let expected_sig = format!("sha256={}", expected_hex);

        // Constant-time comparison
        constant_time_compare(sig.as_bytes(), expected_sig.as_bytes())
    }

    pub fn process_webhook(
        &self,
        conn: &Connection,
        default_user_id: &str,
        raw_body: &[u8],
        signature_header: Option<&str>,
    ) -> Result<WhatsAppWebhookResponse, WhatsAppError> {
        let config = self.get_config(conn)?;
        if !config.enabled {
            return Err(WhatsAppError::OrderingDisabled);
        }

        // Verify signature if app_secret is set
        let app_secret: Option<String> = conn
            .query_row(
                "SELECT value FROM system_metadata WHERE key = 'whatsapp_app_secret'",
                [],
                |r| r.get::<_, String>(0),
            )
            .ok()
            .filter(|s: &String| !s.trim().is_empty());

        if let Some(ref secret) = app_secret {
            if !self.verify_signature(secret, raw_body, signature_header) {
                return Err(WhatsAppError::InvalidSignature);
            }
        }

        // Parse Meta webhook payload
        let payload: MetaWebhookPayload = serde_json::from_slice(raw_body)?;

        let mut processed_order_id = None;
        let mut processed_order_number = None;
        let mut is_dup = false;

        if let Some(entries) = payload.entry {
            for entry in entries {
                if let Some(changes) = entry.changes {
                    for change in changes {
                        if let Some(val) = change.value {
                            let contacts = val.contacts.unwrap_or_default();
                            let messages = val.messages.unwrap_or_default();

                            for msg in messages {
                                let from_phone = msg.from.unwrap_or_default();
                                let msg_id = msg.id.unwrap_or_default();
                                let body_text = msg.text.and_then(|t| t.body).unwrap_or_default();

                                if from_phone.is_empty() || body_text.is_empty() {
                                    continue;
                                }

                                // Sender Name
                                let sender_name = contacts.iter()
                                    .find(|c| c.wa_id.as_deref() == Some(&from_phone))
                                    .and_then(|c| c.profile.as_ref())
                                    .and_then(|p| p.name.clone());

                                // Check for idempotency
                                if !msg_id.is_empty() {
                                    let existing: Option<(String, String)> = conn
                                        .query_row(
                                            "SELECT id, order_number FROM customer_orders WHERE whatsapp_message_id = ?1 LIMIT 1",
                                            params![msg_id],
                                            |r| Ok((r.get(0)?, r.get(1)?)),
                                        )
                                        .ok();

                                    if let Some((oid, onum)) = existing {
                                        processed_order_id = Some(oid);
                                        processed_order_number = Some(onum);
                                        is_dup = true;
                                        break;
                                    }
                                }

                                // Parse order text
                                let parse_res = self.parse_order_text(
                                    conn,
                                    &body_text,
                                    Some(&from_phone),
                                    sender_name.as_deref(),
                                )?;

                                if parse_res.items.is_empty() {
                                    continue;
                                }

                                let items_input: Vec<WhatsAppOrderItemInput> = parse_res.items.into_iter().map(|it| {
                                    WhatsAppOrderItemInput {
                                        product_id: it.product_id,
                                        product_name: Some(it.product_name),
                                        quantity: it.quantity,
                                    }
                                }).collect();

                                let order = self.create_order_from_whatsapp(
                                    conn,
                                    default_user_id,
                                    CreateOrderFromWhatsAppInput {
                                        message_text: Some(body_text),
                                        whatsapp_message_id: if msg_id.is_empty() { None } else { Some(msg_id) },
                                        customer_phone: parse_res.customer_phone.unwrap_or(from_phone),
                                        customer_name: parse_res.customer_name,
                                        items: items_input,
                                        notes: parse_res.notes,
                                    },
                                )?;

                                processed_order_id = Some(order.id);
                                processed_order_number = Some(order.order_number);
                            }
                        }
                    }
                }
            }
        }

        let ack = match (&processed_order_number, is_dup) {
            (Some(num), true) => format!(
                "Order request {} was already received and is awaiting merchant review.",
                num
            ),
            (Some(num), false) => format!(
                "Thank you! Your order request {} has been received by {}. We will review and confirm your order shortly.",
                num, config.display_name
            ),
            (None, _) => format!(
                "Message received by {}. No valid products were identified in the order request.",
                config.display_name
            ),
        };

        Ok(WhatsAppWebhookResponse {
            success: true,
            order_id: processed_order_id,
            order_number: processed_order_number,
            acknowledgement: ack,
            is_duplicate: is_dup,
        })
    }
}

// ================================================================================================
// HELPER FUNCTIONS
// ================================================================================================

fn id_end(line: &str, start: usize) -> usize {
    line[start..].find(']').map(|i| start + i).unwrap_or(line.len())
}

fn extract_leading_quantity(line: &str) -> Option<i64> {
    let mut num_str = String::new();
    for c in line.chars() {
        if c.is_ascii_digit() {
            num_str.push(c);
        } else if !num_str.is_empty() {
            break;
        } else if !c.is_whitespace() && c != '•' && c != '-' {
            break;
        }
    }
    if !num_str.is_empty() {
        if let Ok(qty) = num_str.parse::<i64>() {
            return Some(qty * 1000); // convert to milli-units
        }
    }
    None
}

fn extract_product_name_query(line: &str) -> String {
    let clean = line
        .trim_start_matches('•')
        .trim_start_matches('-')
        .trim();

    // Strip leading quantities e.g. "2x ", "2 ", "2 - "
    let mut parts: Vec<&str> = clean.split_whitespace().collect();
    if !parts.is_empty() {
        let first = parts[0];
        let first_clean = first.trim_end_matches('x').trim_end_matches('*').trim_end_matches(':');
        if first_clean.chars().all(|c| c.is_ascii_digit()) {
            parts.remove(0);
            if !parts.is_empty() && (parts[0] == "x" || parts[0] == "-" || parts[0] == ":") {
                parts.remove(0);
            }
        }
    }

    let joined = parts.join(" ");
    // Strip trailing prices e.g. "- ₹50.00" or "[ID:...]"
    let without_price = joined.split('-').next().unwrap_or(&joined).trim();
    let without_id = without_price.split('[').next().unwrap_or(without_price).trim();
    without_id.to_string()
}

pub fn compute_hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut key_block = [0u8; 64];
    if key.len() > 64 {
        let mut hasher = Sha256::new();
        hasher.update(key);
        let digest = hasher.finalize();
        key_block[..32].copy_from_slice(&digest);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }

    let mut o_key_pad = [0u8; 64];
    let mut i_key_pad = [0u8; 64];
    for i in 0..64 {
        o_key_pad[i] = key_block[i] ^ 0x5c;
        i_key_pad[i] = key_block[i] ^ 0x36;
    }

    let mut inner = Sha256::new();
    inner.update(&i_key_pad);
    inner.update(message);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(&o_key_pad);
    outer.update(&inner_hash);
    let result = outer.finalize();

    let mut out = [0u8; 32];
    out.copy_from_slice(&result);
    out
}

pub fn constant_time_compare(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn percent_encode(input: &str) -> String {
    let mut encoded = String::with_capacity(input.len() * 3);
    for b in input.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(b as char);
            }
            _ => {
                encoded.push_str(&format!("%{:02X}", b));
            }
        }
    }
    encoded
}
