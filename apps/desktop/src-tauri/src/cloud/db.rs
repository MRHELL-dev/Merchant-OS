use crate::db::migration;
use rusqlite::{Connection, Result as RusqliteResult};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Authoritative database manager for the Merchant OS Cloud Service.
///
/// Architecture Boundary:
/// - Maintains its own dedicated database connection pool / handle.
/// - Strictly isolated from the desktop application's local SQLite database.
/// - The cloud service never accesses or mutates local desktop shop data directly.
pub struct CloudDatabaseManager {
    conn: Mutex<Connection>,
    db_path: Option<PathBuf>,
}

impl CloudDatabaseManager {
    /// Opens or creates a dedicated cloud SQLite database at the specified path.
    /// Configures WAL mode, busy timeout, foreign keys, and runs cloud migrations idempotently.
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self, String> {
        let path_ref = path.as_ref();

        if let Some(parent) = path_ref.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!("Failed to create cloud database directory: {}", e)
                })?;
            }
        }

        let mut conn = Connection::open(path_ref).map_err(|e| {
            format!("Failed to open cloud database file at {:?}: {}", path_ref, e)
        })?;

        Self::configure_connection(&conn).map_err(|e| {
            format!("Failed to configure cloud database connection pragmas: {}", e)
        })?;

        // Run full sync & cloud migrations idempotently (Migrations 0000 - 0010)
        migration::run_sync_migrations(&mut conn).map_err(|e| {
            format!("Failed to execute cloud database migrations: {}", e)
        })?;

        Ok(Self {
            conn: Mutex::new(conn),
            db_path: Some(path_ref.to_path_buf()),
        })
    }

    /// Opens an in-memory cloud database for testing and ephemeral validation.
    pub fn open_in_memory() -> Result<Self, String> {
        let mut conn = Connection::open_in_memory().map_err(|e| {
            format!("Failed to open in-memory cloud database: {}", e)
        })?;

        Self::configure_connection(&conn).map_err(|e| {
            format!("Failed to configure in-memory cloud database pragmas: {}", e)
        })?;

        migration::run_sync_migrations(&mut conn).map_err(|e| {
            format!("Failed to execute cloud database migrations in-memory: {}", e)
        })?;

        Ok(Self {
            conn: Mutex::new(conn),
            db_path: None,
        })
    }

    /// Applies runtime SQLite pragmas suitable for cloud concurrent read/write workloads.
    fn configure_connection(conn: &Connection) -> RusqliteResult<()> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        Ok(())
    }

    /// Provides access to the connection for executing cloud service operations.
    pub fn with_connection<F, T>(&self, f: F) -> Result<T, String>
    where
        F: FnOnce(&mut Connection) -> Result<T, String>,
    {
        let mut conn = self.conn.lock().map_err(|e| {
            format!("Cloud database lock poisoned: {}", e)
        })?;
        f(&mut conn)
    }

    /// Checks cloud database readiness by executing a lightweight connectivity query.
    pub fn check_readiness(&self) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| {
            format!("Database lock poisoned: {}", e)
        })?;

        let res: RusqliteResult<i32> = conn.query_row("SELECT 1", [], |r| r.get(0));
        match res {
            Ok(val) => Ok(val == 1),
            Err(e) => Err(format!("Database readiness probe failed: {}", e)),
        }
    }

    /// Returns the database path, if persistent.
    pub fn db_path(&self) -> Option<&Path> {
        self.db_path.as_deref()
    }

    /// Safely creates a consistent, WAL-checkpointed backup of the cloud database to the destination path.
    /// Uses SQLite's online backup API to ensure zero corruption and complete transactional integrity.
    pub fn backup<P: AsRef<Path>>(&self, dest_path: P) -> Result<(), String> {
        let dest_ref = dest_path.as_ref();
        if let Some(parent) = dest_ref.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!("Failed to create backup directory: {}", e)
                })?;
            }
        }

        let mut dest_conn = Connection::open(dest_ref).map_err(|e| {
            format!("Failed to open destination backup file: {}", e)
        })?;

        let src_conn = self.conn.lock().map_err(|e| {
            format!("Database lock poisoned: {}", e)
        })?;

        let backup = rusqlite::backup::Backup::new(&src_conn, &mut dest_conn).map_err(|e| {
            format!("Failed to initialize online backup: {}", e)
        })?;

        backup
            .run_to_completion(10, std::time::Duration::from_millis(10), None::<fn(rusqlite::backup::Progress)>)
            .map_err(|e| format!("Backup execution failed: {}", e))?;

        Ok(())
    }

    /// Safely restores database state from a backup file into the active cloud database.
    pub fn restore_from<P: AsRef<Path>>(&self, src_path: P) -> Result<(), String> {
        let src_ref = src_path.as_ref();
        if !src_ref.exists() {
            return Err(format!("Source backup file does not exist: {:?}", src_ref));
        }

        let src_conn = Connection::open(src_ref).map_err(|e| {
            format!("Failed to open source backup file: {}", e)
        })?;

        let mut dest_conn = self.conn.lock().map_err(|e| {
            format!("Database lock poisoned: {}", e)
        })?;

        let backup = rusqlite::backup::Backup::new(&src_conn, &mut *dest_conn).map_err(|e| {
            format!("Failed to initialize online restore: {}", e)
        })?;

        backup
            .run_to_completion(10, std::time::Duration::from_millis(10), None::<fn(rusqlite::backup::Progress)>)
            .map_err(|e| format!("Restore execution failed: {}", e))?;

        Ok(())
    }
}
