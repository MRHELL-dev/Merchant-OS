use rusqlite::{params, Connection, Result};

pub const MIGRATION_VERSION_V1: &str = "0000_ordinary_skaar";
pub const MIGRATION_SQL_V1: &str = include_str!("../../../../../database/migrations/0000_ordinary_skaar.sql");

pub const MIGRATION_VERSION_V2: &str = "0001_build05_products_inventory";
pub const MIGRATION_SQL_V2: &str = include_str!("../../../../../database/migrations/0001_build05_products_inventory.sql");

pub const MIGRATION_VERSION_V3: &str = "0002_build01_identity_foundation";
pub const MIGRATION_SQL_V3: &str = include_str!("../../../../../database/migrations/0002_build01_identity_foundation.sql");

pub const MIGRATION_VERSION_V4: &str = "0003_build02_auth_sessions";
pub const MIGRATION_SQL_V4: &str = include_str!("../../../../../database/migrations/0003_build02_auth_sessions.sql");

pub const MIGRATION_VERSION_V5: &str = "0004_build03_device_authorization";
pub const MIGRATION_SQL_V5: &str = include_str!("../../../../../database/migrations/0004_build03_device_authorization.sql");

pub const MIGRATION_VERSION_V6: &str = "0005_build04_subscription_entitlement";
pub const MIGRATION_SQL_V6: &str = include_str!("../../../../../database/migrations/0005_build04_subscription_entitlement.sql");

pub const MIGRATION_VERSION_V7: &str = "0006_build05_license_foundation";
pub const MIGRATION_SQL_V7: &str = include_str!("../../../../../database/migrations/0006_build05_license_foundation.sql");

pub const MIGRATION_VERSION_V8: &str = "0007_build06a_cloud_account_foundation";
pub const MIGRATION_SQL_V8: &str = include_str!("../../../../../database/migrations/0007_build06a_cloud_account_foundation.sql");

pub const MIGRATION_VERSION_V9: &str = "0008_build06b_control_center";
pub const MIGRATION_SQL_V9: &str = include_str!("../../../../../database/migrations/0008_build06b_control_center.sql");

pub const MIGRATION_VERSION_V10: &str = "0009_build06c_cloud_sync";
pub const MIGRATION_SQL_V10: &str = include_str!("../../../../../database/migrations/0009_build06c_cloud_sync.sql");

pub const MIGRATION_VERSION_V11: &str = "0010_build06d_sync_worker";
pub const MIGRATION_SQL_V11: &str = include_str!("../../../../../database/migrations/0010_build06d_sync_worker.sql");

pub const MIGRATION_VERSION_V12: &str = "0011_step23_cloud_device_pairing";
pub const MIGRATION_SQL_V12: &str = include_str!("../../../../../database/migrations/0011_step23_cloud_device_pairing.sql");

pub const MIGRATION_VERSION_V13: &str = "0012_step23b4_user_challenge_binding";
pub const MIGRATION_SQL_V13: &str = include_str!("../../../../../database/migrations/0012_step23b4_user_challenge_binding.sql");

pub const MIGRATION_VERSION_V14: &str = "0013_step23b5_operator_auth";
pub const MIGRATION_SQL_V14: &str = include_str!("../../../../../database/migrations/0013_step23b5_operator_auth.sql");

pub const MIGRATION_VERSION_V15: &str = "0014_step24_whatsapp_ordering";
pub const MIGRATION_SQL_V15: &str = include_str!("../../../../../database/migrations/0014_step24_whatsapp_ordering.sql");

pub const MIGRATION_VERSION_V16: &str = "0015_step25_order_notifications";
pub const MIGRATION_SQL_V16: &str = include_str!("../../../../../database/migrations/0015_step25_order_notifications.sql");

pub const MIGRATION_VERSION_V17: &str = "0016_step26_platform_admin_security_hardening";
pub const MIGRATION_SQL_V17: &str = include_str!("../../../../../database/migrations/0016_step26_platform_admin_security_hardening.sql");

pub const MIGRATION_VERSION_V18: &str = "0017_step27_platform_admin_auth_hardening";
pub const MIGRATION_SQL_V18: &str = include_str!("../../../../../database/migrations/0017_step27_platform_admin_auth_hardening.sql");

pub const MIGRATION_VERSION_V19: &str = "0018_step28_mandatory_mfa_enforcement";
pub const MIGRATION_SQL_V19: &str = include_str!("../../../../../database/migrations/0018_step28_mandatory_mfa_enforcement.sql");

pub const MIGRATION_VERSION_V20: &str = "0019_step29_hash_recovery_tokens";
pub const MIGRATION_SQL_V20: &str = include_str!("../../../../../database/migrations/0019_step29_hash_recovery_tokens.sql");

pub const MIGRATION_VERSION_V21: &str = "0020_step30_recovery_mfa_hardening";
pub const MIGRATION_SQL_V21: &str = include_str!("../../../../../database/migrations/0020_step30_recovery_mfa_hardening.sql");

pub const SYNC_TABLES: &[&str] = &[
    "sync_outbox",
    "cloud_sync_events",
    "cloud_sync_cursors",
    "sync_conflicts",
    "sync_local_cursors",
    "cloud_customers",
];

pub const CLOUD_TABLES: &[&str] = &[
    "cloud_merchant_accounts",
    "cloud_businesses",
    "cloud_business_users",
    "cloud_devices",
    "cloud_sessions",
    "cloud_subscriptions",
    "cloud_audit_logs",
];

pub const CLOUD_DEVICE_PAIRING_TABLES: &[&str] = &[
    "cloud_bootstrap_challenges",
    "cloud_device_pairing_challenges",
    "cloud_auth_challenges",
];

pub const CONTROL_CENTER_TABLES: &[&str] = &[
    "platform_admins",
    "platform_admin_sessions",
    "platform_admin_recovery_codes",
    "platform_admin_passkeys",
    "platform_admin_totp",
    "platform_admin_pending_totp",
    "platform_admin_auth_challenges",
    "platform_admin_rate_limits",
    "platform_admin_recovery_mfa_challenges",
];

pub const IDENTITY_TABLES: &[&str] = &[
    "merchant_accounts",
    "devices",
    "business_users",
];

pub const AUTH_SESSION_TABLES: &[&str] = &[
    "otp_challenges",
    "auth_sessions",
];

pub const DEVICE_AUTH_TABLES: &[&str] = &[
    "pairing_requests",
    "device_access_entitlements",
];

pub const SUBSCRIPTION_TABLES: &[&str] = &[
    "subscription_plans",
    "subscriptions",
    "merchant_account_entitlements",
];

pub const LICENSE_TABLES: &[&str] = &[
    "license_grants",
    "license_activations",
];

pub const BASELINE_TABLES: &[&str] = &[
    "system_metadata",
    "businesses",
    "permissions",
    "users",
    "barcode_mappings",
    "categories",
    "products",
    "inventory",
    "stock_corrections",
    "stock_movements",
    "customer_ledger",
    "customers",
    "supplier_ledger",
    "suppliers",
    "customer_order_items",
    "customer_orders",
    "sale_items",
    "sales",
    "purchase_items",
    "purchases",
    "return_items",
    "returns",
    "expenses",
    "payments",
    "audit_logs",
];

/// Returns the mandatory core columns required for each baseline table.
fn get_required_columns_for_table(table_name: &str) -> &'static [&'static str] {
    match table_name {
        "system_metadata" => &["id", "key", "value", "updated_at"],
        "businesses" => &["id", "name", "phone", "address", "created_at", "updated_at"],
        "permissions" => &["id", "user_id", "feature_key", "is_enabled", "updated_at"],
        "users" => &["id", "username", "password_hash", "role", "created_at", "updated_at"],
        "barcode_mappings" => &["id", "product_id", "barcode", "created_at"],
        "categories" => &["id", "name", "slug", "created_at"],
        "products" => &["id", "name", "unit", "cost_price_cents", "selling_price_cents", "is_active", "created_at", "updated_at"],
        "inventory" => &["id", "product_id", "current_stock", "updated_at"],
        "stock_corrections" => &["id", "product_id", "previous_stock", "new_stock", "delta", "reason", "user_id", "created_at"],
        "stock_movements" => &["id", "product_id", "movement_type", "quantity", "reference_id", "user_id", "created_at"],
        "customer_ledger" => &["id", "customer_id", "transaction_type", "amount_cents", "balance_after_cents", "reference_id", "created_at"],
        "customers" => &["id", "name", "phone", "current_balance_cents", "created_at", "updated_at"],
        "supplier_ledger" => &["id", "supplier_id", "transaction_type", "amount_cents", "balance_after_cents", "reference_id", "created_at"],
        "suppliers" => &["id", "name", "phone", "current_outstanding_cents", "created_at", "updated_at"],
        "customer_order_items" => &["id", "order_id", "product_id", "quantity", "unit_price_cents"],
        "customer_orders" => &["id", "order_number", "status", "user_id", "created_at", "updated_at"],
        "sale_items" => &["id", "sale_id", "product_id", "quantity", "unit_price_cents", "cost_price_cents", "total_cents"],
        "sales" => &["id", "sale_number", "total_amount_cents", "paid_amount_cents", "credit_amount_cents", "payment_status", "user_id", "sale_date", "created_at"],
        "purchase_items" => &["id", "purchase_id", "product_id", "quantity", "unit_cost_cents", "total_cents"],
        "purchases" => &["id", "purchase_number", "total_amount_cents", "paid_amount_cents", "credit_amount_cents", "user_id", "purchase_date", "created_at"],
        "return_items" => &["id", "return_id", "product_id", "quantity", "unit_price_cents", "total_cents"],
        "returns" => &["id", "return_number", "return_type", "total_amount_cents", "reason", "admin_user_id", "created_at"],
        "expenses" => &["id", "expense_name", "amount_cents", "category", "expense_date", "user_id", "created_at"],
        "payments" => &["id", "payment_type", "related_entity_type", "related_entity_id", "amount_cents", "payment_method", "user_id", "created_at"],
        "audit_logs" => &["id", "user_id", "action", "entity_type", "entity_id", "created_at"],
        "merchant_accounts" => &["id", "mobile_number", "mobile_verified", "status", "created_at", "updated_at"],
        "devices" => &["id", "merchant_account_id", "device_type", "device_name", "status", "registered_at", "last_seen_at"],
        "business_users" => &["id", "user_id", "business_id", "role", "status", "created_at", "updated_at"],
        "otp_challenges" => &["id", "mobile_number", "otp_hash", "salt", "status", "attempts", "max_attempts", "expires_at", "created_at"],
        "auth_sessions" => &["id", "session_token_hash", "merchant_account_id", "device_id", "status", "created_at", "expires_at", "last_activity_at"],
        "pairing_requests" => &["id", "merchant_account_id", "pairing_pin_hash", "pairing_token_hash", "salt", "target_device_name", "target_device_type", "status", "attempts", "max_attempts", "expires_at", "created_at", "updated_at"],
        "device_access_entitlements" => &["id", "merchant_account_id", "device_id", "state", "source", "issued_at", "created_at", "updated_at"],
        "subscription_plans" => &["id", "code", "name", "is_active", "created_at", "updated_at"],
        "subscriptions" => &["id", "merchant_account_id", "plan_id", "status", "started_at", "created_at", "updated_at"],
        "merchant_account_entitlements" => &["id", "merchant_account_id", "state", "source", "granted_at", "created_at", "updated_at"],
        "license_grants" => &["id", "merchant_account_id", "subscription_id", "plan_code", "status", "payload", "signature", "created_at", "updated_at"],
        "license_activations" => &["id", "license_grant_id", "merchant_account_id", "device_id", "status", "activated_at", "created_at", "updated_at"],
        "sync_outbox" => &["id", "event_id", "merchant_account_id", "business_id", "device_id", "entity_type", "entity_id", "operation", "payload", "status", "retry_count", "created_at", "updated_at"],
        "cloud_sync_events" => &["cloud_sequence", "event_id", "merchant_account_id", "business_id", "device_id", "origin_device_id", "entity_type", "entity_id", "operation", "payload", "schema_version", "received_at"],
        "cloud_sync_cursors" => &["id", "merchant_account_id", "device_id", "last_synced_sequence", "updated_at"],
        "sync_conflicts" => &["id", "merchant_account_id", "business_id", "entity_type", "entity_id", "detected_at", "resolution_status"],
        "sync_local_cursors" => &["id", "merchant_account_id", "cursor_type", "last_sequence", "updated_at"],
        "cloud_customers" => &["id", "merchant_account_id", "business_id", "name", "created_at", "updated_at"],
        "platform_admin_recovery_codes" => &["id", "admin_id", "code_hash", "is_used", "created_at"],
        "platform_admin_passkeys" => &["id", "admin_id", "credential_id", "public_key", "algorithm", "sign_count", "device_name", "created_at"],
        "platform_admin_totp" => &["id", "admin_id", "secret_encrypted", "algorithm", "digits", "period", "is_confirmed", "last_used_timestep", "created_at", "updated_at"],
        "platform_admin_pending_totp" => &["id", "admin_id", "secret_encrypted", "algorithm", "digits", "period", "created_at", "expires_at"],
        "platform_admin_auth_challenges" => &["id", "challenge_token", "challenge_type", "rp_id", "origin", "expires_at", "is_used", "created_at"],
        "platform_admin_rate_limits" => &["id", "action_key", "attempt_count", "first_attempt_at", "last_attempt_at"],
        "platform_admin_recovery_mfa_challenges" => &["id", "admin_id", "challenge_token_hash", "expires_at", "is_used", "created_at"],
        _ => &[],
    }
}

/// Verifies that an existing table possesses all mandatory columns for schema compatibility.
pub fn check_table_compatibility(conn: &Connection, table_name: &str) -> std::result::Result<(), String> {
    let required = get_required_columns_for_table(table_name);
    if required.is_empty() {
        return Ok(());
    }
    let pragma_sql = format!("PRAGMA table_info(\"{}\")", table_name.replace('"', "\"\""));
    let mut stmt = conn.prepare(&pragma_sql).map_err(|e| e.to_string())?;
    let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
    let mut found_cols = std::collections::HashSet::new();
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let name: String = row.get(1).map_err(|e| e.to_string())?;
        found_cols.insert(name.to_lowercase());
    }
    for &col in required {
        if !found_cols.contains(&col.to_lowercase()) {
            return Err(format!(
                "Table '{}' exists but is incompatible with expected baseline schema: missing required column '{}'",
                table_name, col
            ));
        }
    }
    Ok(())
}

/// Checks if an index exists in sqlite_master.
pub fn index_exists(conn: &Connection, index_name: &str) -> Result<bool> {
    let mut stmt = conn.prepare("SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name = ?1")?;
    let count: i64 = stmt.query_row(params![index_name], |row| row.get(0))?;
    Ok(count > 0)
}

/// Checks if a column exists in a given table.
pub fn column_exists(conn: &Connection, table_name: &str, column_name: &str) -> Result<bool> {
    let pragma_sql = format!("PRAGMA table_info(\"{}\")", table_name.replace('"', "\"\""));
    let mut stmt = conn.prepare(&pragma_sql)?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(1)?;
        if name.eq_ignore_ascii_case(column_name) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Extracts the target table name from a CREATE TABLE DDL statement.
pub fn extract_create_table_name(statement: &str) -> Option<&str> {
    let s = statement.trim();
    let upper = s.to_uppercase();
    if upper.starts_with("CREATE TABLE") {
        let remainder = s["CREATE TABLE".len()..].trim();
        let remainder = if remainder.to_uppercase().starts_with("IF NOT EXISTS") {
            remainder["IF NOT EXISTS".len()..].trim()
        } else {
            remainder
        };
        if remainder.starts_with('`') {
            let end = remainder[1..].find('`')?;
            Some(&remainder[1..=end])
        } else if remainder.starts_with('"') {
            let end = remainder[1..].find('"')?;
            Some(&remainder[1..=end])
        } else {
            let end = remainder.find(|c: char| c.is_whitespace() || c == '(')?;
            Some(&remainder[..end])
        }
    } else {
        None
    }
}

/// Extracts the index name from a CREATE INDEX statement.
pub fn extract_create_index_name(statement: &str) -> Option<&str> {
    let s = statement.trim();
    let upper = s.to_uppercase();
    if upper.starts_with("CREATE INDEX") || upper.starts_with("CREATE UNIQUE INDEX") {
        let prefix_len = if upper.starts_with("CREATE UNIQUE INDEX") {
            "CREATE UNIQUE INDEX".len()
        } else {
            "CREATE INDEX".len()
        };
        let remainder = s[prefix_len..].trim();
        let remainder = if remainder.to_uppercase().starts_with("IF NOT EXISTS") {
            remainder["IF NOT EXISTS".len()..].trim()
        } else {
            remainder
        };
        if remainder.starts_with('`') {
            let end = remainder[1..].find('`')?;
            Some(&remainder[1..=end])
        } else if remainder.starts_with('"') {
            let end = remainder[1..].find('"')?;
            Some(&remainder[1..=end])
        } else {
            let end = remainder.find(|c: char| c.is_whitespace() || c == '(')?;
            Some(&remainder[..end])
        }
    } else {
        None
    }
}

/// Extracts (table_name, column_name) from an ALTER TABLE ... ADD [COLUMN] statement.
pub fn extract_alter_table_add_column(statement: &str) -> Option<(&str, &str)> {
    let s = statement.trim();
    let upper = s.to_uppercase();
    if upper.starts_with("ALTER TABLE") {
        let remainder = s["ALTER TABLE".len()..].trim();
        let (table_name, after_table) = if remainder.starts_with('`') {
            let end = remainder[1..].find('`')?;
            (&remainder[1..=end], remainder[end + 2..].trim())
        } else if remainder.starts_with('"') {
            let end = remainder[1..].find('"')?;
            (&remainder[1..=end], remainder[end + 2..].trim())
        } else {
            let end = remainder.find(char::is_whitespace)?;
            (&remainder[..end], remainder[end..].trim())
        };
        let upper_after = after_table.to_uppercase();
        if upper_after.starts_with("ADD") {
            let col_part = after_table["ADD".len()..].trim();
            let col_part = if col_part.to_uppercase().starts_with("COLUMN") {
                col_part["COLUMN".len()..].trim()
            } else {
                col_part
            };
            let col_name = if col_part.starts_with('`') {
                let end = col_part[1..].find('`')?;
                &col_part[1..=end]
            } else if col_part.starts_with('"') {
                let end = col_part[1..].find('"')?;
                &col_part[1..=end]
            } else {
                let end = col_part.find(char::is_whitespace)?;
                &col_part[..end]
            };
            Some((table_name, col_name))
        } else {
            None
        }
    } else {
        None
    }
}

pub fn apply_migration_if_needed(conn: &mut Connection, version: &str, sql: &str) -> Result<()> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM schema_migrations WHERE version = ?1",
        params![version],
        |row| row.get(0),
    )?;

    if count > 0 {
        return Ok(());
    }

    let tx = conn.transaction()?;

    for statement in sql.split("--> statement-breakpoint") {
        let trimmed = statement.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("CREATE TABLE `schema_migrations`")
            || trimmed.starts_with("CREATE UNIQUE INDEX `schema_migrations_version_unique`")
            || trimmed.starts_with("CREATE TABLE IF NOT EXISTS `schema_migrations`")
            || trimmed.starts_with("CREATE UNIQUE INDEX IF NOT EXISTS `schema_migrations_version_unique`")
        {
            continue;
        }

        // 1. Idempotent CREATE TABLE handling
        if let Some(table_name) = extract_create_table_name(trimmed) {
            if table_exists(&tx, table_name)? {
                // Table already exists! Verify compatibility with expected baseline.
                if let Err(incompat_msg) = check_table_compatibility(&tx, table_name) {
                    return Err(rusqlite::Error::ToSqlConversionFailure(Box::new(
                        std::io::Error::new(std::io::ErrorKind::InvalidData, incompat_msg),
                    )));
                }
                // Compatible! Preserve existing table & data, skip duplicate creation.
                continue;
            }
        }

        // 2. Idempotent CREATE INDEX handling
        if let Some(index_name) = extract_create_index_name(trimmed) {
            if index_exists(&tx, index_name)? {
                continue;
            }
        }

        // 3. Idempotent ALTER TABLE ... ADD COLUMN handling
        if let Some((table_name, col_name)) = extract_alter_table_add_column(trimmed) {
            if table_exists(&tx, table_name)? && column_exists(&tx, table_name, col_name)? {
                continue;
            }
        }

        tx.execute_batch(trimmed)?;
    }

    let now = format!("{:?}", std::time::SystemTime::now());
    let checksum = format!("len:{}", sql.len());
    tx.execute(
        "INSERT INTO schema_migrations (version, applied_at, checksum) VALUES (?1, ?2, ?3)",
        params![version, now, checksum],
    )?;

    tx.commit()?;
    println!("[Merchant OS] Successfully applied migration: {}", version);
    Ok(())
}

/// Ensures the schema_migrations table exists and applies unapplied migrations in order.
pub fn run_migrations(conn: &mut Connection) -> Result<()> {
    // 1. Ensure schema_migrations table exists
    conn.execute(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
            version TEXT NOT NULL UNIQUE,
            applied_at TEXT NOT NULL,
            checksum TEXT NOT NULL
        );",
        [],
    )?;

    // 2. Apply V1 migration if needed
    apply_migration_if_needed(conn, MIGRATION_VERSION_V1, MIGRATION_SQL_V1)?;

    let now = format!("{:?}", std::time::SystemTime::now());

    // 3. Apply V2 migration if needed
    apply_migration_if_needed(conn, MIGRATION_VERSION_V2, MIGRATION_SQL_V2)?;

    // 4. Ensure foundation metadata is seeded if not present
    conn.execute(
        "INSERT INTO system_metadata (key, value, updated_at)
         VALUES ('system_status', 'ONLINE', ?1)
         ON CONFLICT(key) DO NOTHING",
        params![now],
    )?;

    // 5. Apply V15 WhatsApp Ordering migration if customer_orders table exists
    if table_exists(conn, "customer_orders")? {
        apply_migration_if_needed(conn, MIGRATION_VERSION_V15, MIGRATION_SQL_V15)?;
    }

    // 6. Apply V16 Order Notifications migration
    apply_migration_if_needed(conn, MIGRATION_VERSION_V16, MIGRATION_SQL_V16)?;

    Ok(())
}

/// Applies baseline migrations (V1, V2) followed by Merchant OS 2.0 Identity Foundation migration (V3).
/// Fully deterministic and idempotent. Preserves existing business and transactional data.
pub fn run_identity_migrations(conn: &mut Connection) -> Result<()> {
    // 1. Ensure baseline V1 & V2 are applied first
    run_migrations(conn)?;

    // 2. Apply V3 Identity Foundation migration
    apply_migration_if_needed(conn, MIGRATION_VERSION_V3, MIGRATION_SQL_V3)?;

    Ok(())
}

/// Applies baseline (V1, V2), identity (V3), and authentication & session (V4) migrations.
/// Fully deterministic and idempotent. Preserves existing business and transactional data.
pub fn run_auth_session_migrations(conn: &mut Connection) -> Result<()> {
    // 1. Ensure baseline and identity V3 migrations are run first
    run_identity_migrations(conn)?;

    // 2. Apply V4 Auth Sessions migration
    apply_migration_if_needed(conn, MIGRATION_VERSION_V4, MIGRATION_SQL_V4)?;

    Ok(())
}

/// Applies baseline (V1, V2), identity (V3), authentication & session (V4), and device authorization (V5) migrations.
/// Fully deterministic and idempotent. Preserves existing business, identity, session, and transactional data.
pub fn run_device_auth_migrations(conn: &mut Connection) -> Result<()> {
    // 1. Ensure baseline, identity V3, and auth session V4 migrations are run first
    run_auth_session_migrations(conn)?;

    // 2. Apply V5 Device Authorization & Entitlement Foundation migration
    apply_migration_if_needed(conn, MIGRATION_VERSION_V5, MIGRATION_SQL_V5)?;

    Ok(())
}

/// Applies baseline (V1, V2), identity (V3), auth session (V4), device authorization (V5),
/// and subscription & entitlement foundation (V6) migrations.
/// Fully deterministic and idempotent. Preserves all existing business and transaction data.
pub fn run_subscription_migrations(conn: &mut Connection) -> Result<()> {
    // 1. Ensure prior migrations through V5 are applied first
    run_device_auth_migrations(conn)?;

    // 2. Apply V6 Subscription & Entitlement Foundation migration
    apply_migration_if_needed(conn, MIGRATION_VERSION_V6, MIGRATION_SQL_V6)?;

    Ok(())
}

/// Applies baseline (V1, V2), identity (V3), auth session (V4), device authorization (V5),
/// subscription & entitlement foundation (V6), and license & offline activation foundation (V7) migrations.
/// Fully deterministic and idempotent. Preserves all existing business, identity, and subscription data.
pub fn run_license_migrations(conn: &mut Connection) -> Result<()> {
    // 1. Ensure prior migrations through V6 are applied first
    run_subscription_migrations(conn)?;

    // 2. Apply V7 License Key & Offline Activation Foundation migration
    apply_migration_if_needed(conn, MIGRATION_VERSION_V7, MIGRATION_SQL_V7)?;

    Ok(())
}

/// Applies baseline (V1, V2), identity (V3), auth session (V4), device authorization (V5),
/// subscription & entitlement foundation (V6), license foundation (V7),
/// and cloud account backend foundation (V8) migrations.
/// Fully deterministic and idempotent. Preserves all existing business, identity, subscription, and license data.
pub fn run_cloud_migrations(conn: &mut Connection) -> Result<()> {
    // 1. Ensure prior migrations through V7 are applied first
    run_license_migrations(conn)?;

    // 2. Apply V8 Cloud Account Backend Foundation migration
    apply_migration_if_needed(conn, MIGRATION_VERSION_V8, MIGRATION_SQL_V8)?;

    Ok(())
}

/// Applies baseline (V1, V2), identity (V3), auth session (V4), device authorization (V5),
/// subscription & entitlement foundation (V6), license foundation (V7),
/// cloud account backend foundation (V8), and Control Center platform admin foundation (V9) migrations.
/// Fully deterministic and idempotent. Preserves all existing business, identity, subscription, license, and cloud data.
pub fn run_control_center_migrations(conn: &mut Connection) -> Result<()> {
    // 1. Ensure prior migrations through V8 are applied first
    run_cloud_migrations(conn)?;

    // 2. Apply V9 Control Center migration
    apply_migration_if_needed(conn, MIGRATION_VERSION_V9, MIGRATION_SQL_V9)?;

    // 3. Apply V17 Platform Admin Security Hardening migration
    apply_migration_if_needed(conn, MIGRATION_VERSION_V17, MIGRATION_SQL_V17)?;

    // 4. Apply V18 Platform Admin Authentication Hardening migration
    apply_migration_if_needed(conn, MIGRATION_VERSION_V18, MIGRATION_SQL_V18)?;

    // 5. Apply V19 Mandatory MFA Enforcement migration (restricted recovery MFA re-enrollment challenges)
    apply_migration_if_needed(conn, MIGRATION_VERSION_V19, MIGRATION_SQL_V19)?;

    // 6. Apply V20 AUD-H3 migration (invalidate & scrub any legacy unhashed Step 1 recovery tokens)
    apply_migration_if_needed(conn, MIGRATION_VERSION_V20, MIGRATION_SQL_V20)?;

    // 7. Apply V21 AUD-M1 migration (recovery factor revocation & isolated pending TOTP storage)
    apply_migration_if_needed(conn, MIGRATION_VERSION_V21, MIGRATION_SQL_V21)?;

    Ok(())
}

/// Applies baseline (V1, V2), identity (V3), auth session (V4), device authorization (V5),
/// subscription & entitlement foundation (V6), license foundation (V7), cloud backend (V8),
/// Control Center platform admin (V9), Cloud Sync Foundation (V10), and Sync Worker (V11) migrations.
/// Fully deterministic and idempotent. Preserves all existing business, identity, subscription, license, and cloud data.
pub fn run_sync_migrations(conn: &mut Connection) -> Result<()> {
    // 1. Ensure prior migrations through V9 are applied first
    run_control_center_migrations(conn)?;

    // 2. Apply V10 Cloud Sync Foundation migration
    apply_migration_if_needed(conn, MIGRATION_VERSION_V10, MIGRATION_SQL_V10)?;

    // 3. Apply V11 Sync Worker & Retry Engine migration
    apply_migration_if_needed(conn, MIGRATION_VERSION_V11, MIGRATION_SQL_V11)?;

    // 4. Apply V12 Cloud Device Pairing & Enrollment Foundation migration
    apply_migration_if_needed(conn, MIGRATION_VERSION_V12, MIGRATION_SQL_V12)?;

    // 5. Apply V13 User Identity Challenge Binding & Device Role Enforcement migration
    apply_migration_if_needed(conn, MIGRATION_VERSION_V13, MIGRATION_SQL_V13)?;

    // 6. Apply V14 Hybrid Operator Authentication Foundation migration
    apply_migration_if_needed(conn, MIGRATION_VERSION_V14, MIGRATION_SQL_V14)?;

    // 7. Apply V15 WhatsApp Ordering Foundation migration
    apply_migration_if_needed(conn, MIGRATION_VERSION_V15, MIGRATION_SQL_V15)?;

    // 8. Apply V16 Order Notifications migration
    apply_migration_if_needed(conn, MIGRATION_VERSION_V16, MIGRATION_SQL_V16)?;

    Ok(())
}

/// Explicit alias for applying all migrations up to BUILD 06D sync worker.
pub fn run_sync_worker_migrations(conn: &mut Connection) -> Result<()> {
    run_sync_migrations(conn)
}

/// Explicit alias for applying all migrations up to Stage 2.3A Cloud Device Pairing Foundation.
pub fn run_cloud_device_pairing_migrations(conn: &mut Connection) -> Result<()> {
    run_sync_migrations(conn)
}

/// Bridges a legacy pre-identity desktop database (created before V3 `merchant_accounts` existed)
/// to an active `merchant_accounts` record and `LEGACY_ACCESS` entitlement on first upgrade.
/// Does nothing on fresh databases (where `businesses` is empty) or already-bridged databases.
pub fn bridge_legacy_business_account_if_needed(conn: &mut Connection) -> Result<()> {
    if !table_exists(conn, "merchant_accounts")?
        || !table_exists(conn, "subscriptions")?
        || !table_exists(conn, "merchant_account_entitlements")?
    {
        return Ok(());
    }

    let acct_count: i64 =
        conn.query_row("SELECT COUNT(*) FROM merchant_accounts", [], |r| r.get(0))?;
    if acct_count > 0 {
        return Ok(());
    }

    let legacy_biz: Option<(String, String, String)> = match conn.query_row(
        "SELECT id, phone, created_at FROM businesses WHERE merchant_account_id IS NULL ORDER BY created_at ASC LIMIT 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ) {
        Ok(row) => Some(row),
        Err(rusqlite::Error::QueryReturnedNoRows) => None,
        Err(e) => return Err(e),
    };

    let Some((biz_id, biz_phone, biz_created_at)) = legacy_biz else {
        return Ok(());
    };

    let has_legacy_plan: i64 = conn.query_row(
        "SELECT COUNT(*) FROM subscription_plans WHERE id = 'plan_legacy'",
        [],
        |r| r.get(0),
    )?;
    if has_legacy_plan == 0 {
        return Ok(());
    }

    let norm_phone = crate::identity::models::normalize_mobile_number(&biz_phone)
        .unwrap_or_else(|_| biz_phone.clone());
    let acct_id = format!("cma_legacy_{}", biz_id);
    let sub_id = format!("sub_legacy_{}", acct_id);
    let ent_id = format!("acct_ent_{}", sub_id);

    let tx = conn.transaction()?;

    tx.execute(
        "INSERT OR IGNORE INTO merchant_accounts (id, mobile_number, mobile_verified, status, created_at, updated_at)
         VALUES (?1, ?2, 1, 'ACTIVE', ?3, ?3)",
        params![acct_id, norm_phone, biz_created_at],
    )?;

    tx.execute(
        "UPDATE businesses SET merchant_account_id = ?1 WHERE id = ?2 AND merchant_account_id IS NULL",
        params![acct_id, biz_id],
    )?;

    if let Ok(admin_id) = tx.query_row(
        "SELECT id FROM users WHERE role = 'ADMIN' ORDER BY created_at ASC LIMIT 1",
        [],
        |r| r.get::<_, String>(0),
    ) {
        let bu_id = format!("bu_{}", admin_id);
        tx.execute(
            "INSERT INTO business_users (id, user_id, business_id, role, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'OWNER', 'ACTIVE', ?4, ?4)
             ON CONFLICT(business_id, user_id) DO NOTHING",
            params![bu_id, admin_id, biz_id, biz_created_at],
        )?;
    }

    tx.execute(
        "INSERT OR IGNORE INTO subscriptions (id, merchant_account_id, plan_id, status, started_at, expires_at, created_at, updated_at)
         VALUES (?1, ?2, 'plan_legacy', 'ACTIVE', ?3, NULL, ?3, ?3)",
        params![sub_id, acct_id, biz_created_at],
    )?;

    tx.execute(
        "INSERT OR IGNORE INTO merchant_account_entitlements (id, merchant_account_id, subscription_id, state, source, granted_at, expires_at, created_at, updated_at)
         VALUES (?1, ?2, ?3, 'ACTIVE', 'SUBSCRIPTION', ?4, NULL, ?4, ?4)",
        params![ent_id, acct_id, sub_id, biz_created_at],
    )?;

    if table_exists(&tx, "license_grants")? {
        let lic_id = format!("lic_legacy_{}", sub_id);
        let payload = format!(
            "v=1|id={}|merchant={}|sub={}|plan=LEGACY_ACCESS|valid_from={}|expires_at=|limit=9999|mode=ACCOUNT_LEVEL",
            lic_id, acct_id, sub_id, biz_created_at
        );
        tx.execute(
            "INSERT OR IGNORE INTO license_grants
             (id, merchant_account_id, subscription_id, plan_code, issued_at, valid_from, expires_at, device_limit, device_binding_mode, status, payload, signature, license_version, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'LEGACY_ACCESS', ?4, ?4, NULL, 9999, 'ACCOUNT_LEVEL', 'ACTIVE', ?5, 'LEGACY_COMPATIBILITY_SIGNATURE', 1, ?4, ?4)",
            params![lic_id, acct_id, sub_id, biz_created_at, payload],
        )?;
    }

    tx.commit()?;
    Ok(())
}

/// All migration version identifiers supported by this build of Merchant OS.
/// Used by backup validation to reject unknown or future-version databases safely.
pub const KNOWN_MIGRATION_VERSIONS: &[&str] = &[
    MIGRATION_VERSION_V1,
    MIGRATION_VERSION_V2,
    MIGRATION_VERSION_V3,
    MIGRATION_VERSION_V4,
    MIGRATION_VERSION_V5,
    MIGRATION_VERSION_V6,
    MIGRATION_VERSION_V7,
    MIGRATION_VERSION_V8,
    MIGRATION_VERSION_V9,
    MIGRATION_VERSION_V10,
    MIGRATION_VERSION_V11,
    MIGRATION_VERSION_V12,
    MIGRATION_VERSION_V13,
    MIGRATION_VERSION_V14,
    MIGRATION_VERSION_V15,
    MIGRATION_VERSION_V16,
    MIGRATION_VERSION_V17,
    MIGRATION_VERSION_V18,
    MIGRATION_VERSION_V19,
    MIGRATION_VERSION_V20,
    MIGRATION_VERSION_V21,
];

/// Returns true if `version` is recognized by this build of Merchant OS.
pub fn is_known_migration_version(version: &str) -> bool {
    KNOWN_MIGRATION_VERSIONS.contains(&version)
}

/// Helper to check if a specific table exists in the database.
pub fn table_exists(conn: &Connection, table_name: &str) -> Result<bool> {
    let mut stmt = conn.prepare(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name = ?1",
    )?;
    let count: i64 = stmt.query_row(params![table_name], |row| row.get(0))?;
    Ok(count > 0)
}

/// Helper to get a sorted list of all user tables in the database.
pub fn get_all_tables(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name ASC",
    )?;
    let rows = stmt.query_map([], |row| row.get(0))?;
    let mut tables = Vec::new();
    for table in rows {
        tables.push(table?);
    }
    Ok(tables)
}
