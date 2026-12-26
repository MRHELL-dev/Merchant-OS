use base64::Engine;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::auth::{AuthenticatedIdentity, AuthorizationService, PermissionKey};
use crate::db::operations::BusinessError;
use crate::db::DatabaseManager;

pub const CURRENT_BACKUP_FORMAT_VERSION: u32 = 1;
pub const CURRENT_APP_VERSION: &str = "0.1.0";
pub const AUTO_BACKUP_RETENTION_LIMIT: usize = 7;
pub const MAX_BACKUP_FILE_BYTES: u64 = 100 * 1024 * 1024; // 100 MB safety cap
const SQLITE_MAGIC_HEADER: &[u8; 16] = b"SQLite format 3\0";

/// Core tables required in any valid Merchant OS backup snapshot.
const REQUIRED_CORE_TABLES: &[&str] = &[
    "businesses",
    "users",
    "permissions",
    "categories",
    "products",
    "inventory",
    "stock_movements",
    "customers",
    "suppliers",
    "sales",
    "sale_items",
    "purchases",
    "purchase_items",
    "returns",
    "return_items",
    "payments",
    "expenses",
    "audit_logs",
    "system_metadata",
    "schema_migrations",
];

static AUDIT_COUNTER: AtomicU64 = AtomicU64::new(1);
fn next_audit_token() -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let seq = AUDIT_COUNTER.fetch_add(1, Ordering::SeqCst);
    now.saturating_mul(10_000).saturating_add(seq % 10_000)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifest {
    #[serde(alias = "backup_format_version")]
    pub backup_format_version: u32,
    #[serde(alias = "app_version")]
    pub app_version: String,
    #[serde(alias = "created_at")]
    pub created_at: String,
    #[serde(alias = "backup_type")]
    pub backup_type: String, // "MANUAL" | "AUTO"
    #[serde(alias = "business_id")]
    pub business_id: String,
    #[serde(alias = "business_name")]
    pub business_name: String,
    #[serde(alias = "checksum_sha256")]
    pub checksum_sha256: String,
    #[serde(alias = "table_counts")]
    pub table_counts: HashMap<String, i64>,
    #[serde(alias = "total_records")]
    pub total_records: i64,
    #[serde(alias = "payload_size_bytes")]
    pub payload_size_bytes: usize,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupPackage {
    pub manifest: BackupManifest,
    /// Base64 encoding of the SQLite binary snapshot.
    /// Note: Base64 is an encoding layer for JSON transport, not an integrity mechanism.
    /// Integrity is verified by computing SHA-256 over the decoded raw SQLite bytes.
    pub sqlite_snapshot_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupMetadata {
    pub id: String,
    #[serde(alias = "backup_type")]
    pub backup_type: String,
    #[serde(alias = "backup_format_version")]
    pub backup_format_version: u32,
    #[serde(alias = "app_version")]
    pub app_version: String,
    #[serde(alias = "created_at")]
    pub created_at: String,
    #[serde(alias = "business_id")]
    pub business_id: String,
    #[serde(alias = "business_name")]
    pub business_name: String,
    #[serde(alias = "checksum_sha256")]
    pub checksum_sha256: String,
    #[serde(alias = "file_size_bytes")]
    pub file_size_bytes: u64,
    #[serde(alias = "payload_size_bytes")]
    pub payload_size_bytes: usize,
    #[serde(alias = "table_counts")]
    pub table_counts: HashMap<String, i64>,
    #[serde(alias = "total_records")]
    pub total_records: i64,
    #[serde(alias = "file_name")]
    pub file_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSettings {
    #[serde(alias = "auto_backup_enabled")]
    pub auto_backup_enabled: bool,
    #[serde(alias = "retention_limit")]
    pub retention_limit: usize,
    #[serde(alias = "last_backup_at")]
    pub last_backup_at: Option<String>,
    #[serde(alias = "last_auto_backup_at")]
    pub last_auto_backup_at: Option<String>,
    #[serde(alias = "is_internet_available")]
    pub is_internet_available: bool,
    #[serde(alias = "total_backups_count")]
    pub total_backups_count: usize,
    #[serde(alias = "auto_backups_count")]
    pub auto_backups_count: usize,
    #[serde(alias = "manual_backups_count")]
    pub manual_backups_count: usize,
    #[serde(default, alias = "corrupted_files_count")]
    pub corrupted_files_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupExportPayload {
    pub file_name: String,
    pub content_json: String,
    pub file_size_bytes: u64,
    /// Embedded SQLite snapshot SHA-256 (from `manifest.checksumSha256`).
    pub checksum_sha256: String,
    /// Complete `.mosbackup` JSON archive SHA-256 over raw UTF-8 file bytes.
    #[serde(default)]
    pub archive_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupValidationReport {
    #[serde(alias = "is_valid")]
    pub is_valid: bool,
    pub manifest: Option<BackupManifest>,
    #[serde(alias = "integrity_check_passed")]
    pub integrity_check_passed: bool,
    #[serde(alias = "foreign_key_check_passed")]
    pub foreign_key_check_passed: bool,
    #[serde(alias = "schema_tables_passed")]
    pub schema_tables_passed: bool,
    #[serde(alias = "business_invariants_passed")]
    pub business_invariants_passed: bool,
    #[serde(alias = "tables_found")]
    pub tables_found: Vec<String>,
    #[serde(alias = "compatibility_status")]
    pub compatibility_status: String, // "COMPATIBLE" | "INCOMPATIBLE" | "CORRUPTED"
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreReport {
    pub success: bool,
    #[serde(alias = "backup_id")]
    pub backup_id: String,
    #[serde(alias = "restored_at")]
    pub restored_at: String,
    #[serde(alias = "table_counts")]
    pub table_counts: HashMap<String, i64>,
    #[serde(alias = "total_records")]
    pub total_records: i64,
    #[serde(alias = "verification_passed")]
    pub verification_passed: bool,
    #[serde(alias = "rolled_back")]
    pub rolled_back: bool,
    #[serde(default, alias = "session_invalidated")]
    pub session_invalidated: bool,
    pub message: String,
}

/// Application-managed writable backup & scratch directories resolved from Tauri `AppHandle::path()`.
#[derive(Debug, Clone)]
pub struct AppBackupPaths {
    pub backup_dir: PathBuf,
    pub scratch_dir: PathBuf,
}

pub struct BackupService;

impl BackupService {
    /// Resolves the default backup directory from the active database directory or optional Tauri app data dir.
    pub fn get_default_backup_dir_or(
        db: &DatabaseManager,
        fallback_app_data_dir: Option<&Path>,
    ) -> PathBuf {
        if let Some(path) = db.db_path() {
            if let Some(parent) = path.parent() {
                let dir = parent.join("backups");
                let _ = fs::create_dir_all(&dir);
                return dir;
            }
        }
        if let Some(app_dir) = fallback_app_data_dir {
            let dir = app_dir.join("backups");
            let _ = fs::create_dir_all(&dir);
            return dir;
        }
        let dir = std::env::temp_dir().join("merchant_os_backups");
        let _ = fs::create_dir_all(&dir);
        dir
    }

    /// Resolves the default backup directory.
    pub fn get_default_backup_dir(db: &DatabaseManager) -> PathBuf {
        Self::get_default_backup_dir_or(db, None)
    }

    /// Resolves an app-writable scratch directory for sandboxed SQLite validation and restore staging.
    ///
    /// Resolution order avoids `std::env::temp_dir()` on sandboxed platforms like Android:
    /// 1. Explicit Tauri-managed cache/scratch directory (`preferred`), when supplied.
    /// 2. Sibling `.backup_scratch` directory next to the file-backed SQLite database.
    /// 3. Host `std::env::temp_dir()` fallback for in-memory/unit test environments only.
    pub fn resolve_backup_scratch_dir(
        preferred: Option<&Path>,
        db: Option<&DatabaseManager>,
    ) -> PathBuf {
        if let Some(dir) = preferred {
            let _ = fs::create_dir_all(dir);
            return dir.to_path_buf();
        }
        if let Some(db_mgr) = db {
            if let Some(parent) = db_mgr.db_path().and_then(|p| p.parent().map(Path::to_path_buf)) {
                let dir = parent.join(".backup_scratch");
                let _ = fs::create_dir_all(&dir);
                return dir;
            }
        }
        let dir = std::env::temp_dir();
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn cleanup_sqlite_scratch_file(path: &Path) {
        let _ = fs::remove_file(path);
        if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
            let _ = fs::remove_file(path.with_file_name(format!("{}-wal", file_name)));
            let _ = fs::remove_file(path.with_file_name(format!("{}-shm", file_name)));
        }
    }

    /// Retrieves current backup settings stored in `system_metadata`.
    pub fn get_settings(db: &DatabaseManager, backup_dir: &Path) -> Result<BackupSettings, BusinessError> {
        let (auto_enabled, last_backup, last_auto_backup) = db.with_connection(|conn| {
            let auto_enabled: String = conn
                .query_row(
                    "SELECT value FROM system_metadata WHERE key = 'backup_auto_enabled'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or_else(|_| "false".to_string());

            let last_backup: Option<String> = conn
                .query_row(
                    "SELECT value FROM system_metadata WHERE key = 'backup_last_run_at'",
                    [],
                    |r| r.get(0),
                )
                .ok()
                .map(|s: String| crate::db::time::format_timestamp_to_iso(&s))
                .filter(|s| !s.is_empty());

            let last_auto_backup: Option<String> = conn
                .query_row(
                    "SELECT value FROM system_metadata WHERE key = 'backup_last_auto_run_at'",
                    [],
                    |r| r.get(0),
                )
                .ok()
                .map(|s: String| crate::db::time::format_timestamp_to_iso(&s))
                .filter(|s| !s.is_empty());

            Ok((auto_enabled == "true", last_backup, last_auto_backup))
        })?;

        let (backups, corrupted_count) = Self::list_backups_with_corrupted_count(backup_dir)?;
        let auto_count = backups.iter().filter(|b| b.backup_type == "AUTO").count();
        let manual_count = backups.iter().filter(|b| b.backup_type == "MANUAL").count();

        Ok(BackupSettings {
            auto_backup_enabled: auto_enabled,
            retention_limit: AUTO_BACKUP_RETENTION_LIMIT,
            last_backup_at: last_backup,
            last_auto_backup_at: last_auto_backup,
            is_internet_available: true, // Default query status; overridden by client telemetry
            total_backups_count: backups.len(),
            auto_backups_count: auto_count,
            manual_backups_count: manual_count,
            corrupted_files_count: corrupted_count,
        })
    }

    /// Updates the `backup_auto_enabled` setting in `system_metadata`.
    pub fn update_auto_backup_setting(
        db: &DatabaseManager,
        enabled: bool,
        backup_dir: &Path,
    ) -> Result<BackupSettings, BusinessError> {
        let now = crate::db::time::now_utc_iso();
        db.with_connection(|conn| {
            conn.execute(
                "INSERT INTO system_metadata (key, value, updated_at) VALUES ('backup_auto_enabled', ?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = ?1, updated_at = ?2",
                rusqlite::params![if enabled { "true" } else { "false" }, now],
            )?;
            Ok(())
        })?;

        Self::get_settings(db, backup_dir)
    }

    /// Creates a complete, consistent backup package with SHA-256 integrity and table counts.
    /// Requires explicit authorization for `PermissionKey::BackupRestore` for any user-initiated backup.
    pub fn create_backup(
        db: &DatabaseManager,
        identity: &AuthenticatedIdentity,
        backup_type: &str,
        note: Option<&str>,
        target_dir: Option<&Path>,
    ) -> Result<BackupMetadata, BusinessError> {
        db.with_connection(|conn| {
            AuthorizationService::authorize(conn, identity, PermissionKey::BackupRestore.as_str())
                .map_err(|e| {
                    BusinessError::AdminAuthorizationRequired(format!(
                        "Backup creation denied: {}",
                        e
                    ))
                })
        })?;

        Self::create_backup_internal(db, Some(identity.user_id()), backup_type, note, target_dir)
    }

    fn create_backup_internal(
        db: &DatabaseManager,
        actor_user_id: Option<&str>,
        backup_type: &str,
        note: Option<&str>,
        target_dir: Option<&Path>,
    ) -> Result<BackupMetadata, BusinessError> {

        let out_dir = match target_dir {
            Some(p) => p.to_path_buf(),
            None => Self::get_default_backup_dir(db),
        };
        let _ = fs::create_dir_all(&out_dir);

        let temp_snapshot_file = out_dir.join(format!("temp_snap_{}.db", next_audit_token()));

        // 1. Create consistent SQLite snapshot
        db.create_consistent_snapshot(&temp_snapshot_file)?;

        // 2. Read snapshot bytes and compute SHA-256
        let snapshot_bytes = fs::read(&temp_snapshot_file).map_err(|e| {
            let _ = fs::remove_file(&temp_snapshot_file);
            BusinessError::DatabaseError(format!("Failed to read snapshot file: {}", e))
        })?;
        let _ = fs::remove_file(&temp_snapshot_file);

        let mut hasher = Sha256::new();
        hasher.update(&snapshot_bytes);
        let checksum_sha256 = hex::encode(hasher.finalize());

        // 3. Gather table row counts and business info
        let (business_id, business_name, table_counts, total_records) = db.with_connection(|conn| {
            let (b_id, b_name): (String, String) = conn
                .query_row(
                    "SELECT id, name FROM businesses ORDER BY created_at ASC LIMIT 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap_or_else(|_| ("biz_default".to_string(), "Default Business".to_string()));

            let tables = crate::db::migration::get_all_tables(conn)?;
            let mut counts = HashMap::new();
            let mut total = 0i64;

            for table in tables {
                let count: i64 = conn
                    .query_row(&format!("SELECT COUNT(*) FROM \"{}\"", table), [], |r| r.get(0))
                    .unwrap_or(0);
                counts.insert(table, count);
                total += count;
            }

            Ok((b_id, b_name, counts, total))
        })?;

        let now_iso = crate::db::time::now_utc_iso();
        let manifest = BackupManifest {
            backup_format_version: CURRENT_BACKUP_FORMAT_VERSION,
            app_version: CURRENT_APP_VERSION.to_string(),
            created_at: now_iso.clone(),
            backup_type: backup_type.to_string(),
            business_id,
            business_name,
            checksum_sha256: checksum_sha256.clone(),
            table_counts: table_counts.clone(),
            total_records,
            payload_size_bytes: snapshot_bytes.len(),
            note: note.map(|s| s.to_string()),
        };

        // 4. Base64 encode for JSON package
        let b64_snapshot = base64::engine::general_purpose::STANDARD.encode(&snapshot_bytes);
        let package = BackupPackage {
            manifest: manifest.clone(),
            sqlite_snapshot_base64: b64_snapshot,
        };

        let file_token = next_audit_token();
        let safe_biz_id: String = manifest
            .business_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .take(48)
            .collect();
        let safe_biz_id = if safe_biz_id.is_empty() {
            "biz_default".to_string()
        } else {
            safe_biz_id
        };
        let file_name = format!(
            "backup_{}_{}_{}.mosbackup",
            backup_type.to_lowercase(),
            safe_biz_id,
            file_token
        );
        let final_path = out_dir.join(&file_name);

        let json_content = serde_json::to_string_pretty(&package)
            .map_err(|e| BusinessError::DatabaseError(format!("Serialization error: {}", e)))?;

        // Write atomically via temporary file, always cleaning up temp artifact on error
        let temp_write_path = out_dir.join(format!("{}.tmp", file_name));
        if let Err(e) = fs::write(&temp_write_path, json_content.as_bytes()) {
            let _ = fs::remove_file(&temp_write_path);
            return Err(BusinessError::DatabaseError(format!(
                "Failed to write backup package: {}",
                e
            )));
        }
        if let Err(e) = fs::rename(&temp_write_path, &final_path) {
            let _ = fs::remove_file(&temp_write_path);
            return Err(BusinessError::DatabaseError(format!(
                "Failed to finalize backup file: {}",
                e
            )));
        }

        let file_size = fs::metadata(&final_path).map(|m| m.len()).unwrap_or(0);

        // 5. Update system metadata and audit log
        let now = crate::db::time::now_utc_iso();
        let _ = db.with_connection(|conn| {
            if backup_type == "MANUAL" {
                conn.execute(
                    "INSERT INTO system_metadata (key, value, updated_at) VALUES ('backup_last_run_at', ?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = ?1, updated_at = ?2",
                    rusqlite::params![now_iso, now],
                )?;

                let audit_id = format!("aud_backup_{}", file_token);
                let details = serde_json::json!({
                    "fileName": file_name,
                    "checksum": checksum_sha256,
                    "totalRecords": total_records,
                    "fileSizeBytes": file_size,
                })
                .to_string();

                if let Some(uid) = actor_user_id {
                    conn.execute(
                        "INSERT INTO audit_logs (id, user_id, action, entity_type, entity_id, details, created_at)
                         VALUES (?1, ?2, 'BACKUP_MANUAL_CREATE', 'BACKUP', ?3, ?4, ?5)",
                        rusqlite::params![audit_id, uid, file_name, details, now],
                    )?;
                }
            } else {
                conn.execute(
                    "INSERT INTO system_metadata (key, value, updated_at) VALUES ('backup_last_auto_run_at', ?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = ?1, updated_at = ?2",
                    rusqlite::params![now_iso, now],
                )?;
            }
            Ok(())
        });

        Ok(BackupMetadata {
            id: file_token.to_string(),
            backup_type: backup_type.to_string(),
            backup_format_version: manifest.backup_format_version,
            app_version: manifest.app_version,
            created_at: manifest.created_at,
            business_id: manifest.business_id,
            business_name: manifest.business_name,
            checksum_sha256,
            file_size_bytes: file_size,
            payload_size_bytes: manifest.payload_size_bytes,
            table_counts,
            total_records,
            file_name,
        })
    }

    /// Strictly resolves a backup basename inside `backup_dir` against path traversal,
    /// absolute/drive/UNC paths, nested separators, symlinks, and directory escapes.
    pub fn resolve_backup_path(backup_dir: &Path, file_name: &str) -> Result<PathBuf, BusinessError> {
        if file_name.is_empty() || file_name != file_name.trim() {
            return Err(BusinessError::DatabaseError(
                "Invalid backup file name".to_string(),
            ));
        }

        if file_name.contains('\0')
            || file_name.contains('/')
            || file_name.contains('\\')
            || file_name.contains(':')
            || file_name == "."
            || file_name == ".."
            || file_name.contains("..")
        {
            return Err(BusinessError::DatabaseError(
                "Invalid backup file name: path traversal or directory separators are not allowed".to_string(),
            ));
        }

        let rel_path = Path::new(file_name);
        let mut components = rel_path.components();
        match (components.next(), components.next()) {
            (Some(Component::Normal(_)), None) => {}
            _ => {
                return Err(BusinessError::DatabaseError(
                    "Invalid backup file name: single filename required".to_string(),
                ));
            }
        }

        let dir_meta = fs::symlink_metadata(backup_dir).map_err(|_| {
            BusinessError::DatabaseError("Backup directory unavailable".to_string())
        })?;
        if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
            return Err(BusinessError::DatabaseError(
                "Invalid backup directory reference".to_string(),
            ));
        }

        let canon_dir = fs::canonicalize(backup_dir).map_err(|_| {
            BusinessError::DatabaseError("Backup directory unavailable".to_string())
        })?;

        let candidate = backup_dir.join(file_name);
        let target_meta = fs::symlink_metadata(&candidate).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                BusinessError::DatabaseError("Selected backup file does not exist.".to_string())
            } else {
                BusinessError::DatabaseError("Unable to access selected backup file.".to_string())
            }
        })?;

        if target_meta.file_type().is_symlink() {
            return Err(BusinessError::DatabaseError(
                "Invalid backup file reference: symlinks are not permitted.".to_string(),
            ));
        }
        if !target_meta.is_file() {
            return Err(BusinessError::DatabaseError(
                "Invalid backup target: expected a regular file.".to_string(),
            ));
        }

        let canon_target = fs::canonicalize(&candidate).map_err(|_| {
            BusinessError::DatabaseError("Unable to resolve selected backup file.".to_string())
        })?;

        if !canon_target.starts_with(&canon_dir)
            || canon_target.parent() != Some(canon_dir.as_path())
        {
            return Err(BusinessError::DatabaseError(
                "Invalid backup file path: target must reside inside the backup directory.".to_string(),
            ));
        }

        let final_meta = fs::symlink_metadata(&canon_target).map_err(|_| {
            BusinessError::DatabaseError("Unable to verify selected backup file.".to_string())
        })?;
        if final_meta.file_type().is_symlink() || !final_meta.is_file() {
            return Err(BusinessError::DatabaseError(
                "Invalid backup file reference.".to_string(),
            ));
        }

        Ok(canon_target)
    }

    /// Validates a backup package completely in an isolated sandbox.
    fn metadata_is_disallowed_backup_target(meta: &fs::Metadata) -> Result<(), BusinessError> {
        #[cfg(windows)]
        let is_reparse_point = {
            use std::os::windows::fs::MetadataExt;
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
            (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
        };
        #[cfg(not(windows))]
        let is_reparse_point = false;

        if meta.file_type().is_symlink() || is_reparse_point {
            return Err(BusinessError::DatabaseError(
                "Invalid backup file reference: symlinks are not permitted.".to_string(),
            ));
        }
        if !meta.is_file() {
            return Err(BusinessError::DatabaseError(
                "Invalid backup target: expected a regular file.".to_string(),
            ));
        }
        Ok(())
    }

    #[cfg(windows)]
    fn open_backup_file_no_follow(path: &Path) -> std::io::Result<fs::File> {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT opens the reparse point itself so symlinks/junctions are never traversed.
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
    }

    #[cfg(unix)]
    fn open_backup_file_no_follow(path: &Path) -> std::io::Result<fs::File> {
        use std::os::unix::fs::OpenOptionsExt;
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let o_nofollow: i32 = {
            #[cfg(any(target_arch = "aarch64", target_arch = "arm"))]
            { 0o100000 }
            #[cfg(not(any(target_arch = "aarch64", target_arch = "arm")))]
            { 0o400000 }
        };
        #[cfg(target_os = "macos")]
        let o_nofollow: i32 = 0x0100;
        #[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos")))]
        let o_nofollow: i32 = 0;

        fs::OpenOptions::new()
            .read(true)
            .custom_flags(o_nofollow)
            .open(path)
    }

    #[cfg(not(any(windows, unix)))]
    fn open_backup_file_no_follow(path: &Path) -> std::io::Result<fs::File> {
        fs::OpenOptions::new().read(true).open(path)
    }

    /// Reads a backup file exactly once through a single verified file handle, rejecting symlinks and non-regular files.
    fn open_and_read_backup_once(path: &Path) -> Result<Option<String>, BusinessError> {
        match fs::symlink_metadata(path) {
            Ok(meta) => Self::metadata_is_disallowed_backup_target(&meta)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => {
                return Err(BusinessError::DatabaseError(
                    "Unable to access backup file.".to_string(),
                ));
            }
        }

        let mut file = match Self::open_backup_file_no_follow(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => {
                return Err(BusinessError::DatabaseError(
                    "Unable to access backup file.".to_string(),
                ));
            }
        };

        // Re-check metadata on the opened handle before reading so swapped targets or reparse points cannot be traversed.
        let handle_meta = file.metadata().map_err(|_| {
            BusinessError::DatabaseError("Unable to inspect backup file.".to_string())
        })?;
        Self::metadata_is_disallowed_backup_target(&handle_meta)?;
        if handle_meta.len() > MAX_BACKUP_FILE_BYTES {
            return Err(BusinessError::DatabaseError(
                "Backup file exceeds maximum supported size (100 MB).".to_string(),
            ));
        }

        let mut content = String::new();
        file.read_to_string(&mut content).map_err(|_| {
            BusinessError::DatabaseError("Failed to read backup file.".to_string())
        })?;

        Ok(Some(content))
    }

    /// Validates in-memory backup JSON/checksum/sandbox pragmas and returns the verified SQLite bytes when valid.
    fn validate_and_extract_backup_content(
        content: &str,
        scratch_dir: &Path,
    ) -> (BackupValidationReport, Option<Vec<u8>>) {
        let mut errors = Vec::new();

        if content.trim().is_empty() {
            return (
                BackupValidationReport {
                    is_valid: false,
                    manifest: None,
                    integrity_check_passed: false,
                    foreign_key_check_passed: false,
                    schema_tables_passed: false,
                    business_invariants_passed: false,
                    tables_found: vec![],
                    compatibility_status: "CORRUPTED".to_string(),
                    errors: vec!["Backup file is empty.".to_string()],
                },
                None,
            );
        }

        if content.len() as u64 > MAX_BACKUP_FILE_BYTES {
            return (
                BackupValidationReport {
                    is_valid: false,
                    manifest: None,
                    integrity_check_passed: false,
                    foreign_key_check_passed: false,
                    schema_tables_passed: false,
                    business_invariants_passed: false,
                    tables_found: vec![],
                    compatibility_status: "INCOMPATIBLE".to_string(),
                    errors: vec!["Backup file exceeds maximum supported size (100 MB).".to_string()],
                },
                None,
            );
        }

        let mut package: BackupPackage = match serde_json::from_str(content) {
            Ok(pkg) => pkg,
            Err(e) => {
                return (
                    BackupValidationReport {
                        is_valid: false,
                        manifest: None,
                        integrity_check_passed: false,
                        foreign_key_check_passed: false,
                        schema_tables_passed: false,
                        business_invariants_passed: false,
                        tables_found: vec![],
                        compatibility_status: "CORRUPTED".to_string(),
                        errors: vec![format!("Invalid JSON package structure: {}", e)],
                    },
                    None,
                );
            }
        };

        package.manifest.created_at =
            crate::db::time::format_timestamp_to_iso(&package.manifest.created_at);

        // Version compatibility
        if package.manifest.backup_format_version == 0
            || package.manifest.backup_format_version > CURRENT_BACKUP_FORMAT_VERSION
        {
            errors.push(format!(
                "Incompatible backup format version {}. Current supported version is {}.",
                package.manifest.backup_format_version, CURRENT_BACKUP_FORMAT_VERSION
            ));
            return (
                BackupValidationReport {
                    is_valid: false,
                    manifest: Some(package.manifest),
                    integrity_check_passed: false,
                    foreign_key_check_passed: false,
                    schema_tables_passed: false,
                    business_invariants_passed: false,
                    tables_found: vec![],
                    compatibility_status: "INCOMPATIBLE".to_string(),
                    errors,
                },
                None,
            );
        }

        // Decode Base64
        let raw_bytes = match base64::engine::general_purpose::STANDARD.decode(&package.sqlite_snapshot_base64) {
            Ok(b) => b,
            Err(e) => {
                errors.push(format!("Corrupted base64 payload: {}", e));
                return (
                    BackupValidationReport {
                        is_valid: false,
                        manifest: Some(package.manifest),
                        integrity_check_passed: false,
                        foreign_key_check_passed: false,
                        schema_tables_passed: false,
                        business_invariants_passed: false,
                        tables_found: vec![],
                        compatibility_status: "CORRUPTED".to_string(),
                        errors,
                    },
                    None,
                );
            }
        };

        if raw_bytes.len() < SQLITE_MAGIC_HEADER.len()
            || &raw_bytes[..SQLITE_MAGIC_HEADER.len()] != SQLITE_MAGIC_HEADER
        {
            errors.push("Payload is not a valid SQLite 3 database file.".to_string());
            return (
                BackupValidationReport {
                    is_valid: false,
                    manifest: Some(package.manifest),
                    integrity_check_passed: false,
                    foreign_key_check_passed: false,
                    schema_tables_passed: false,
                    business_invariants_passed: false,
                    tables_found: vec![],
                    compatibility_status: "CORRUPTED".to_string(),
                    errors,
                },
                None,
            );
        }

        if package.manifest.payload_size_bytes > 0
            && raw_bytes.len() != package.manifest.payload_size_bytes
        {
            errors.push(format!(
                "Payload size mismatch: manifest declares {} bytes, decoded {} bytes.",
                package.manifest.payload_size_bytes,
                raw_bytes.len()
            ));
            return (
                BackupValidationReport {
                    is_valid: false,
                    manifest: Some(package.manifest),
                    integrity_check_passed: false,
                    foreign_key_check_passed: false,
                    schema_tables_passed: false,
                    business_invariants_passed: false,
                    tables_found: vec![],
                    compatibility_status: "CORRUPTED".to_string(),
                    errors,
                },
                None,
            );
        }

        // Verify SHA-256 Checksum
        let mut hasher = Sha256::new();
        hasher.update(&raw_bytes);
        let computed_checksum = hex::encode(hasher.finalize());

        if computed_checksum != package.manifest.checksum_sha256 {
            errors.push(format!(
                "SHA-256 checksum mismatch! Expected: {}, Computed: {}",
                package.manifest.checksum_sha256, computed_checksum
            ));
            return (
                BackupValidationReport {
                    is_valid: false,
                    manifest: Some(package.manifest),
                    integrity_check_passed: false,
                    foreign_key_check_passed: false,
                    schema_tables_passed: false,
                    business_invariants_passed: false,
                    tables_found: vec![],
                    compatibility_status: "CORRUPTED".to_string(),
                    errors,
                },
                None,
            );
        }

        // Write to isolated temporary database file inside the app-managed scratch directory for pragma checks
        let _ = fs::create_dir_all(scratch_dir);
        let temp_check_path = scratch_dir.join(format!("val_sandbox_{}.db", next_audit_token()));
        if let Err(e) = fs::write(&temp_check_path, &raw_bytes) {
            errors.push(format!("Failed to write sandbox database: {}", e));
            return (
                BackupValidationReport {
                    is_valid: false,
                    manifest: Some(package.manifest),
                    integrity_check_passed: false,
                    foreign_key_check_passed: false,
                    schema_tables_passed: false,
                    business_invariants_passed: false,
                    tables_found: vec![],
                    compatibility_status: "CORRUPTED".to_string(),
                    errors,
                },
                None,
            );
        }

        let isolated_conn = Connection::open(&temp_check_path);
        let isolated_conn = match isolated_conn {
            Ok(c) => c,
            Err(e) => {
                Self::cleanup_sqlite_scratch_file(&temp_check_path);
                errors.push(format!("SQLite failed to open candidate database: {}", e));
                return (
                    BackupValidationReport {
                        is_valid: false,
                        manifest: Some(package.manifest),
                        integrity_check_passed: false,
                        foreign_key_check_passed: false,
                        schema_tables_passed: false,
                        business_invariants_passed: false,
                        tables_found: vec![],
                        compatibility_status: "CORRUPTED".to_string(),
                        errors,
                    },
                    None,
                );
            }
        };

        // SQLite PRAGMA integrity_check
        let integrity: String = isolated_conn
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap_or_else(|e| format!("error: {}", e));
        let integrity_passed = integrity == "ok";
        if !integrity_passed {
            errors.push(format!("SQLite integrity check failed: {}", integrity));
        }

        // SQLite PRAGMA foreign_key_check
        let fk_check_res = isolated_conn.prepare("PRAGMA foreign_key_check").and_then(|mut s| {
            let rows = s.query_map([], |_| Ok(()))?;
            Ok(rows.count())
        });
        let fk_passed = match fk_check_res {
            Ok(0) => true,
            Ok(count) => {
                errors.push(format!(
                    "Foreign key check failed: {} violations detected",
                    count
                ));
                false
            }
            Err(e) => {
                errors.push(format!("Foreign key check query failed: {}", e));
                false
            }
        };

        // Check required core business tables
        let tables_found = crate::db::migration::get_all_tables(&isolated_conn).unwrap_or_default();
        let missing_tables: Vec<&str> = REQUIRED_CORE_TABLES
            .iter()
            .copied()
            .filter(|req| !tables_found.iter().any(|t| t == req))
            .collect();
        let schema_passed = missing_tables.is_empty();
        if !schema_passed {
            errors.push(format!(
                "Missing required business tables: {}",
                missing_tables.join(", ")
            ));
        }

        // Check schema_migrations for unknown / future versions
        let mut has_incompatible_schema = false;
        if tables_found.iter().any(|t| t == "schema_migrations") {
            match isolated_conn.prepare("SELECT version FROM schema_migrations") {
                Ok(mut stmt) => {
                    let versions_res = stmt
                        .query_map([], |r| r.get::<_, String>(0))
                        .and_then(|rows| rows.collect::<Result<Vec<_>, _>>());
                    match versions_res {
                        Ok(versions) => {
                            let unknown: Vec<String> = versions
                                .into_iter()
                                .filter(|v| !crate::db::migration::is_known_migration_version(v))
                                .collect();
                            if !unknown.is_empty() {
                                has_incompatible_schema = true;
                                errors.push(format!(
                                    "Backup contains unsupported/future schema migrations: {}",
                                    unknown.join(", ")
                                ));
                            }
                        }
                        Err(e) => {
                            errors.push(format!("Failed to read schema_migrations: {}", e));
                        }
                    }
                }
                Err(e) => {
                    errors.push(format!("Failed to inspect schema_migrations: {}", e));
                }
            }
        }

        // Invariant checks
        let invariants_passed = match isolated_conn.query_row(
            "SELECT COUNT(*) FROM users WHERE role = 'ADMIN' AND is_active = 1",
            [],
            |r| r.get::<_, i64>(0),
        ) {
            Ok(admin_count) if admin_count > 0 => true,
            Ok(_) => {
                errors.push("Restored database does not contain any active ADMIN user".to_string());
                false
            }
            Err(e) => {
                errors.push(format!("Failed to verify active ADMIN user invariant: {}", e));
                false
            }
        };

        drop(isolated_conn);
        Self::cleanup_sqlite_scratch_file(&temp_check_path);

        let is_valid = errors.is_empty();
        let status = if is_valid {
            "COMPATIBLE".to_string()
        } else if has_incompatible_schema {
            "INCOMPATIBLE".to_string()
        } else {
            "CORRUPTED".to_string()
        };

        let report = BackupValidationReport {
            is_valid,
            manifest: Some(package.manifest),
            integrity_check_passed: integrity_passed,
            foreign_key_check_passed: fk_passed,
            schema_tables_passed: schema_passed,
            business_invariants_passed: invariants_passed,
            tables_found,
            compatibility_status: status,
            errors,
        };

        let verified_bytes = if is_valid { Some(raw_bytes) } else { None };
        (report, verified_bytes)
    }

    pub fn validate_backup_file_in_scratch(
        path: &Path,
        scratch_dir: Option<&Path>,
    ) -> Result<BackupValidationReport, BusinessError> {
        let Some(content) = Self::open_and_read_backup_once(path)? else {
            return Ok(BackupValidationReport {
                is_valid: false,
                manifest: None,
                integrity_check_passed: false,
                foreign_key_check_passed: false,
                schema_tables_passed: false,
                business_invariants_passed: false,
                tables_found: vec![],
                compatibility_status: "CORRUPTED".to_string(),
                errors: vec!["Backup file does not exist.".to_string()],
            });
        };

        let scratch = Self::resolve_backup_scratch_dir(scratch_dir, None);
        let (report, _) = Self::validate_and_extract_backup_content(&content, &scratch);
        Ok(report)
    }

    pub fn validate_backup_file(path: &Path) -> Result<BackupValidationReport, BusinessError> {
        Self::validate_backup_file_in_scratch(path, None)
    }

    /// Restores a backup file into the active database with durable rollback protection.
    pub fn restore_backup_file(
        db: &DatabaseManager,
        identity: &AuthenticatedIdentity,
        file_path: &Path,
    ) -> Result<RestoreReport, BusinessError> {
        Self::restore_backup_file_in_scratch(db, identity, file_path, None)
    }

    /// Restores a backup file using an explicit app-managed scratch directory.
    pub fn restore_backup_file_in_scratch(
        db: &DatabaseManager,
        identity: &AuthenticatedIdentity,
        file_path: &Path,
        scratch_dir: Option<&Path>,
    ) -> Result<RestoreReport, BusinessError> {
        Self::restore_backup_file_with_post_validation_hook_and_scratch(
            db,
            identity,
            file_path,
            scratch_dir,
            || {},
        )
    }

    /// Single-read restore pipeline with an optional hook after validation for TOCTOU regression testing.
    #[doc(hidden)]
    pub fn restore_backup_file_with_post_validation_hook<F>(
        db: &DatabaseManager,
        identity: &AuthenticatedIdentity,
        file_path: &Path,
        after_validation_hook: F,
    ) -> Result<RestoreReport, BusinessError>
    where
        F: FnOnce(),
    {
        Self::restore_backup_file_with_post_validation_hook_and_scratch(
            db,
            identity,
            file_path,
            None,
            after_validation_hook,
        )
    }

    /// Single-read restore pipeline with explicit app-managed scratch directory and TOCTOU test hook.
    #[doc(hidden)]
    pub fn restore_backup_file_with_post_validation_hook_and_scratch<F>(
        db: &DatabaseManager,
        identity: &AuthenticatedIdentity,
        file_path: &Path,
        scratch_dir: Option<&Path>,
        after_validation_hook: F,
    ) -> Result<RestoreReport, BusinessError>
    where
        F: FnOnce(),
    {
        // Backend authorization enforcement: RESTORE IS STRICTLY ADMIN-ONLY
        if !identity.is_admin() {
            return Err(BusinessError::AdminAuthorizationRequired(
                "Restore operation requires Admin privileges".to_string(),
            ));
        }

        // Open and read the backup file exactly once from a verified regular-file handle.
        let content = Self::open_and_read_backup_once(file_path)?.ok_or_else(|| {
            BusinessError::DatabaseError("Selected backup file does not exist.".to_string())
        })?;

        let file_name = file_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
            .to_string();

        let token = next_audit_token();
        let now = crate::db::time::now_utc_iso();

        // 1. Audit log: RESTORE_ATTEMPT (avoid storing full filesystem paths in logs/errors)
        let _ = db.with_connection(|conn| {
            let audit_id = format!("aud_rst_att_{}", token);
            conn.execute(
                "INSERT INTO audit_logs (id, user_id, action, entity_type, entity_id, details, created_at)
                 VALUES (?1, ?2, 'RESTORE_ATTEMPT', 'BACKUP', ?3, ?4, ?5)",
                rusqlite::params![
                    audit_id,
                    identity.user_id(),
                    file_name,
                    serde_json::json!({ "fileName": file_name }).to_string(),
                    now
                ],
            )?;
            Ok(())
        });

        // 2. Pre-validate candidate in sandbox inside the app-managed scratch directory
        let scratch = Self::resolve_backup_scratch_dir(scratch_dir, Some(db));
        let (validation, validated_raw_bytes) =
            Self::validate_and_extract_backup_content(&content, &scratch);
        if !validation.is_valid {
            let err_msg = validation.errors.join("; ");
            let _ = db.with_connection(|conn| {
                let audit_id = format!("aud_rst_fail_{}", token);
                conn.execute(
                    "INSERT INTO audit_logs (id, user_id, action, entity_type, entity_id, details, created_at)
                     VALUES (?1, ?2, 'RESTORE_FAILURE', 'BACKUP', ?3, ?4, ?5)",
                    rusqlite::params![
                        audit_id,
                        identity.user_id(),
                        file_name,
                        serde_json::json!({ "reason": err_msg, "rolledBack": false }).to_string(),
                        crate::db::time::now_utc_iso()
                    ],
                )?;
                Ok(())
            });
            return Err(BusinessError::DatabaseError(format!(
                "Pre-restore validation failed: {}",
                err_msg
            )));
        }

        let raw_bytes = validated_raw_bytes.ok_or_else(|| {
            BusinessError::DatabaseError("Validated backup bytes were unavailable.".to_string())
        })?;
        let manifest_checksum = validation
            .manifest
            .as_ref()
            .map(|m| m.checksum_sha256.clone())
            .unwrap_or_default();

        // Test seam: any post-validation file replacement on disk cannot swap the restored bytes below.
        after_validation_hook();

        // 3. Write the exact validated snapshot bytes to an isolated candidate file in app-managed scratch storage
        let _ = fs::create_dir_all(&scratch);
        let candidate_path = scratch.join(format!("candidate_restore_{}.db", token));
        fs::write(&candidate_path, &raw_bytes).map_err(|e| {
            let _ = fs::remove_file(&candidate_path);
            BusinessError::DatabaseError(format!("Failed to write candidate database: {}", e))
        })?;

        // 4. Perform atomic switch with durable rollback guarantee
        let restore_res = db.restore_from_snapshot_file(&candidate_path);
        Self::cleanup_sqlite_scratch_file(&candidate_path);

        if let Err(e) = restore_res {
            if !db.is_recovery_locked() && !db.last_restore_db_changed() {
                let _ = db.with_connection(|conn| {
                    let audit_id = format!("aud_rst_fail_{}", token);
                    conn.execute(
                        "INSERT INTO audit_logs (id, user_id, action, entity_type, entity_id, details, created_at)
                         VALUES (?1, ?2, 'RESTORE_FAILURE', 'BACKUP', ?3, ?4, ?5)",
                        rusqlite::params![
                            audit_id,
                            identity.user_id(),
                            file_name,
                            serde_json::json!({ "reason": e.to_string(), "rolledBack": true }).to_string(),
                            crate::db::time::now_utc_iso()
                        ],
                    )?;
                    Ok(())
                });
            }
            return Err(e);
        }

        // 5. Gather post-restore stats and record RESTORE_SUCCESS
        // Choose an audit actor that exists in the restored users table (older backup may differ).
        let (table_counts, total_records) = db.with_connection(|conn| {
            let tables = crate::db::migration::get_all_tables(conn)?;
            let mut counts = HashMap::new();
            let mut total = 0i64;
            for table in tables {
                let count: i64 = conn
                    .query_row(&format!("SELECT COUNT(*) FROM \"{}\"", table), [], |r| r.get(0))
                    .unwrap_or(0);
                counts.insert(table, count);
                total += count;
            }

            let audit_actor: Option<String> = conn
                .query_row(
                    "SELECT id FROM users WHERE id = ?1 LIMIT 1",
                    rusqlite::params![identity.user_id()],
                    |r| r.get(0),
                )
                .ok()
                .or_else(|| {
                    conn.query_row(
                        "SELECT id FROM users WHERE role = 'ADMIN' AND is_active = 1 ORDER BY created_at ASC LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .ok()
                });

            if let Some(actor_id) = audit_actor {
                let attempt_id = format!("aud_rst_att_{}", token);
                let _ = conn.execute(
                    "INSERT OR REPLACE INTO audit_logs (id, user_id, action, entity_type, entity_id, details, created_at)
                     VALUES (?1, ?2, 'RESTORE_ATTEMPT', 'BACKUP', ?3, ?4, ?5)",
                    rusqlite::params![
                        attempt_id,
                        actor_id,
                        file_name,
                        serde_json::json!({ "fileName": file_name }).to_string(),
                        now
                    ],
                );

                let audit_id = format!("aud_rst_ok_{}", token);
                let success_details = serde_json::json!({
                    "fileName": file_name,
                    "totalRecords": total,
                    "manifestChecksum": manifest_checksum,
                })
                .to_string();

                let _ = conn.execute(
                    "INSERT INTO audit_logs (id, user_id, action, entity_type, entity_id, details, created_at)
                     VALUES (?1, ?2, 'RESTORE_SUCCESS', 'BACKUP', ?3, ?4, ?5)",
                    rusqlite::params![
                        audit_id,
                        actor_id,
                        file_name,
                        success_details,
                        crate::db::time::now_utc_iso()
                    ],
                );
            }

            Ok((counts, total))
        })?;

        Ok(RestoreReport {
            success: true,
            backup_id: token.to_string(),
            restored_at: crate::db::time::now_utc_iso(),
            table_counts,
            total_records,
            verification_passed: true,
            rolled_back: false,
            session_invalidated: false, // Set to true by IPC command layer upon clearing AuthSession
            message: "Database restored and verified successfully.".to_string(),
        })
    }

    /// Exports a validated backup package from app-private storage (Admin-only).
    /// Returns raw package JSON and metadata for platform-safe save/share without broad storage permissions.
    pub fn export_backup(
        db: &DatabaseManager,
        identity: &AuthenticatedIdentity,
        backup_dir: &Path,
        file_name: &str,
    ) -> Result<BackupExportPayload, BusinessError> {
        if !identity.is_admin() {
            return Err(BusinessError::AdminAuthorizationRequired(
                "Exporting backups requires Admin privileges".to_string(),
            ));
        }

        let target_path = Self::resolve_backup_path(backup_dir, file_name)?;
        let content_json = Self::open_and_read_backup_once(&target_path)?.ok_or_else(|| {
            BusinessError::DatabaseError("Selected backup file does not exist.".to_string())
        })?;

        let pkg: BackupPackage = serde_json::from_str(&content_json).map_err(|_| {
            BusinessError::DatabaseError("Selected backup file is corrupted or unreadable.".to_string())
        })?;
        let file_size_bytes = content_json.len() as u64;
        let checksum_sha256 = pkg.manifest.checksum_sha256.clone();
        let mut archive_hasher = Sha256::new();
        archive_hasher.update(content_json.as_bytes());
        let archive_sha256 = hex::encode(archive_hasher.finalize());

        let token = next_audit_token();
        let _ = db.with_connection(|conn| {
            let audit_id = format!("aud_bk_exp_{}", token);
            conn.execute(
                "INSERT INTO audit_logs (id, user_id, action, entity_type, entity_id, details, created_at)
                 VALUES (?1, ?2, 'BACKUP_EXPORT', 'BACKUP', ?3, ?4, ?5)",
                rusqlite::params![
                    audit_id,
                    identity.user_id(),
                    file_name,
                    serde_json::json!({
                        "fileName": file_name,
                        "snapshotChecksumSha256": checksum_sha256,
                        "archiveChecksumSha256": archive_sha256,
                        "fileSizeBytes": file_size_bytes
                    }).to_string(),
                    crate::db::time::now_utc_iso()
                ],
            )?;
            Ok(())
        });

        Ok(BackupExportPayload {
            file_name: file_name.to_string(),
            content_json,
            file_size_bytes,
            checksum_sha256,
            archive_sha256,
        })
    }

    /// Validates an externally supplied `.mosbackup` JSON string in isolated scratch storage
    /// without mutating the live database or requiring prior admin setup (safe read-only preview).
    pub fn validate_backup_content_in_scratch(
        scratch_dir: &Path,
        content_json: &str,
    ) -> BackupValidationReport {
        let scratch = Self::resolve_backup_scratch_dir(Some(scratch_dir), None);
        let (report, _) = Self::validate_and_extract_backup_content(content_json, &scratch);
        report
    }

    /// Recovers a complete Merchant OS store from an external `.mosbackup` archive strictly during
    /// first-run onboarding (`admin_count == 0`). Refuses immediately if any ADMIN account exists.
    pub fn recover_first_run_from_backup_content(
        db: &DatabaseManager,
        scratch_dir: &Path,
        content_json: &str,
    ) -> Result<RestoreReport, BusinessError> {
        let admin_count: i64 = db.with_connection(|conn| {
            let count = conn.query_row(
                "SELECT COUNT(*) FROM users WHERE role = 'ADMIN'",
                [],
                |r| r.get(0),
            )?;
            Ok(count)
        })?;
        if admin_count > 0 {
            return Err(BusinessError::AdminAuthorizationRequired(
                "First-run store recovery is only allowed before an administrator account exists. Sign in as Admin to restore.".to_string(),
            ));
        }

        if content_json.trim().is_empty() {
            return Err(BusinessError::DatabaseError(
                "Selected backup file is empty.".to_string(),
            ));
        }
        if content_json.len() as u64 > MAX_BACKUP_FILE_BYTES {
            return Err(BusinessError::DatabaseError(
                "Selected backup file exceeds maximum supported size (100 MB).".to_string(),
            ));
        }

        let scratch = Self::resolve_backup_scratch_dir(Some(scratch_dir), Some(db));
        let (validation, validated_raw_bytes) =
            Self::validate_and_extract_backup_content(content_json, &scratch);
        if !validation.is_valid {
            return Err(BusinessError::DatabaseError(format!(
                "Backup validation failed: {}",
                validation.errors.join("; ")
            )));
        }

        let raw_bytes = validated_raw_bytes.ok_or_else(|| {
            BusinessError::DatabaseError("Validated backup bytes were unavailable.".to_string())
        })?;

        let token = next_audit_token();
        let _ = fs::create_dir_all(&scratch);
        let candidate_path = scratch.join(format!("candidate_first_run_recover_{}.db", token));
        fs::write(&candidate_path, &raw_bytes).map_err(|e| {
            let _ = fs::remove_file(&candidate_path);
            BusinessError::DatabaseError(format!("Failed to write recovery candidate database: {}", e))
        })?;

        let restore_res = db.restore_from_snapshot_file(&candidate_path);
        Self::cleanup_sqlite_scratch_file(&candidate_path);
        restore_res?;

        let (table_counts, total_records) = db.with_connection(|conn| {
            let tables = crate::db::migration::get_all_tables(conn)?;
            let mut counts = HashMap::new();
            let mut total = 0i64;
            for table in tables {
                let count: i64 = conn
                    .query_row(&format!("SELECT COUNT(*) FROM \"{}\"", table), [], |r| r.get(0))
                    .unwrap_or(0);
                counts.insert(table, count);
                total += count;
            }
            Ok((counts, total))
        })?;

        Ok(RestoreReport {
            success: true,
            backup_id: token.to_string(),
            restored_at: crate::db::time::now_utc_iso(),
            table_counts,
            total_records,
            verification_passed: true,
            rolled_back: false,
            session_invalidated: true,
            message: "Store recovered and verified successfully. Sign in with the recovered administrator account.".to_string(),
        })
    }

    /// Imports an external `.mosbackup` package into app-private backup storage after full sandbox validation (Admin-only).
    /// Always assigns a server-generated safe filename so user-controlled filenames/paths can never escape `backup_dir`.
    pub fn import_backup(
        db: &DatabaseManager,
        identity: &AuthenticatedIdentity,
        backup_dir: &Path,
        scratch_dir: &Path,
        content_json: &str,
    ) -> Result<BackupMetadata, BusinessError> {
        if !identity.is_admin() {
            return Err(BusinessError::AdminAuthorizationRequired(
                "Importing backups requires Admin privileges".to_string(),
            ));
        }

        if content_json.trim().is_empty() {
            return Err(BusinessError::DatabaseError(
                "Imported backup file is empty.".to_string(),
            ));
        }
        if content_json.len() as u64 > MAX_BACKUP_FILE_BYTES {
            return Err(BusinessError::DatabaseError(
                "Imported backup file exceeds maximum supported size (100 MB).".to_string(),
            ));
        }

        let (validation, _) = Self::validate_and_extract_backup_content(content_json, scratch_dir);
        if !validation.is_valid {
            return Err(BusinessError::DatabaseError(format!(
                "Imported backup rejected: {}",
                validation.errors.join("; ")
            )));
        }

        let manifest = validation.manifest.ok_or_else(|| {
            BusinessError::DatabaseError("Imported backup is missing a valid manifest.".to_string())
        })?;

        let _ = fs::create_dir_all(backup_dir);
        let file_token = next_audit_token();
        let safe_biz_id: String = manifest
            .business_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .take(48)
            .collect();
        let safe_biz_id = if safe_biz_id.is_empty() {
            "biz_default".to_string()
        } else {
            safe_biz_id
        };
        let file_name = format!("backup_manual_imported_{}_{}.mosbackup", safe_biz_id, file_token);
        let temp_path = backup_dir.join(format!("{}.tmp", file_name));
        let final_path = backup_dir.join(&file_name);

        if let Err(e) = fs::write(&temp_path, content_json.as_bytes()) {
            let _ = fs::remove_file(&temp_path);
            return Err(BusinessError::DatabaseError(format!(
                "Failed to write imported backup: {}",
                e
            )));
        }
        if let Err(e) = fs::rename(&temp_path, &final_path) {
            let _ = fs::remove_file(&temp_path);
            return Err(BusinessError::DatabaseError(format!(
                "Failed to finalize imported backup: {}",
                e
            )));
        }

        let file_size = fs::metadata(&final_path).map(|m| m.len()).unwrap_or(0);
        let _ = db.with_connection(|conn| {
            let audit_id = format!("aud_bk_imp_{}", file_token);
            conn.execute(
                "INSERT INTO audit_logs (id, user_id, action, entity_type, entity_id, details, created_at)
                 VALUES (?1, ?2, 'BACKUP_IMPORT', 'BACKUP', ?3, ?4, ?5)",
                rusqlite::params![
                    audit_id,
                    identity.user_id(),
                    file_name,
                    serde_json::json!({
                        "fileName": file_name,
                        "checksum": manifest.checksum_sha256,
                        "totalRecords": manifest.total_records,
                        "fileSizeBytes": file_size,
                    }).to_string(),
                    crate::db::time::now_utc_iso()
                ],
            )?;
            Ok(())
        });

        Ok(BackupMetadata {
            id: file_name.trim_end_matches(".mosbackup").to_string(),
            backup_type: "MANUAL".to_string(),
            backup_format_version: manifest.backup_format_version,
            app_version: manifest.app_version,
            created_at: crate::db::time::format_timestamp_to_iso(&manifest.created_at),
            business_id: manifest.business_id,
            business_name: manifest.business_name,
            checksum_sha256: manifest.checksum_sha256,
            file_size_bytes: file_size,
            payload_size_bytes: manifest.payload_size_bytes,
            table_counts: manifest.table_counts,
            total_records: manifest.total_records,
            file_name,
        })
    }

    /// Enforces auto-backup retention policy (strictly keeping the newest `max_keep` auto backups).
    /// Manual backups (including imported backups) are never deleted during this cleanup.
    /// Uses manifest ISO `created_at` (with filename/mtime fallback) so ordering is deterministic on Android.
    pub fn apply_auto_retention(backup_dir: &Path, max_keep: usize) -> Result<Option<String>, BusinessError> {
        let mut auto_files: Vec<(PathBuf, String, u128, String)> = Vec::new();

        if let Ok(entries) = fs::read_dir(backup_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("mosbackup") {
                    continue;
                }
                let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
                if !file_name.starts_with("backup_auto_") {
                    continue;
                }
                let meta = match fs::symlink_metadata(&path) {
                    Ok(m) if !m.file_type().is_symlink() && m.is_file() => m,
                    _ => continue,
                };
                let mtime_ms = meta
                    .modified()
                    .or_else(|_| meta.created())
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis())
                    .unwrap_or(0);
                let manifest_ts = Self::open_and_read_backup_once(&path)
                    .ok()
                    .flatten()
                    .and_then(|c| serde_json::from_str::<BackupPackage>(&c).ok())
                    .map(|pkg| crate::db::time::format_timestamp_to_iso(&pkg.manifest.created_at))
                    .unwrap_or_default();

                auto_files.push((path, manifest_ts, mtime_ms, file_name));
            }
        }

        // Sort ascending (oldest first) using ISO created_at, then mtime, then file name
        auto_files.sort_by(|a, b| a.1.cmp(&b.1).then(a.2.cmp(&b.2)).then(a.3.cmp(&b.3)));

        let mut removed_name = None;
        if auto_files.len() > max_keep {
            let excess = auto_files.len() - max_keep;
            for i in 0..excess {
                let (path, _, _, name) = &auto_files[i];
                let _ = fs::remove_file(path);
                if removed_name.is_none() {
                    removed_name = Some(name.clone());
                }
            }
        }

        Ok(removed_name)
    }

    /// Lists all valid-JSON backups in the specified directory, sorted descending by normalized creation time.
    /// Also returns the count of corrupted/unreadable `.mosbackup` files encountered (skips symlinks safely).
    pub fn list_backups_with_corrupted_count(
        backup_dir: &Path,
    ) -> Result<(Vec<BackupMetadata>, usize), BusinessError> {
        let mut list = Vec::new();
        let mut corrupted_count = 0usize;

        if let Ok(entries) = fs::read_dir(backup_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("mosbackup") {
                    continue;
                }
                let meta = match fs::symlink_metadata(&path) {
                    Ok(m) if !m.file_type().is_symlink() && m.is_file() => m,
                    _ => continue,
                };
                let file_size = meta.len();
                let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();

                match Self::open_and_read_backup_once(&path) {
                    Ok(Some(content)) => match serde_json::from_str::<BackupPackage>(&content) {
                        Ok(pkg) => {
                            let m = pkg.manifest;
                            let id = file_name.trim_end_matches(".mosbackup").to_string();
                            let created_at = crate::db::time::format_timestamp_to_iso(&m.created_at);
                            list.push(BackupMetadata {
                                id,
                                backup_type: m.backup_type,
                                backup_format_version: m.backup_format_version,
                                app_version: m.app_version,
                                created_at,
                                business_id: m.business_id,
                                business_name: m.business_name,
                                checksum_sha256: m.checksum_sha256,
                                file_size_bytes: file_size,
                                payload_size_bytes: m.payload_size_bytes,
                                table_counts: m.table_counts,
                                total_records: m.total_records,
                                file_name,
                            });
                        }
                        Err(_) => corrupted_count += 1,
                    },
                    _ => corrupted_count += 1,
                }
            }
        }

        // Sort descending (newest first)
        list.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.file_name.cmp(&a.file_name)));
        Ok((list, corrupted_count))
    }

    /// Lists all backups in the specified directory, sorted descending by creation time.
    pub fn list_backups(backup_dir: &Path) -> Result<Vec<BackupMetadata>, BusinessError> {
        let (list, _) = Self::list_backups_with_corrupted_count(backup_dir)?;
        Ok(list)
    }

    /// Triggers automatic backup on behalf of an authorized user session if eligible
    /// (`auto_backup_enabled` AND internet available).
    pub fn trigger_auto_backup(
        db: &DatabaseManager,
        identity: &AuthenticatedIdentity,
        internet_available: bool,
        target_dir: Option<&Path>,
    ) -> Result<Option<BackupMetadata>, BusinessError> {
        db.with_connection(|conn| {
            AuthorizationService::authorize(conn, identity, PermissionKey::BackupRestore.as_str())
                .map_err(|e| {
                    BusinessError::AdminAuthorizationRequired(format!(
                        "Automatic backup trigger denied: {}",
                        e
                    ))
                })
        })?;

        Self::run_auto_backup_inner(db, Some(identity.user_id()), internet_available, target_dir)
    }

    /// Explicit trusted internal scheduler entrypoint for automatic scheduled backups.
    /// Not exposed as an IPC command; runs without requiring or spoofing an employee session.
    pub fn run_scheduled_auto_backup(
        db: &DatabaseManager,
        internet_available: bool,
        target_dir: Option<&Path>,
    ) -> Result<Option<BackupMetadata>, BusinessError> {
        Self::run_auto_backup_inner(db, None, internet_available, target_dir)
    }

    fn run_auto_backup_inner(
        db: &DatabaseManager,
        actor_user_id: Option<&str>,
        internet_available: bool,
        target_dir: Option<&Path>,
    ) -> Result<Option<BackupMetadata>, BusinessError> {
        let backup_dir = match target_dir {
            Some(p) => p.to_path_buf(),
            None => Self::get_default_backup_dir(db),
        };

        let settings = Self::get_settings(db, &backup_dir)?;
        if !settings.auto_backup_enabled {
            return Ok(None);
        }

        // Network is a scheduler/policy condition (Guardrail 4)
        if !internet_available {
            return Ok(None);
        }

        // Duplicate prevention: at most one automatic backup per UTC calendar date
        let today_prefix = crate::db::time::now_utc_iso().chars().take(10).collect::<String>();
        if let Some(last_auto) = settings.last_auto_backup_at.as_deref() {
            if last_auto.starts_with(&today_prefix) && settings.auto_backups_count > 0 {
                return Ok(None);
            }
        }

        // Create automatic backup
        let meta = Self::create_backup_internal(db, actor_user_id, "AUTO", None, Some(&backup_dir))?;

        // Apply 7-backup retention limit
        let _ = Self::apply_auto_retention(&backup_dir, AUTO_BACKUP_RETENTION_LIMIT);

        Ok(Some(meta))
    }
}
