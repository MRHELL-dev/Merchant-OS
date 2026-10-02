use rusqlite::{params, Connection, Result};

pub const MIGRATION_VERSION_V1: &str = "0000_ordinary_skaar";
pub const MIGRATION_SQL_V1: &str = include_str!("../../../../../database/migrations/0000_ordinary_skaar.sql");

pub const MIGRATION_VERSION_V2: &str = "0001_build05_products_inventory";
pub const MIGRATION_SQL_V2: &str = include_str!("../../../../../database/migrations/0001_build05_products_inventory.sql");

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

fn apply_migration_if_needed(conn: &mut Connection, version: &str, sql: &str) -> Result<()> {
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

    Ok(())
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
