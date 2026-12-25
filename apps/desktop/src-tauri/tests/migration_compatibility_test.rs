use desktop_lib::db::migration::{self, run_migrations, BASELINE_TABLES};
use desktop_lib::db::DatabaseManager;
use rusqlite::Connection;
use std::fs;

// ================================================================================================
// TEST 1: FRESH EMPTY DATABASE -> MIGRATION SUCCEEDS
// ================================================================================================
#[test]
fn test_migration_fresh_empty_database() {
    let mut conn = Connection::open_in_memory().expect("Failed to open in-memory DB");

    // 1. Initial state: zero user tables
    let initial_tables = migration::get_all_tables(&conn).expect("Failed to list tables");
    assert!(initial_tables.is_empty(), "Fresh database must have no user tables");

    // 2. Run migrations
    run_migrations(&mut conn).expect("Fresh migration must succeed");

    // 3. Verify all 25 baseline tables plus notifications and schema_migrations exist
    let tables_after = migration::get_all_tables(&conn).expect("Failed to list tables");
    assert_eq!(tables_after.len(), 27, "Expected exactly 27 tables in migrated schema");

    for &tbl in BASELINE_TABLES {
        assert!(tables_after.contains(&tbl.to_string()), "Missing baseline table: {}", tbl);
    }
    assert!(tables_after.contains(&"schema_migrations".to_string()));
    assert!(tables_after.contains(&"notifications".to_string()));

    // 4. Verify migration ledger records
    let mut stmt = conn.prepare("SELECT version FROM schema_migrations ORDER BY id ASC").unwrap();
    let recorded_versions: Vec<String> = stmt
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();

    assert_eq!(recorded_versions, vec![
        "0000_ordinary_skaar",
        "0001_build05_products_inventory",
        "0014_step24_whatsapp_ordering",
        "0015_step25_order_notifications",
    ]);
}

// ================================================================================================
// TEST 2: MIGRATION RUN TWICE -> SUCCEEDS / FULLY IDEMPOTENT
// ================================================================================================
#[test]
fn test_migration_run_twice_idempotency() {
    let mut conn = Connection::open_in_memory().expect("Failed to open in-memory DB");

    // Run 1
    run_migrations(&mut conn).expect("First migration run must succeed");
    let tables_run1 = migration::get_all_tables(&conn).expect("Failed to list tables");

    // Run 2
    run_migrations(&mut conn).expect("Second migration run must succeed without error");
    let tables_run2 = migration::get_all_tables(&conn).expect("Failed to list tables");

    assert_eq!(tables_run1, tables_run2, "Schema must remain identical after repeated migration runs");

    // Verify ledger count is exactly 4 (no duplicate version rows)
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 4, "Must not duplicate migration ledger records");
}

// ================================================================================================
// TEST 3: EXISTING COMPATIBLE PROTOTYPE DATABASE -> MIGRATION SUCCEEDS & RECORDS BASELINE
// ================================================================================================
#[test]
fn test_migration_existing_compatible_prototype_reconciliation() {
    let mut conn = Connection::open_in_memory().expect("Failed to open in-memory DB");

    // Simulate an older prototype DB where schema_migrations table was created,
    // and baseline tables exist, but '0000_ordinary_skaar' was NOT recorded in ledger.
    conn.execute(
        "CREATE TABLE schema_migrations (
            id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
            version TEXT NOT NULL UNIQUE,
            applied_at TEXT NOT NULL,
            checksum TEXT NOT NULL
        );",
        [],
    ).unwrap();

    // Create system_metadata as in the pre-migration prototype
    conn.execute(
        "CREATE TABLE system_metadata (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            key TEXT NOT NULL UNIQUE,
            value TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );",
        [],
    ).unwrap();

    conn.execute(
        "INSERT INTO system_metadata (key, value, updated_at) VALUES ('system_status', 'ONLINE', '2026-09-13T10:00:00Z')",
        [],
    ).unwrap();

    // Ledger has 0 rows currently
    let pre_count: i64 = conn.query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0)).unwrap();
    assert_eq!(pre_count, 0);

    // Run migrations: must reconcile baseline, not crash on CREATE TABLE system_metadata,
    // create the rest of baseline tables, and record migration.
    run_migrations(&mut conn).expect("Reconciliation migration must succeed");

    // Verify system_metadata data was preserved
    let status_val: String = conn.query_row(
        "SELECT value FROM system_metadata WHERE key = 'system_status'",
        [],
        |r| r.get(0),
    ).expect("Existing data in system_metadata must be preserved");
    assert_eq!(status_val, "ONLINE");

    // Verify all 27 tables exist
    let tables = migration::get_all_tables(&conn).unwrap();
    assert_eq!(tables.len(), 27);
    assert!(tables.contains(&"notifications".to_string()));

    // Verify 0000_ordinary_skaar is recorded
    let v1_recorded: i64 = conn.query_row(
        "SELECT COUNT(*) FROM schema_migrations WHERE version = '0000_ordinary_skaar'",
        [],
        |r| r.get(0),
    ).unwrap();
    assert_eq!(v1_recorded, 1, "0000_ordinary_skaar must now be recorded in ledger");
}

// ================================================================================================
// TEST 4: EXISTING COMPATIBLE DATABASE WITH ACTUAL SAMPLE DATA -> DATA UNCHANGED
// ================================================================================================
#[test]
fn test_migration_existing_compatible_database_with_sample_data() {
    let mut conn = Connection::open_in_memory().expect("Failed to open in-memory DB");

    // Create system_metadata with multiple rows before migration
    conn.execute(
        "CREATE TABLE system_metadata (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            key TEXT NOT NULL UNIQUE,
            value TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );",
        [],
    ).unwrap();

    conn.execute(
        "INSERT INTO system_metadata (key, value, updated_at) VALUES
            ('business_profile_onboarded', 'true', '2026-09-14T12:00:00Z'),
            ('backup_auto_enabled', 'false', '2026-09-14T12:00:00Z'),
            ('system_status', 'ONLINE', '2026-09-14T12:00:00Z')",
        [],
    ).unwrap();

    // Run migrations
    run_migrations(&mut conn).expect("Migration must preserve existing database data");

    // Assert all 3 pre-existing records remain untouched
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM system_metadata WHERE key IN ('business_profile_onboarded', 'backup_auto_enabled', 'system_status')",
        [],
        |r| r.get(0),
    ).unwrap();
    assert_eq!(count, 3, "All original records must be preserved exactly");

    let val: String = conn.query_row(
        "SELECT value FROM system_metadata WHERE key = 'business_profile_onboarded'",
        [],
        |r| r.get(0),
    ).unwrap();
    assert_eq!(val, "true");
}

// ================================================================================================
// TEST 5: INCOMPATIBLE/PARTIAL DATABASE -> FAILS SAFELY, NO DESTRUCTIVE MODIFICATION
// ================================================================================================
#[test]
fn test_migration_incompatible_database_fails_safely() {
    let mut conn = Connection::open_in_memory().expect("Failed to open in-memory DB");

    // Create an incompatible table: 'system_metadata' is missing 'key' and 'value' columns
    conn.execute(
        "CREATE TABLE system_metadata (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            wrong_column TEXT NOT NULL
        );",
        [],
    ).unwrap();

    conn.execute(
        "INSERT INTO system_metadata (wrong_column) VALUES ('critical_legacy_data')",
        [],
    ).unwrap();

    // Migration must fail with an incompatibility error
    let result = run_migrations(&mut conn);
    assert!(result.is_err(), "Migration must fail when encountering an incompatible table schema");

    // Verify legacy data and table were NOT destroyed or dropped
    let legacy_val: String = conn.query_row(
        "SELECT wrong_column FROM system_metadata WHERE id = 1",
        [],
        |r| r.get(0),
    ).expect("Existing table and data must not be destroyed on migration failure");
    assert_eq!(legacy_val, "critical_legacy_data");

    // Verify migration was NOT marked as applied in ledger
    let has_ledger = migration::table_exists(&conn, "schema_migrations").unwrap_or(false);
    if has_ledger {
        let v1_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM schema_migrations WHERE version = '0000_ordinary_skaar'",
            [],
            |r| r.get(0),
        ).unwrap_or(0);
        assert_eq!(v1_count, 0, "Failed migration must not record itself as applied");
    }
}

// ================================================================================================
// TEST 6: SUBSEQUENT MIGRATIONS EXECUTE CORRECTLY AFTER BASELINE RECONCILIATION
// ================================================================================================
#[test]
fn test_subsequent_migrations_execute_after_baseline_reconciliation() {
    let mut conn = Connection::open_in_memory().expect("Failed to open in-memory DB");

    // Baseline system_metadata pre-exists
    conn.execute(
        "CREATE TABLE system_metadata (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            key TEXT NOT NULL UNIQUE,
            value TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );",
        [],
    ).unwrap();

    // Run migrations (reconciles V1, then applies V2)
    run_migrations(&mut conn).expect("Full migration chain must succeed");

    // Verify V2 changes are present: products table has business_id column
    assert!(
        migration::column_exists(&conn, "products", "business_id").unwrap(),
        "V2 column 'business_id' must exist on products table"
    );
    assert!(
        migration::column_exists(&conn, "products", "product_type").unwrap(),
        "V2 column 'product_type' must exist on products table"
    );
    assert!(
        migration::column_exists(&conn, "products", "min_stock_level").unwrap(),
        "V2 column 'min_stock_level' must exist on products table"
    );

    // Verify both V1 and V2 are in ledger
    let v2_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM schema_migrations WHERE version = '0001_build05_products_inventory'",
        [],
        |r| r.get(0),
    ).unwrap();
    assert_eq!(v2_count, 1, "V2 migration must be recorded in ledger");
}

// ================================================================================================
// TEST 7: REOPENING MIGRATED DATABASE -> SUCCEEDS WITHOUT DUPLICATE BASELINE CREATION
// ================================================================================================
#[test]
fn test_reopening_migrated_database_live() {
    let temp_dir = std::env::temp_dir().join(format!("merchant_os_reopen_test_{}", std::process::id()));
    let db_path = temp_dir.join("test_reopen.db");

    // 1. Initial open and migration
    {
        let db1 = DatabaseManager::open(&db_path).expect("First open must succeed");
        assert!(db1.verify_connection().unwrap());
        assert_eq!(db1.count_tables().unwrap(), 27);
    }

    // 2. Reopen the database from disk
    {
        let db2 = DatabaseManager::open(&db_path).expect("Reopening must succeed cleanly without crash");
        assert!(db2.verify_connection().unwrap());
        assert_eq!(db2.count_tables().unwrap(), 27);

        let table_names = db2.get_table_names().unwrap();
        assert!(table_names.contains(&"notifications".to_string()));
        for &tbl in BASELINE_TABLES {
            assert!(table_names.contains(&tbl.to_string()));
        }
    }

    // Cleanup
    let _ = fs::remove_dir_all(temp_dir);
}
