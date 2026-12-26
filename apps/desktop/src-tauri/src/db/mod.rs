pub mod math;
pub mod migration;
pub mod operations;
pub mod time;

use rusqlite::{Connection, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

static RESTORE_TX_COUNTER: AtomicU64 = AtomicU64::new(1);

pub const RESTORE_RECOVERY_DIR_NAME: &str = ".restore_recovery";
pub const RESTORE_JOURNAL_FILE_NAME: &str = "active_restore.json";
pub const RESTORE_JOURNAL_VERSION: u32 = 1;

fn default_journal_version() -> u32 {
    RESTORE_JOURNAL_VERSION
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RestorePhase {
    Prepared,
    Replacing,
    Migrating,
    Verifying,
    CommittedPendingCleanup,
    RolledBackPendingCleanup,
    RollbackFailed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreRecoveryJournal {
    /// Journal format version. Recognized Phase 7.9.1 journals without this field default to `1`.
    #[serde(default = "default_journal_version")]
    pub version: u32,
    pub tx_id: String,
    pub phase: RestorePhase,
    pub rollback_file_name: String,
    pub rollback_sha256: String,
    pub started_at: String,
    pub updated_at: String,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryStartupStatus {
    Clean,
    CleanedCompletedRestore { tx_id: String },
    CleanedCompletedRollback { tx_id: String },
    ClearedUnstartedPrepare { tx_id: String },
}

#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreFailurePoint {
    BeforeSnapshot,
    AfterPrepared,
    AfterReplaceBeforeVerify,
    DuringMigration,
    AfterCommitBeforeCleanup,
    SimulateRollbackFailure,
    FailJournalWritePrepared,
    FailJournalWriteReplacing,
    FailJournalWriteMigrating,
    FailJournalWriteVerifying,
    FailJournalWriteCommittedPendingCleanup,
    FailJournalWriteRolledBackPendingCleanup,
    FailJournalWriteRollbackFailed,
    FailCleanupAfterCommit,
    FailCleanupAfterRollback,
}

struct RestoreFlagGuard<'a>(&'a AtomicBool);
impl Drop for RestoreFlagGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Authoritative runtime owner of the local SQLite database for Merchant OS.
///
/// Architecture Boundary:
/// - Only Rust backend code interacts directly with this struct and SQLite.
/// - React UI never receives raw database handles or directly executes SQL.
pub struct DatabaseManager {
    conn: Mutex<Connection>,
    db_path: Option<PathBuf>,
    restore_in_progress: AtomicBool,
    recovery_locked: AtomicBool,
    last_restore_db_changed: AtomicBool,
}

impl DatabaseManager {
    /// Opens or creates a local SQLite database using baseline core migrations.
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        Self::open_with_migrator(Some(path.as_ref()), |conn| {
            migration::run_migrations(conn)
        })
    }

    /// Opens an in-memory database using baseline core migrations for testing.
    pub fn open_in_memory() -> Result<Self> {
        Self::open_with_migrator(None, |conn| {
            migration::run_migrations(conn)
        })
    }

    /// Opens or creates a local desktop SQLite database and runs all identity, session,
    /// device-authorization, subscription, and offline-license migrations idempotently.
    pub fn open_desktop<P: AsRef<Path>>(path: P) -> Result<Self> {
        Self::open_with_migrator(Some(path.as_ref()), |conn| {
            migration::run_license_migrations(conn)?;
            migration::bridge_legacy_business_account_if_needed(conn)
        })
    }

    /// Opens an in-memory desktop SQLite database with full identity/subscription/license migrations.
    pub fn open_desktop_in_memory() -> Result<Self> {
        Self::open_with_migrator(None, |conn| {
            migration::run_license_migrations(conn)?;
            migration::bridge_legacy_business_account_if_needed(conn)
        })
    }

    fn open_with_migrator<F>(path: Option<&Path>, migrate: F) -> Result<Self>
    where
        F: FnOnce(&mut Connection) -> Result<()>,
    {
        let mut conn = match path {
            Some(path_ref) => {
                if let Some(parent) = path_ref.parent() {
                    if !parent.as_os_str().is_empty() {
                        fs::create_dir_all(parent).map_err(|e| {
                            rusqlite::Error::ToSqlConversionFailure(Box::new(e))
                        })?;
                    }
                }
                Connection::open(path_ref)?
            }
            None => Connection::open_in_memory()?,
        };

        Self::configure_connection(&conn)?;
        migrate(&mut conn)?;

        Ok(Self {
            conn: Mutex::new(conn),
            db_path: path.map(|p| p.to_path_buf()),
            restore_in_progress: AtomicBool::new(false),
            recovery_locked: AtomicBool::new(false),
            last_restore_db_changed: AtomicBool::new(false),
        })
    }

    /// Applies runtime SQLite pragmas (WAL mode, foreign keys, synchronous normal, busy timeout).
    fn configure_connection(conn: &Connection) -> Result<()> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        Ok(())
    }

    /// Returns `true` if this handle is locked because a restore ended in an ambiguous
    /// or unfinalized recovery state. Restarting Merchant OS re-evaluates the durable journal.
    pub fn is_recovery_locked(&self) -> bool {
        self.recovery_locked.load(Ordering::SeqCst)
    }

    /// Returns `true` if the most recent restore attempt replaced (or began replacing) live
    /// database pages, even if post-switch finalization or cleanup subsequently returned an error.
    pub fn last_restore_db_changed(&self) -> bool {
        self.last_restore_db_changed.load(Ordering::SeqCst)
    }

    /// Provides access to the connection for executing operations.
    pub fn with_connection<F, T>(&self, f: F) -> std::result::Result<T, operations::BusinessError>
    where
        F: FnOnce(&mut Connection) -> std::result::Result<T, operations::BusinessError>,
    {
        if self.recovery_locked.load(Ordering::SeqCst) {
            return Err(operations::BusinessError::DatabaseError(
                "CRITICAL RECOVERY REQUIRED: Database operations are locked due to an unresolved restore or recovery finalization failure. Restart Merchant OS to inspect recovery status before performing new writes.".to_string(),
            ));
        }
        let mut conn = self.conn.lock().unwrap();
        f(&mut conn)
    }

    /// Queries the live SQLite version directly from the database engine.
    pub fn get_sqlite_version(&self) -> Result<String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT sqlite_version()")?;
        let version: String = stmt.query_row([], |row| row.get(0))?;
        Ok(version)
    }

    /// Tests connectivity by executing a quick ping statement.
    pub fn verify_connection(&self) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT 1")?;
        let result: i32 = stmt.query_row([], |row| row.get(0))?;
        Ok(result == 1)
    }

    /// Returns a list of all user-defined tables in the database.
    pub fn get_table_names(&self) -> Result<Vec<String>> {
        let conn = self.conn.lock().unwrap();
        migration::get_all_tables(&conn)
    }

    /// Returns the total count of user-defined tables in the database.
    pub fn count_tables(&self) -> Result<usize> {
        let tables = self.get_table_names()?;
        Ok(tables.len())
    }

    /// Retrieves the path of the database file if not in-memory.
    pub fn db_path(&self) -> Option<&Path> {
        self.db_path.as_deref()
    }

    /// Creates a consistent, standalone SQLite database snapshot in the specified file.
    /// Uses SQLite's `VACUUM INTO` mechanism while holding the connection lock.
    /// This flushes WAL pages, guarantees that all committed transactions are included,
    /// excludes any uncommitted transactions, and produces a single self-contained database file.
    pub fn create_consistent_snapshot<P: AsRef<Path>>(&self, dest_path: P) -> std::result::Result<(), operations::BusinessError> {
        let dest = dest_path.as_ref();
        if dest.exists() {
            let _ = fs::remove_file(dest);
        }
        if let Some(parent) = dest.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = fs::create_dir_all(parent);
            }
        }

        let conn = self.conn.lock().unwrap();
        // Passive WAL checkpoint ensures committed WAL frames are reflected
        let _ = conn.execute("PRAGMA wal_checkpoint(PASSIVE)", []);

        let dest_str = dest.to_str().ok_or_else(|| {
            operations::BusinessError::DatabaseError("Invalid destination path for snapshot".to_string())
        })?;

        conn.execute("VACUUM INTO ?1", rusqlite::params![dest_str])
            .map_err(|e| operations::BusinessError::DatabaseError(format!("Failed to create snapshot via VACUUM INTO: {}", e)))?;

        Ok(())
    }

    /// Returns the recovery directory associated with a file-backed SQLite database path.
    pub fn recovery_dir_for(live_path: &Path) -> PathBuf {
        live_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(RESTORE_RECOVERY_DIR_NAME)
    }

    /// Returns the active recovery journal path for a file-backed SQLite database path.
    pub fn recovery_journal_path_for(live_path: &Path) -> PathBuf {
        Self::recovery_dir_for(live_path).join(RESTORE_JOURNAL_FILE_NAME)
    }

    /// Returns the legacy rollback snapshot path (`<live>.rollback_durable.db`).
    pub fn legacy_rollback_path_for(live_path: &Path) -> PathBuf {
        live_path.with_extension("rollback_durable.db")
    }

    fn next_restore_tx_id() -> String {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let seq = RESTORE_TX_COUNTER.fetch_add(1, Ordering::SeqCst);
        format!("rst_{}_{}", now, seq)
    }

    fn compute_file_sha256(path: &Path) -> std::result::Result<String, operations::BusinessError> {
        let bytes = fs::read(path).map_err(|e| {
            operations::BusinessError::DatabaseError(format!(
                "Failed to read recovery file {:?}: {}",
                path, e
            ))
        })?;
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        Ok(hex::encode(hasher.finalize()))
    }

    fn sync_file(path: &Path) -> std::result::Result<(), operations::BusinessError> {
        let file = fs::OpenOptions::new().read(true).write(true).open(path).map_err(|e| {
            operations::BusinessError::DatabaseError(format!(
                "Failed to open file {:?} for fsync: {}",
                path, e
            ))
        })?;
        file.sync_all().map_err(|e| {
            operations::BusinessError::DatabaseError(format!(
                "Failed to sync file {:?} to disk: {}",
                path, e
            ))
        })
    }

    fn sync_dir_best_effort(dir: &Path) {
        #[cfg(unix)]
        {
            if let Ok(d) = fs::File::open(dir) {
                let _ = d.sync_all();
            }
        }
        #[cfg(not(unix))]
        {
            // On Windows, NTFS metadata updates for atomic rename are journaled by the OS;
            // opening directories for FlushFileBuffers requires FILE_FLAG_BACKUP_SEMANTICS.
            let _ = dir;
        }
    }

    fn write_journal_atomic_with_fault(
        recovery_dir: &Path,
        journal: &RestoreRecoveryJournal,
        inject_failure: bool,
    ) -> std::result::Result<(), operations::BusinessError> {
        if inject_failure {
            return Err(operations::BusinessError::DatabaseError(format!(
                "Injected recovery journal persistence failure for phase {:?}",
                journal.phase
            )));
        }
        fs::create_dir_all(recovery_dir).map_err(|e| {
            operations::BusinessError::DatabaseError(format!(
                "Failed to create recovery directory {:?}: {}",
                recovery_dir, e
            ))
        })?;
        let json = serde_json::to_string_pretty(journal).map_err(|e| {
            operations::BusinessError::DatabaseError(format!(
                "Failed to serialize recovery journal: {}",
                e
            ))
        })?;
        let tmp_path = recovery_dir.join(format!("{}.tmp", RESTORE_JOURNAL_FILE_NAME));
        let final_path = recovery_dir.join(RESTORE_JOURNAL_FILE_NAME);
        {
            let mut file = fs::File::create(&tmp_path).map_err(|e| {
                operations::BusinessError::DatabaseError(format!(
                    "Failed to create temporary recovery journal: {}",
                    e
                ))
            })?;
            file.write_all(json.as_bytes()).map_err(|e| {
                let _ = fs::remove_file(&tmp_path);
                operations::BusinessError::DatabaseError(format!(
                    "Failed to write recovery journal: {}",
                    e
                ))
            })?;
            file.sync_all().map_err(|e| {
                let _ = fs::remove_file(&tmp_path);
                operations::BusinessError::DatabaseError(format!(
                    "Failed to sync recovery journal to disk: {}",
                    e
                ))
            })?;
        }
        fs::rename(&tmp_path, &final_path).map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            operations::BusinessError::DatabaseError(format!(
                "Failed to finalize recovery journal: {}",
                e
            ))
        })?;
        Self::sync_dir_best_effort(recovery_dir);
        Ok(())
    }

    fn read_journal(
        journal_path: &Path,
    ) -> std::result::Result<RestoreRecoveryJournal, String> {
        let meta = fs::symlink_metadata(journal_path)
            .map_err(|e| format!("Failed to stat recovery journal {:?}: {}", journal_path, e))?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(format!(
                "Recovery journal {:?} is not a regular non-symlink file",
                journal_path
            ));
        }
        let raw = fs::read_to_string(journal_path)
            .map_err(|e| format!("Failed to read recovery journal {:?}: {}", journal_path, e))?;
        serde_json::from_str::<RestoreRecoveryJournal>(&raw)
            .map_err(|e| format!("Damaged recovery journal {:?}: {}", journal_path, e))
    }

    fn validate_recovery_journal(
        recovery_dir: &Path,
        journal: &RestoreRecoveryJournal,
    ) -> std::result::Result<PathBuf, String> {
        if journal.version != RESTORE_JOURNAL_VERSION {
            return Err(format!(
                "Unsupported recovery journal version {} (expected {})",
                journal.version, RESTORE_JOURNAL_VERSION
            ));
        }

        let tx_id = journal.tx_id.as_str();
        if tx_id.is_empty()
            || tx_id.len() > 128
            || !tx_id.starts_with("rst_")
            || !tx_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err(format!("Invalid recovery transaction identifier '{}'", tx_id));
        }

        let fname = journal.rollback_file_name.as_str();
        if fname.is_empty()
            || fname.contains('/')
            || fname.contains('\\')
            || fname.contains("..")
            || fname.contains(':')
            || fname.contains('\0')
        {
            return Err(format!(
                "Invalid rollback filename '{}' in recovery journal",
                fname
            ));
        }
        let mut comps = Path::new(fname).components();
        match (comps.next(), comps.next()) {
            (Some(std::path::Component::Normal(_)), None) => {}
            _ => {
                return Err(format!(
                    "Rollback filename '{}' must be a single relative path component",
                    fname
                ));
            }
        }

        let expected_fname = format!("rollback_{}.db", tx_id);
        if fname != expected_fname {
            return Err(format!(
                "Rollback filename '{}' does not match expected transaction filename '{}'",
                fname, expected_fname
            ));
        }

        let sha = journal.rollback_sha256.as_str();
        if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!(
                "Invalid rollback SHA-256 checksum '{}' in recovery journal",
                sha
            ));
        }

        if journal.started_at.trim().is_empty() || journal.updated_at.trim().is_empty() {
            return Err("Recovery journal contains empty timestamp metadata".to_string());
        }

        let dir_meta = fs::symlink_metadata(recovery_dir)
            .map_err(|e| format!("Failed to stat recovery directory {:?}: {}", recovery_dir, e))?;
        if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
            return Err(format!(
                "Recovery directory {:?} is not a real non-symlink directory",
                recovery_dir
            ));
        }

        let rollback_path = recovery_dir.join(fname);
        if let Ok(rb_meta) = fs::symlink_metadata(&rollback_path) {
            if rb_meta.file_type().is_symlink() || !rb_meta.is_file() {
                return Err(format!(
                    "Recovery snapshot {:?} is not a regular non-symlink file",
                    rollback_path
                ));
            }
            let dir_canon = recovery_dir
                .canonicalize()
                .map_err(|e| format!("Failed to canonicalize recovery dir {:?}: {}", recovery_dir, e))?;
            let rb_canon = rollback_path
                .canonicalize()
                .map_err(|e| format!("Failed to canonicalize rollback path {:?}: {}", rollback_path, e))?;
            if rb_canon.parent() != Some(dir_canon.as_path()) {
                return Err(format!(
                    "Recovery snapshot {:?} escapes recovery directory {:?}",
                    rollback_path, recovery_dir
                ));
            }
        }

        Ok(rollback_path)
    }

    fn remove_regular_file_if_exists(path: &Path) -> std::result::Result<(), String> {
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Failed to stat {:?}: {}", path, e)),
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_file() {
                    return Err(format!(
                        "Refusing to remove non-regular or symlink file {:?}",
                        path
                    ));
                }
                fs::remove_file(path)
                    .map_err(|e| format!("Failed to remove {:?}: {}", path, e))
            }
        }
    }

    /// Removes validated rollback artifacts first, and the journal last, so a partial cleanup
    /// failure never leaves an orphaned `rollback_*.db` without its journal.
    fn cleanup_journal_and_rollback(
        recovery_dir: &Path,
        rollback_path: &Path,
        inject_failure: bool,
    ) -> std::result::Result<(), String> {
        if inject_failure {
            return Err("Injected recovery artifact cleanup failure".to_string());
        }
        Self::remove_regular_file_if_exists(rollback_path)?;
        if let Some(name) = rollback_path.file_name().and_then(|n| n.to_str()) {
            Self::remove_regular_file_if_exists(&recovery_dir.join(format!("{}-wal", name)))?;
            Self::remove_regular_file_if_exists(&recovery_dir.join(format!("{}-shm", name)))?;
        }
        Self::remove_regular_file_if_exists(&recovery_dir.join(RESTORE_JOURNAL_FILE_NAME))?;
        Self::sync_dir_best_effort(recovery_dir);
        Ok(())
    }

    /// Opens an existing regular non-symlink SQLite database strictly read-only without
    /// `SQLITE_OPEN_CREATE`, preventing validation from creating an empty database file.
    fn open_readonly_no_create(path: &Path) -> std::result::Result<Connection, String> {
        let meta = fs::symlink_metadata(path)
            .map_err(|e| format!("Database file missing or inaccessible ({:?}): {}", path, e))?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(format!(
                "Database path {:?} is not a regular non-symlink file",
                path
            ));
        }
        Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| format!("Failed to open database read-only ({:?}): {}", path, e))
    }

    fn find_retained_rollback_files(recovery_dir: &Path) -> Vec<PathBuf> {
        let mut files = Vec::new();
        if let Ok(entries) = fs::read_dir(recovery_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name.starts_with("rollback_") && name.ends_with(".db") {
                    files.push(path);
                }
            }
        }
        files.sort();
        files
    }

    fn verify_rollback_snapshot(
        rollback_path: &Path,
        expected_sha256: Option<&str>,
        require_active_admin: bool,
    ) -> std::result::Result<(), String> {
        let meta = fs::symlink_metadata(rollback_path)
            .map_err(|_| format!("Recovery snapshot missing: {:?}", rollback_path))?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(format!(
                "Recovery snapshot is not a regular non-symlink file: {:?}",
                rollback_path
            ));
        }
        if let Some(expected) = expected_sha256 {
            let actual = Self::compute_file_sha256(rollback_path)
                .map_err(|e| format!("Failed to hash recovery snapshot: {}", e))?;
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(format!(
                    "Recovery snapshot checksum mismatch for {:?} (expected {}, got {})",
                    rollback_path, expected, actual
                ));
            }
        }
        let conn = Self::open_readonly_no_create(rollback_path)?;
        Self::verify_live_state_with_options(&conn, require_active_admin)
    }

    /// Inspects startup recovery state for a file-backed database BEFORE opening/migrating it.
    ///
    /// - Validates recovery journal metadata, version, transaction ID, and path containment (`B-16`).
    /// - For `COMMITTED_PENDING_CLEANUP`, opens the live DB read-only (no create) and requires full
    ///   integrity plus an active `ADMIN` BEFORE deleting rollback artifacts (`B-15`).
    /// - For `ROLLED_BACK_PENDING_CLEANUP` and `PREPARED`, opens the live DB read-only (no create)
    ///   and requires full integrity while allowing legitimate zero-admin onboarding databases (`B-15`).
    /// - Preserves recovery artifacts on any verification or cleanup error so retries are idempotent.
    /// - Fails closed for interrupted `REPLACING`, `MIGRATING`, `VERIFYING`, `ROLLBACK_FAILED`,
    ///   damaged/invalid journals, or unresolved legacy/retained snapshots.
    pub fn check_pending_recovery(live_path: &Path) -> std::result::Result<RecoveryStartupStatus, String> {
        let legacy_rollback = Self::legacy_rollback_path_for(live_path);
        let recovery_dir = Self::recovery_dir_for(live_path);
        let journal_path = recovery_dir.join(RESTORE_JOURNAL_FILE_NAME);

        if fs::symlink_metadata(&journal_path).is_ok() {
            let journal = Self::read_journal(&journal_path).map_err(|e| {
                format!(
                    "CRITICAL RECOVERY REQUIRED: {}. Unresolved restore metadata detected; refusing to overwrite or open an empty database. Inspect {:?} before retrying.",
                    e, recovery_dir
                )
            })?;
            let rollback_path = Self::validate_recovery_journal(&recovery_dir, &journal).map_err(|e| {
                format!(
                    "CRITICAL RECOVERY REQUIRED: Invalid recovery journal metadata ({}). Refusing to perform cleanup or open database. Files preserved in {:?}.",
                    e, recovery_dir
                )
            })?;

            return match journal.phase {
                RestorePhase::CommittedPendingCleanup => {
                    let live_conn = Self::open_readonly_no_create(live_path).map_err(|e| {
                        format!(
                            "CRITICAL RECOVERY REQUIRED: Restore '{}' recorded COMMITTED_PENDING_CLEANUP, but live database could not be opened safely ({}). Recovery snapshot preserved at {:?}.",
                            journal.tx_id, e, rollback_path
                        )
                    })?;
                    if let Err(err) = Self::verify_live_state_with_options(&live_conn, true) {
                        return Err(format!(
                            "CRITICAL RECOVERY REQUIRED: Restore '{}' recorded COMMITTED_PENDING_CLEANUP, but live database failed verification ({}). Recovery snapshot preserved at {:?}.",
                            journal.tx_id, err, rollback_path
                        ));
                    }
                    drop(live_conn);
                    Self::cleanup_journal_and_rollback(&recovery_dir, &rollback_path, false).map_err(|e| {
                        format!(
                            "RECOVERY CLEANUP PENDING: Restore '{}' succeeded and live database is verified, but cleanup failed ({}). Safe to retry on next startup.",
                            journal.tx_id, e
                        )
                    })?;
                    Ok(RecoveryStartupStatus::CleanedCompletedRestore {
                        tx_id: journal.tx_id,
                    })
                }
                RestorePhase::RolledBackPendingCleanup => {
                    let live_conn = Self::open_readonly_no_create(live_path).map_err(|e| {
                        format!(
                            "CRITICAL RECOVERY REQUIRED: Restore '{}' recorded ROLLED_BACK_PENDING_CLEANUP, but live database could not be opened safely ({}). Recovery snapshot preserved at {:?}.",
                            journal.tx_id, e, rollback_path
                        )
                    })?;
                    if let Err(err) = Self::verify_live_state_with_options(&live_conn, false) {
                        return Err(format!(
                            "CRITICAL RECOVERY REQUIRED: Restore '{}' recorded ROLLED_BACK_PENDING_CLEANUP, but live database failed verification ({}). Recovery snapshot preserved at {:?}.",
                            journal.tx_id, err, rollback_path
                        ));
                    }
                    drop(live_conn);
                    Self::cleanup_journal_and_rollback(&recovery_dir, &rollback_path, false).map_err(|e| {
                        format!(
                            "RECOVERY CLEANUP PENDING: Rollback '{}' succeeded and live database is verified, but cleanup failed ({}). Safe to retry on next startup.",
                            journal.tx_id, e
                        )
                    })?;
                    Ok(RecoveryStartupStatus::CleanedCompletedRollback {
                        tx_id: journal.tx_id,
                    })
                }
                RestorePhase::Prepared => {
                    // No live database pages were replaced during PREPARED.
                    // Verify live DB safely (allowing legitimate 0-admin onboarding DBs); NEVER overwrite valid newer data!
                    let live_conn = Self::open_readonly_no_create(live_path).map_err(|e| {
                        format!(
                            "CRITICAL RECOVERY REQUIRED: Restore transaction '{}' stopped in PREPARED state and live database could not be opened safely ({}). Recovery snapshot preserved at {:?}.",
                            journal.tx_id, e, rollback_path
                        )
                    })?;
                    if let Err(err) = Self::verify_live_state_with_options(&live_conn, false) {
                        return Err(format!(
                            "CRITICAL RECOVERY REQUIRED: Restore transaction '{}' stopped in PREPARED state and live database failed verification ({}). Recovery snapshot preserved at {:?}.",
                            journal.tx_id, err, rollback_path
                        ));
                    }
                    drop(live_conn);
                    Self::cleanup_journal_and_rollback(&recovery_dir, &rollback_path, false).map_err(|e| {
                        format!(
                            "RECOVERY CLEANUP PENDING: Unstarted restore '{}' verified intact live database, but cleanup failed ({}). Safe to retry on next startup.",
                            journal.tx_id, e
                        )
                    })?;
                    Ok(RecoveryStartupStatus::ClearedUnstartedPrepare {
                        tx_id: journal.tx_id,
                    })
                }
                RestorePhase::Replacing
                | RestorePhase::Migrating
                | RestorePhase::Verifying
                | RestorePhase::RollbackFailed => {
                    let rb_status = Self::verify_rollback_snapshot(
                        &rollback_path,
                        Some(&journal.rollback_sha256),
                        false,
                    );
                    let detail = match rb_status {
                        Ok(()) => format!(
                            "Verified pre-restore recovery snapshot preserved at {:?}.",
                            rollback_path
                        ),
                        Err(err) => format!(
                            "Recovery snapshot check issue ({}). Files preserved at {:?}.",
                            err, recovery_dir
                        ),
                    };
                    Err(format!(
                        "CRITICAL RECOVERY REQUIRED: Previous database restore '{}' was interrupted during phase {:?}. {} Merchant OS will not open or overwrite the database automatically.",
                        journal.tx_id, journal.phase, detail
                    ))
                }
            };
        }

        if fs::symlink_metadata(&legacy_rollback).is_ok() {
            return Err(format!(
                "CRITICAL RECOVERY REQUIRED: Unresolved legacy rollback snapshot found at {:?}. Refusing to overwrite or discard it automatically.",
                legacy_rollback
            ));
        }

        let stray = Self::find_retained_rollback_files(&recovery_dir);
        if !stray.is_empty() {
            return Err(format!(
                "CRITICAL RECOVERY REQUIRED: Unresolved recovery snapshot(s) found in {:?} ({:?}) with missing restore journal. Refusing to discard them automatically.",
                recovery_dir, stray
            ));
        }

        Ok(RecoveryStartupStatus::Clean)
    }

    /// Atomically restores the active database from a candidate database file with durable
    /// journal-tracked rollback protection. Never overwrites unresolved recovery snapshots.
    pub fn restore_from_snapshot_file<P: AsRef<Path>>(
        &self,
        candidate_path: P,
    ) -> std::result::Result<(), operations::BusinessError> {
        self.restore_from_snapshot_file_with_fault(candidate_path, None)
    }

    /// Testable restore pipeline supporting deterministic fault injection on disposable databases.
    #[doc(hidden)]
    pub fn restore_from_snapshot_file_with_fault<P: AsRef<Path>>(
        &self,
        candidate_path: P,
        fault: Option<RestoreFailurePoint>,
    ) -> std::result::Result<(), operations::BusinessError> {
        // Prevent concurrent conflicting restores
        if self
            .restore_in_progress
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(operations::BusinessError::DatabaseError(
                "Another database restore is already in progress. Please wait and retry."
                    .to_string(),
            ));
        }
        let _flag_guard = RestoreFlagGuard(&self.restore_in_progress);
        if self.recovery_locked.load(Ordering::SeqCst) {
            return Err(operations::BusinessError::DatabaseError(
                "CRITICAL RECOVERY REQUIRED: Database handle is locked due to an unresolved restore or recovery finalization failure. Restart Merchant OS to inspect recovery status.".to_string(),
            ));
        }
        self.last_restore_db_changed.store(false, Ordering::SeqCst);

        let candidate_file = candidate_path.as_ref();
        if !candidate_file.exists() {
            return Err(operations::BusinessError::EntityNotFound(format!(
                "Candidate restore file not found: {:?}",
                candidate_file
            )));
        }

        // Determine recovery dir (unique temp dir for in-memory DBs)
        let (recovery_dir, is_file_backed) = match &self.db_path {
            Some(live_path) => {
                // Refuse to start a new restore if any unresolved recovery snapshot/journal exists
                Self::check_pending_recovery(live_path)
                    .map_err(operations::BusinessError::DatabaseError)?;
                (Self::recovery_dir_for(live_path), true)
            }
            None => (
                std::env::temp_dir().join(format!(
                    "merchant_os_mem_recovery_{}",
                    Self::next_restore_tx_id()
                )),
                false,
            ),
        };

        let _ = fs::create_dir_all(&recovery_dir);
        let tx_id = Self::next_restore_tx_id();
        let rollback_file_name = format!("rollback_{}.db", tx_id);
        let rollback_path = recovery_dir.join(&rollback_file_name);

        let mut conn = self.conn.lock().unwrap();

        // 1. Checkpoint current WAL before capturing rollback snapshot
        let _ = conn.execute("PRAGMA wal_checkpoint(PASSIVE)", []);

        // Detect whether the live database uses desktop identity/subscription/license migrations
        let is_desktop_schema = migration::table_exists(&conn, "subscription_plans")
            .unwrap_or(false)
            || migration::table_exists(&conn, "merchant_accounts").unwrap_or(false);
        let live_had_active_admin = conn
            .query_row(
                "SELECT COUNT(*) FROM users WHERE role = 'ADMIN' AND is_active = 1",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|c| c > 0)
            .unwrap_or(false);

        if fault == Some(RestoreFailurePoint::BeforeSnapshot) {
            return Err(operations::BusinessError::DatabaseError(
                "Injected failure before creating recovery snapshot. Live database untouched."
                    .to_string(),
            ));
        }

        // 2. Preserve original DB in a uniquely named durable snapshot, fsync, hash, and verify BEFORE modifying live DB
        let rollback_str = rollback_path.to_str().ok_or_else(|| {
            operations::BusinessError::DatabaseError("Invalid rollback path".to_string())
        })?;
        conn.execute("VACUUM INTO ?1", rusqlite::params![rollback_str])
            .map_err(|e| {
                let _ = fs::remove_file(&rollback_path);
                operations::BusinessError::DatabaseError(format!(
                    "Failed to create durable rollback copy: {}",
                    e
                ))
            })?;
        Self::sync_file(&rollback_path).map_err(|e| {
            let _ = fs::remove_file(&rollback_path);
            e
        })?;
        let rollback_sha256 = Self::compute_file_sha256(&rollback_path).map_err(|e| {
            let _ = fs::remove_file(&rollback_path);
            e
        })?;
        if let Err(err) = Self::verify_rollback_snapshot(&rollback_path, Some(&rollback_sha256), live_had_active_admin) {
            let _ = fs::remove_file(&rollback_path);
            return Err(operations::BusinessError::DatabaseError(format!(
                "Created recovery snapshot failed verification: {}. Live database untouched.",
                err
            )));
        }

        let now = time::now_utc_iso();
        let mut journal = RestoreRecoveryJournal {
            version: RESTORE_JOURNAL_VERSION,
            tx_id: tx_id.clone(),
            phase: RestorePhase::Prepared,
            rollback_file_name,
            rollback_sha256,
            started_at: now.clone(),
            updated_at: now,
            last_error: None,
        };
        Self::write_journal_atomic_with_fault(
            &recovery_dir,
            &journal,
            fault == Some(RestoreFailurePoint::FailJournalWritePrepared),
        )
        .map_err(|e| {
            let _ = fs::remove_file(&rollback_path);
            operations::BusinessError::DatabaseError(format!(
                "Failed to persist PREPARED recovery journal before restore ({}). Live database untouched.",
                e
            ))
        })?;

        if fault == Some(RestoreFailurePoint::AfterPrepared) {
            return Err(operations::BusinessError::DatabaseError(format!(
                "Simulated interruption after PREPARED (tx '{}'). Recovery snapshot preserved at {:?}.",
                tx_id, rollback_path
            )));
        }

        // Helper to record rollback failure durably without deleting recovery evidence.
        // Always locks this handle against further business writes.
        let record_rollback_failure =
            |journal: &mut RestoreRecoveryJournal, cause: &str, rb_err: &str| -> String {
                self.recovery_locked.store(true, Ordering::SeqCst);
                journal.phase = RestorePhase::RollbackFailed;
                journal.updated_at = time::now_utc_iso();
                journal.last_error = Some(format!("Cause: {}; Rollback error: {}", cause, rb_err));
                let persist_err = Self::write_journal_atomic_with_fault(
                    &recovery_dir,
                    journal,
                    fault == Some(RestoreFailurePoint::FailJournalWriteRollbackFailed),
                )
                .err();
                match persist_err {
                    None => format!(
                        "CRITICAL: {} AND rollback failed ({}). Recovery snapshot retained at {:?}.",
                        cause, rb_err, rollback_path
                    ),
                    Some(j_err) => format!(
                        "CRITICAL: {} AND rollback failed ({}) AND failed to persist ROLLBACK_FAILED journal state ({}). Recovery snapshot and prior journal retained at {:?}.",
                        cause, rb_err, j_err, recovery_dir
                    ),
                }
            };

        // Helper to finalize a verified rollback durably BEFORE removing recovery artifacts.
        // If persisting ROLLED_BACK_PENDING_CLEANUP fails, NEVER delete the snapshot and lock handle.
        let finalize_rollback_success =
            |journal: &mut RestoreRecoveryJournal, cause: &str| -> operations::BusinessError {
                journal.phase = RestorePhase::RolledBackPendingCleanup;
                journal.updated_at = time::now_utc_iso();
                journal.last_error = Some(cause.to_string());
                if let Err(j_err) = Self::write_journal_atomic_with_fault(
                    &recovery_dir,
                    journal,
                    fault == Some(RestoreFailurePoint::FailJournalWriteRolledBackPendingCleanup),
                ) {
                    self.recovery_locked.store(true, Ordering::SeqCst);
                    return operations::BusinessError::DatabaseError(format!(
                        "RECOVERY FINALIZATION FAILED: {} Rollback succeeded and was verified, but durable ROLLED_BACK_PENDING_CLEANUP journal state could not be persisted ({}). Recovery snapshot preserved at {:?}; database is locked pending restart inspection.",
                        cause, j_err, rollback_path
                    ));
                }
                if let Err(c_err) = Self::cleanup_journal_and_rollback(
                    &recovery_dir,
                    &rollback_path,
                    fault == Some(RestoreFailurePoint::FailCleanupAfterRollback),
                ) {
                    return operations::BusinessError::DatabaseError(format!(
                        "RECOVERY CLEANUP FAILED: {} Original database was successfully recovered and ROLLED_BACK_PENDING_CLEANUP is durably recorded, but cleanup failed ({}). Cleanup will be retried safely on next startup.",
                        cause, c_err
                    ));
                }
                if !is_file_backed {
                    let _ = fs::remove_dir_all(&recovery_dir);
                }
                operations::BusinessError::DatabaseError(format!(
                    "{}. Original database successfully recovered and verified.",
                    cause
                ))
            };

        // 3. Transition journal durably to REPLACING before touching live pages.
        // If this fails, leave the PREPARED journal and rollback snapshot intact (live DB untouched).
        journal.phase = RestorePhase::Replacing;
        journal.updated_at = time::now_utc_iso();
        Self::write_journal_atomic_with_fault(
            &recovery_dir,
            &journal,
            fault == Some(RestoreFailurePoint::FailJournalWriteReplacing),
        )
        .map_err(|e| {
            operations::BusinessError::DatabaseError(format!(
                "Failed to persist REPLACING recovery journal ({}). Live database untouched; PREPARED recovery artifacts retained at {:?}.",
                e, recovery_dir
            ))
        })?;

        let candidate_conn = Self::open_readonly_no_create(candidate_file).map_err(|e| {
            let msg = format!("Failed to open candidate restore file: {}", e);
            finalize_rollback_success(&mut journal, &msg)
        })?;

        // Mark that live page replacement is now starting so callers invalidate sessions/caches
        // even if a post-switch finalization step later fails.
        self.last_restore_db_changed.store(true, Ordering::SeqCst);

        // 4. Atomically replace live connection pages from candidate using SQLite Online Backup API
        let backup_result = {
            let backup = rusqlite::backup::Backup::new(&candidate_conn, &mut conn);
            match backup {
                Ok(b) => b.run_to_completion(100, std::time::Duration::from_millis(5), None),
                Err(e) => Err(e),
            }
        };
        drop(candidate_conn);

        if let Err(e) = backup_result {
            let cause = format!("Database page transfer failed: {}", e);
            let rb_res = Self::perform_rollback(&rollback_path, &mut conn, Some(&journal.rollback_sha256), live_had_active_admin);
            return Err(match rb_res {
                Ok(_) => finalize_rollback_success(&mut journal, &cause),
                Err(rb_err) => operations::BusinessError::DatabaseError(
                    record_rollback_failure(&mut journal, &cause, &rb_err.to_string()),
                ),
            });
        }

        if fault == Some(RestoreFailurePoint::AfterReplaceBeforeVerify) {
            self.recovery_locked.store(true, Ordering::SeqCst);
            return Err(operations::BusinessError::DatabaseError(format!(
                "Simulated interruption after page replacement before verification (tx '{}'). Recovery snapshot preserved at {:?}.",
                tx_id, rollback_path
            )));
        }

        // Reapply runtime pragmas to live connection and flush stale WAL frames
        if let Err(e) = Self::configure_connection(&conn) {
            let cause = format!("Failed to reconfigure database connection: {}", e);
            let rb_res = Self::perform_rollback(&rollback_path, &mut conn, Some(&journal.rollback_sha256), live_had_active_admin);
            return Err(match rb_res {
                Ok(_) => finalize_rollback_success(&mut journal, &cause),
                Err(rb_err) => operations::BusinessError::DatabaseError(
                    record_rollback_failure(&mut journal, &cause, &rb_err.to_string()),
                ),
            });
        }
        let _ = conn.execute("PRAGMA wal_checkpoint(TRUNCATE)", []);

        // 5. Transition journal durably to MIGRATING before applying forward migrations
        journal.phase = RestorePhase::Migrating;
        journal.updated_at = time::now_utc_iso();
        if let Err(j_err) = Self::write_journal_atomic_with_fault(
            &recovery_dir,
            &journal,
            fault == Some(RestoreFailurePoint::FailJournalWriteMigrating),
        ) {
            let cause = format!(
                "Failed to persist MIGRATING recovery journal transition ({})",
                j_err
            );
            let rb_res = Self::perform_rollback(&rollback_path, &mut conn, Some(&journal.rollback_sha256), live_had_active_admin);
            return Err(match rb_res {
                Ok(_) => finalize_rollback_success(&mut journal, &cause),
                Err(rb_err) => operations::BusinessError::DatabaseError(
                    record_rollback_failure(&mut journal, &cause, &rb_err.to_string()),
                ),
            });
        }

        let migrate_res: std::result::Result<(), String> =
            if fault == Some(RestoreFailurePoint::DuringMigration) {
                Err("Injected post-restore migration failure".to_string())
            } else if is_desktop_schema {
                migration::run_license_migrations(&mut conn)
                    .and_then(|_| migration::bridge_legacy_business_account_if_needed(&mut conn))
                    .map_err(|e| e.to_string())
            } else {
                migration::run_migrations(&mut conn).map_err(|e| e.to_string())
            };
        if let Err(e) = migrate_res {
            let cause = format!("Post-restore schema migration failed: {}", e);
            let rb_res = Self::perform_rollback(&rollback_path, &mut conn, Some(&journal.rollback_sha256), live_had_active_admin);
            return Err(match rb_res {
                Ok(_) => finalize_rollback_success(&mut journal, &cause),
                Err(rb_err) => operations::BusinessError::DatabaseError(
                    record_rollback_failure(&mut journal, &cause, &rb_err.to_string()),
                ),
            });
        }

        // 6. Transition journal durably to VERIFYING before validating live DB state
        journal.phase = RestorePhase::Verifying;
        journal.updated_at = time::now_utc_iso();
        if let Err(j_err) = Self::write_journal_atomic_with_fault(
            &recovery_dir,
            &journal,
            fault == Some(RestoreFailurePoint::FailJournalWriteVerifying),
        ) {
            let cause = format!(
                "Failed to persist VERIFYING recovery journal transition ({})",
                j_err
            );
            let rb_res = Self::perform_rollback(&rollback_path, &mut conn, Some(&journal.rollback_sha256), live_had_active_admin);
            return Err(match rb_res {
                Ok(_) => finalize_rollback_success(&mut journal, &cause),
                Err(rb_err) => operations::BusinessError::DatabaseError(
                    record_rollback_failure(&mut journal, &cause, &rb_err.to_string()),
                ),
            });
        }

        let verify_res = if matches!(
            fault,
            Some(RestoreFailurePoint::SimulateRollbackFailure)
                | Some(RestoreFailurePoint::FailJournalWriteRollbackFailed)
        ) {
            Err("Injected post-switch verification failure".to_string())
        } else {
            Self::verify_live_state(&conn)
        };
        if let Err(e) = verify_res {
            let cause = format!("Post-switch verification failed: {}", e);
            let rb_res = if matches!(
                fault,
                Some(RestoreFailurePoint::SimulateRollbackFailure)
                    | Some(RestoreFailurePoint::FailJournalWriteRollbackFailed)
            ) {
                Err(operations::BusinessError::DatabaseError(
                    "Injected rollback failure".to_string(),
                ))
            } else {
                Self::perform_rollback(&rollback_path, &mut conn, Some(&journal.rollback_sha256), live_had_active_admin)
            };
            return Err(match rb_res {
                Ok(_) => finalize_rollback_success(&mut journal, &cause),
                Err(rb_err) => operations::BusinessError::DatabaseError(
                    record_rollback_failure(&mut journal, &cause, &rb_err.to_string()),
                ),
            });
        }

        // Final WAL truncate so reopened connections see a clean consistent database file
        let _ = conn.execute("PRAGMA wal_checkpoint(TRUNCATE)", []);

        // 7. Durably record COMMITTED_PENDING_CLEANUP before removing recovery artifacts.
        // Database replacement and verification have ALREADY SUCCEEDED — NEVER roll back or
        // delete the rollback snapshot if persisting this terminal state fails!
        journal.phase = RestorePhase::CommittedPendingCleanup;
        journal.updated_at = time::now_utc_iso();
        if let Err(j_err) = Self::write_journal_atomic_with_fault(
            &recovery_dir,
            &journal,
            fault == Some(RestoreFailurePoint::FailJournalWriteCommittedPendingCleanup),
        ) {
            self.recovery_locked.store(true, Ordering::SeqCst);
            return Err(operations::BusinessError::DatabaseError(format!(
                "RECOVERY FINALIZATION FAILED: Database replacement and verification succeeded (tx '{}'), but durable COMMITTED_PENDING_CLEANUP journal state could not be persisted ({}). Do NOT repeat the restore automatically. Recovery snapshot preserved at {:?}; database is locked pending recovery inspection.",
                tx_id, j_err, rollback_path
            )));
        }

        if fault == Some(RestoreFailurePoint::AfterCommitBeforeCleanup) {
            return Err(operations::BusinessError::DatabaseError(format!(
                "Simulated interruption after commit before cleanup (tx '{}'). Restore succeeded and startup will finish cleanup.",
                tx_id
            )));
        }

        // 8. Clean up rollback snapshot and journal after durable terminal commit state.
        // If cleanup fails, do NOT roll back; next startup retries cleanup idempotently.
        if let Err(c_err) = Self::cleanup_journal_and_rollback(
            &recovery_dir,
            &rollback_path,
            fault == Some(RestoreFailurePoint::FailCleanupAfterCommit),
        ) {
            return Err(operations::BusinessError::DatabaseError(format!(
                "RECOVERY CLEANUP FAILED: Database restore succeeded and COMMITTED_PENDING_CLEANUP is durably recorded (tx '{}'), but artifact cleanup failed ({}). Do NOT repeat the restore; startup will retry cleanup safely.",
                tx_id, c_err
            )));
        }
        if !is_file_backed {
            let _ = fs::remove_dir_all(&recovery_dir);
        }

        Ok(())
    }

    fn perform_rollback(
        rollback_path: &Path,
        live_conn: &mut Connection,
        expected_sha256: Option<&str>,
        require_active_admin: bool,
    ) -> std::result::Result<(), operations::BusinessError> {
        Self::verify_rollback_snapshot(rollback_path, expected_sha256, require_active_admin)
            .map_err(operations::BusinessError::DatabaseError)?;
        let rb_conn = Self::open_readonly_no_create(rollback_path)
            .map_err(operations::BusinessError::DatabaseError)?;
        {
            let backup = rusqlite::backup::Backup::new(&rb_conn, live_conn).map_err(|e| {
                operations::BusinessError::DatabaseError(format!(
                    "Failed to init rollback backup: {}",
                    e
                ))
            })?;
            backup
                .run_to_completion(100, std::time::Duration::from_millis(5), None)
                .map_err(|e| {
                    operations::BusinessError::DatabaseError(format!(
                        "Failed to complete rollback backup: {}",
                        e
                    ))
                })?;
        }
        drop(rb_conn);
        let _ = Self::configure_connection(live_conn);
        let _ = live_conn.execute("PRAGMA wal_checkpoint(TRUNCATE)", []);
        Self::verify_live_state_with_options(live_conn, require_active_admin).map_err(|e| {
            operations::BusinessError::DatabaseError(format!(
                "Rollback post-verification failed: {}",
                e
            ))
        })?;
        Ok(())
    }

    fn verify_live_state(conn: &Connection) -> std::result::Result<(), String> {
        Self::verify_live_state_with_options(conn, true)
    }

    fn verify_live_state_with_options(
        conn: &Connection,
        require_active_admin: bool,
    ) -> std::result::Result<(), String> {
        // Integrity check
        let integrity: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .map_err(|e| format!("integrity_check query failed: {}", e))?;
        if integrity != "ok" {
            return Err(format!("SQLite integrity_check returned: {}", integrity));
        }

        // Foreign key check
        let mut fk_stmt = conn.prepare("PRAGMA foreign_key_check")
            .map_err(|e| format!("foreign_key_check query failed: {}", e))?;
        let fk_violations = fk_stmt.query_map([], |_| Ok(()))
            .map_err(|e| format!("foreign_key_check execution failed: {}", e))?
            .count();
        if fk_violations > 0 {
            return Err(format!("foreign_key_check found {} violations", fk_violations));
        }

        // Check required tables
        let tables = migration::get_all_tables(conn)
            .map_err(|e| format!("failed to read table names: {}", e))?;
        if !tables.contains(&"users".to_string()) || !tables.contains(&"businesses".to_string()) {
            return Err("Critical tables (users, businesses) missing from restored database".to_string());
        }

        // Check at least one active ADMIN user exists so the store cannot become locked out
        if require_active_admin {
            let active_admin_count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM users WHERE role = 'ADMIN' AND is_active = 1",
                [],
                |r| r.get(0),
            )
            .map_err(|e| format!("Failed to query active ADMIN count: {}", e))?;
            if active_admin_count == 0 {
                return Err("Restored database contains zero active ADMIN users".to_string());
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sqlite_in_memory_connection_and_version() {
        let db = DatabaseManager::open_in_memory().expect("Failed to open in-memory SQLite");
        assert!(db.verify_connection().expect("Connection check failed"));

        let version = db.get_sqlite_version().expect("Failed to read sqlite_version");
        assert!(version.starts_with("3."), "SQLite version must start with 3.");
        println!("Verified SQLite Version: {}", version);
    }

    #[test]
    fn test_sqlite_v1_migration_execution_all_tables() {
        let db = DatabaseManager::open_in_memory().expect("Failed to open in-memory SQLite");
        let tables = db.get_table_names().expect("Failed to get table names");

        println!("Created tables count: {}", tables.len());
        for table in &tables {
            println!(" - Table: {}", table);
        }

        // Include order notifications and the migration ledger
        assert_eq!(tables.len(), 27, "Expected 27 tables after local migrations");

        assert!(tables.contains(&"businesses".to_string()));
        assert!(tables.contains(&"users".to_string()));
        assert!(tables.contains(&"permissions".to_string()));
        assert!(tables.contains(&"categories".to_string()));
        assert!(tables.contains(&"products".to_string()));
        assert!(tables.contains(&"barcode_mappings".to_string()));
        assert!(tables.contains(&"inventory".to_string()));
        assert!(tables.contains(&"stock_movements".to_string()));
        assert!(tables.contains(&"stock_corrections".to_string()));
        assert!(tables.contains(&"customers".to_string()));
        assert!(tables.contains(&"customer_ledger".to_string()));
        assert!(tables.contains(&"suppliers".to_string()));
        assert!(tables.contains(&"supplier_ledger".to_string()));
        assert!(tables.contains(&"customer_orders".to_string()));
        assert!(tables.contains(&"customer_order_items".to_string()));
        assert!(tables.contains(&"sales".to_string()));
        assert!(tables.contains(&"sale_items".to_string()));
        assert!(tables.contains(&"purchases".to_string()));
        assert!(tables.contains(&"purchase_items".to_string()));
        assert!(tables.contains(&"returns".to_string()));
        assert!(tables.contains(&"return_items".to_string()));
        assert!(tables.contains(&"payments".to_string()));
        assert!(tables.contains(&"expenses".to_string()));
        assert!(tables.contains(&"notifications".to_string()));
        assert!(tables.contains(&"audit_logs".to_string()));
        assert!(tables.contains(&"system_metadata".to_string()));
        assert!(tables.contains(&"schema_migrations".to_string()));
    }

    #[test]
    fn test_sqlite_migration_idempotency() {
        let mut conn = Connection::open_in_memory().unwrap();
        DatabaseManager::configure_connection(&conn).unwrap();

        // Apply once
        migration::run_migrations(&mut conn).unwrap();
        let tables_first = migration::get_all_tables(&conn).unwrap();

        // Apply second time
        migration::run_migrations(&mut conn).unwrap();
        let tables_second = migration::get_all_tables(&conn).unwrap();

        assert_eq!(tables_first, tables_second);
        assert_eq!(tables_first.len(), 27);
        assert!(tables_first.contains(&"notifications".to_string()));
    }
}
