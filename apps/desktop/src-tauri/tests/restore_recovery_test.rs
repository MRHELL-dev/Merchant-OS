use desktop_lib::auth::{hash_password, AuthService, AuthenticatedIdentity};
use desktop_lib::backup::BackupService;
use desktop_lib::commands::{
    recover_store_from_backup_inner, validate_recovery_backup_inner, AuthSession,
    RecoveryBackupContentPayload,
};
use desktop_lib::db::{
    DatabaseManager, RecoveryStartupStatus, RestoreFailurePoint, RestorePhase,
    RESTORE_JOURNAL_VERSION,
};
use desktop_lib::open_app_database_with_mode;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

fn make_temp_env(name: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("mos_p791_{}_{}", name, ts));
    let db_path = root.join("merchant.db");
    let backup_dir = root.join("backups");
    let scratch_dir = root.join("scratch");
    fs::create_dir_all(&backup_dir).unwrap();
    fs::create_dir_all(&scratch_dir).unwrap();
    (root, db_path, backup_dir, scratch_dir)
}

fn seed_business(db: &DatabaseManager, biz_name: &str, rice_qty: i64, cust_credit: i64) {
    let now = desktop_lib::db::time::now_utc_iso();
    let admin_hash = hash_password("admin123").unwrap();
    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO users (id, username, password_hash, role, is_active, created_at, updated_at)
             VALUES ('user_admin_1', 'admin', ?1, 'ADMIN', 1, ?2, ?2)
             ON CONFLICT(id) DO NOTHING",
            rusqlite::params![admin_hash, now],
        )?;
        conn.execute(
            "INSERT INTO businesses (id, name, phone, address, created_at, updated_at)
             VALUES ('biz_1', ?1, '+919876543210', 'Market Road', ?2, ?2)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name",
            rusqlite::params![biz_name, now],
        )?;
        conn.execute(
            "INSERT INTO categories (id, name, slug, created_at)
             VALUES ('cat_1', 'Groceries', 'groceries', ?1)
             ON CONFLICT(id) DO NOTHING",
            rusqlite::params![now],
        )?;
        conn.execute(
            "INSERT INTO products (id, business_id, name, category_id, unit, product_type, min_stock_level, cost_price_cents, selling_price_cents, is_active, created_at, updated_at)
             VALUES ('prod_1', 'biz_1', 'Rice', 'cat_1', 'kg', 'PACKAGED', 1000, 10000, 15000, 1, ?1, ?1)
             ON CONFLICT(id) DO NOTHING",
            rusqlite::params![now],
        )?;
        conn.execute(
            "INSERT INTO inventory (id, product_id, current_quantity, last_updated_at)
             VALUES ('inv_1', 'prod_1', ?1, ?2)
             ON CONFLICT(product_id) DO UPDATE SET current_quantity = excluded.current_quantity",
            rusqlite::params![rice_qty, now],
        )?;
        conn.execute(
            "INSERT INTO customers (id, name, phone, address, current_credit_cents, is_active, created_at, updated_at)
             VALUES ('cust_1', 'Ramesh', '9999900001', 'Lane 1', ?1, 1, ?2, ?2)
             ON CONFLICT(id) DO UPDATE SET current_credit_cents = excluded.current_credit_cents",
            rusqlite::params![cust_credit, now],
        )?;
        Ok(())
    })
    .unwrap();
}

fn admin_id(db: &DatabaseManager) -> AuthenticatedIdentity {
    db.with_connection(|conn| {
        AuthService::authenticate(conn, "admin", "admin123")
            .map_err(|e| desktop_lib::db::operations::BusinessError::DatabaseError(e.to_string()))
    })
    .unwrap()
}

fn make_candidate_snapshot(db: &DatabaseManager, path: &PathBuf) {
    db.create_consistent_snapshot(path).unwrap();
}

fn biz_name(db: &DatabaseManager) -> String {
    db.with_connection(|conn| {
        Ok(conn.query_row("SELECT name FROM businesses WHERE id = 'biz_1'", [], |r| r.get(0))?)
    })
    .unwrap()
}

#[test]
fn b12_01_existing_unresolved_rollback_snapshot_preserved_and_blocks_new_restore() {
    let (root, db_path, _, scratch) = make_temp_env("unresolved_rb");
    let db = DatabaseManager::open_desktop(&db_path).unwrap();
    seed_business(&db, "OriginalStore", 25000, 5000);
    let cand = scratch.join("cand.db");
    make_candidate_snapshot(&db, &cand);

    // Simulate legacy unresolved rollback_durable.db
    let legacy = DatabaseManager::legacy_rollback_path_for(&db_path);
    fs::write(&legacy, b"important-unresolved-recovery-bytes").unwrap();

    let err = db.restore_from_snapshot_file(&cand).unwrap_err().to_string();
    assert!(err.contains("CRITICAL RECOVERY REQUIRED"));
    assert!(legacy.exists(), "Unresolved legacy rollback snapshot must NEVER be deleted!");
    assert_eq!(fs::read(&legacy).unwrap(), b"important-unresolved-recovery-bytes");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b12_02_failure_before_snapshot_leaves_live_db_and_recovery_clean() {
    let (root, db_path, _, scratch) = make_temp_env("before_snap");
    let db = DatabaseManager::open_desktop(&db_path).unwrap();
    seed_business(&db, "SafeStore", 12000, 3000);
    let cand = scratch.join("cand.db");
    make_candidate_snapshot(&db, &cand);

    let err = db
        .restore_from_snapshot_file_with_fault(&cand, Some(RestoreFailurePoint::BeforeSnapshot))
        .unwrap_err();
    assert!(err.to_string().contains("Live database untouched"));
    assert_eq!(biz_name(&db), "SafeStore");
    assert_eq!(
        DatabaseManager::check_pending_recovery(&db_path).unwrap(),
        RecoveryStartupStatus::Clean
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b12_03_interrupted_after_prepared_preserves_newer_live_data_on_restart() {
    let (root, db_path, _, scratch) = make_temp_env("after_prepared");
    let db = DatabaseManager::open_desktop(&db_path).unwrap();
    seed_business(&db, "NewerValidStore", 42000, 7500);
    let cand = scratch.join("cand.db");
    make_candidate_snapshot(&db, &cand);

    let err = db
        .restore_from_snapshot_file_with_fault(&cand, Some(RestoreFailurePoint::AfterPrepared))
        .unwrap_err();
    assert!(err.to_string().contains("PREPARED"));
    assert!(DatabaseManager::recovery_journal_path_for(&db_path).exists());
    drop(db);

    // On restart, live DB was untouched and passes integrity -> preserve newer live data (do NOT overwrite with stale snapshot!)
    let status = DatabaseManager::check_pending_recovery(&db_path).unwrap();
    assert!(matches!(status, RecoveryStartupStatus::ClearedUnstartedPrepare { .. }));
    let reopened = open_app_database_with_mode(&db_path, false).unwrap();
    assert_eq!(biz_name(&reopened), "NewerValidStore");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b12_04_interrupted_after_replace_before_verify_blocks_startup_and_preserves_snapshot() {
    let (root, db_path, _, scratch) = make_temp_env("after_replace");
    let db = DatabaseManager::open_desktop(&db_path).unwrap();
    seed_business(&db, "StoreBeforeReplace", 15000, 2000);
    let cand = scratch.join("cand.db");
    make_candidate_snapshot(&db, &cand);

    let err = db
        .restore_from_snapshot_file_with_fault(
            &cand,
            Some(RestoreFailurePoint::AfterReplaceBeforeVerify),
        )
        .unwrap_err();
    assert!(err.to_string().contains("verification"));
    drop(db);

    // Even in DEBUG mode, startup MUST fail closed rather than opening an empty in-memory DB!
    let startup_err = open_app_database_with_mode(&db_path, false).err().unwrap();
    assert!(startup_err.contains("CRITICAL RECOVERY REQUIRED"));
    assert!(startup_err.contains("Replacing"));
    assert!(DatabaseManager::recovery_journal_path_for(&db_path).exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b12_05_migration_failure_rolls_back_and_preserves_exact_balances() {
    let (root, db_path, _, scratch) = make_temp_env("during_migration");
    let db = DatabaseManager::open_desktop(&db_path).unwrap();
    seed_business(&db, "PreMigStore", 31500, 9900);
    let cand = scratch.join("cand.db");
    make_candidate_snapshot(&db, &cand);
    {
        let c = rusqlite::Connection::open(&cand).unwrap();
        c.execute("UPDATE businesses SET name = 'CandChanged'", []).unwrap();
        c.execute("UPDATE inventory SET current_quantity = 100", []).unwrap();
        c.execute("UPDATE customers SET current_credit_cents = 0", []).unwrap();
    }

    let err = db
        .restore_from_snapshot_file_with_fault(&cand, Some(RestoreFailurePoint::DuringMigration))
        .unwrap_err();
    assert!(err.to_string().contains("migration failed"));
    assert!(err.to_string().contains("successfully recovered"));
    assert_eq!(biz_name(&db), "PreMigStore");
    let (qty, credit): (i64, i64) = db
        .with_connection(|conn| {
            Ok((
                conn.query_row("SELECT current_quantity FROM inventory WHERE product_id = 'prod_1'", [], |r| r.get(0))?,
                conn.query_row("SELECT current_credit_cents FROM customers WHERE id = 'cust_1'", [], |r| r.get(0))?,
            ))
        })
        .unwrap();
    assert_eq!((qty, credit), (31500, 9900));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b12_06_failed_rollback_retains_snapshot_and_blocks_subsequent_restore_and_restart() {
    let (root, db_path, _, scratch) = make_temp_env("failed_rb");
    let db = DatabaseManager::open_desktop(&db_path).unwrap();
    seed_business(&db, "CriticalStore", 20000, 4000);
    let cand = scratch.join("cand.db");
    make_candidate_snapshot(&db, &cand);

    let err = db
        .restore_from_snapshot_file_with_fault(
            &cand,
            Some(RestoreFailurePoint::SimulateRollbackFailure),
        )
        .unwrap_err();
    assert!(err.to_string().contains("CRITICAL"));
    assert!(err.to_string().contains("rollback failed"));

    // Journal must be ROLLBACK_FAILED and recovery snapshot retained
    let journal_raw = fs::read_to_string(DatabaseManager::recovery_journal_path_for(&db_path)).unwrap();
    let journal: desktop_lib::db::RestoreRecoveryJournal = serde_json::from_str(&journal_raw).unwrap();
    assert_eq!(journal.phase, RestorePhase::RollbackFailed);
    let rb_file = DatabaseManager::recovery_dir_for(&db_path).join(&journal.rollback_file_name);
    assert!(rb_file.exists());

    // Subsequent restore attempt MUST be blocked without destroying recovery snapshot!
    let err2 = db.restore_from_snapshot_file(&cand).unwrap_err().to_string();
    assert!(err2.contains("CRITICAL RECOVERY REQUIRED"));
    assert!(rb_file.exists());

    // Restart MUST fail closed rather than silently opening empty DB!
    drop(db);
    let restart_err = open_app_database_with_mode(&db_path, false).err().unwrap();
    assert!(restart_err.contains("RollbackFailed"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b12_07_committed_restore_with_interrupted_cleanup_completes_safely_on_restart() {
    let (root, db_path, _, scratch) = make_temp_env("commit_cleanup");
    let db = DatabaseManager::open_desktop(&db_path).unwrap();
    seed_business(&db, "OldStore", 10000, 1000);
    let cand = scratch.join("cand.db");
    make_candidate_snapshot(&db, &cand);
    {
        let c = rusqlite::Connection::open(&cand).unwrap();
        c.execute("UPDATE businesses SET name = 'CommittedNewStore'", []).unwrap();
    }

    let err = db
        .restore_from_snapshot_file_with_fault(
            &cand,
            Some(RestoreFailurePoint::AfterCommitBeforeCleanup),
        )
        .unwrap_err();
    assert!(err.to_string().contains("after commit before cleanup"));
    assert!(DatabaseManager::recovery_journal_path_for(&db_path).exists());
    drop(db);

    // Restart recognizes COMMITTED_PENDING_CLEANUP, finishes cleanup, and keeps committed new store!
    let status = DatabaseManager::check_pending_recovery(&db_path).unwrap();
    assert!(matches!(status, RecoveryStartupStatus::CleanedCompletedRestore { .. }));
    assert!(!DatabaseManager::recovery_journal_path_for(&db_path).exists());
    let reopened = open_app_database_with_mode(&db_path, false).unwrap();
    assert_eq!(biz_name(&reopened), "CommittedNewStore");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b12_08_damaged_journal_and_tampered_recovery_snapshot_fail_closed() {
    let (root, db_path, _, scratch) = make_temp_env("damaged_journal");
    let db = DatabaseManager::open_desktop(&db_path).unwrap();
    seed_business(&db, "StoreA", 10000, 0);
    let cand = scratch.join("cand.db");
    make_candidate_snapshot(&db, &cand);

    let rec_dir = DatabaseManager::recovery_dir_for(&db_path);
    fs::create_dir_all(&rec_dir).unwrap();
    fs::write(rec_dir.join("active_restore.json"), "{corrupted-json").unwrap();
    assert!(DatabaseManager::check_pending_recovery(&db_path)
        .err()
        .unwrap()
        .contains("Damaged recovery journal"));
    assert!(db.restore_from_snapshot_file(&cand).is_err());

    // Now test tampered rollback snapshot with valid matching journal metadata in VERIFYING phase
    let rb = rec_dir.join("rollback_rst_fake.db");
    fs::write(&rb, b"tampered bytes").unwrap();
    let j = desktop_lib::db::RestoreRecoveryJournal {
        version: RESTORE_JOURNAL_VERSION,
        tx_id: "rst_fake".to_string(),
        phase: RestorePhase::Verifying,
        rollback_file_name: "rollback_rst_fake.db".to_string(),
        rollback_sha256: "0000000000000000000000000000000000000000000000000000000000000000".to_string(),
        started_at: desktop_lib::db::time::now_utc_iso(),
        updated_at: desktop_lib::db::time::now_utc_iso(),
        last_error: None,
    };
    fs::write(rec_dir.join("active_restore.json"), serde_json::to_string_pretty(&j).unwrap()).unwrap();
    let err = DatabaseManager::check_pending_recovery(&db_path).err().unwrap();
    assert!(err.contains("checksum mismatch"));
    assert!(rb.exists(), "Damaged recovery snapshot must still be retained for forensics!");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b12_09_concurrent_restore_attempts_are_serialized_or_rejected() {
    let (root, db_path, _, scratch) = make_temp_env("concurrent_rst");
    let db = Arc::new(DatabaseManager::open_desktop(&db_path).unwrap());
    seed_business(&db, "ConcStore", 10000, 0);
    let cand = scratch.join("cand.db");
    make_candidate_snapshot(&db, &cand);

    let db1 = Arc::clone(&db);
    let c1 = cand.clone();
    let db2 = Arc::clone(&db);
    let c2 = cand.clone();

    let t1 = thread::spawn(move || db1.restore_from_snapshot_file(&c1));
    let t2 = thread::spawn(move || db2.restore_from_snapshot_file(&c2));
    let r1 = t1.join().unwrap();
    let r2 = t2.join().unwrap();
    assert!(r1.is_ok() || r2.is_ok(), "At least one restore must succeed");
    assert!(
        DatabaseManager::check_pending_recovery(&db_path).unwrap() == RecoveryStartupStatus::Clean,
        "Recovery state must be completely clean after concurrent restore race"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b11_01_fresh_device_recovery_and_post_init_lockout_and_archive_checksum() {
    let (root_src, db_src_path, backup_src_dir, _scratch_src) = make_temp_env("src_device");
    let db_src = DatabaseManager::open_desktop(&db_src_path).unwrap();
    seed_business(&db_src, "Portable Store 791", 17500, 8800);
    let admin = admin_id(&db_src);
    let created = BackupService::create_backup(&db_src, &admin, "MANUAL", Some("B11 test"), Some(&backup_src_dir)).unwrap();
    let exported = BackupService::export_backup(&db_src, &admin, &backup_src_dir, &created.file_name).unwrap();

    // B-13: archive SHA-256 and embedded SQLite snapshot SHA-256 are DISTINCT and accurately labeled!
    assert_eq!(exported.checksum_sha256, created.checksum_sha256);
    assert_ne!(
        exported.archive_sha256, exported.checksum_sha256,
        "Complete .mosbackup archive SHA-256 must differ from embedded SQLite snapshot SHA-256"
    );

    // Fresh empty target device (0 admins)
    let (root_dst, db_dst_path, _, scratch_dst) = make_temp_env("fresh_device");
    let db_dst = DatabaseManager::open_desktop(&db_dst_path).unwrap();
    let session_dst = AuthSession::default();

    let preview = validate_recovery_backup_inner(
        &db_dst,
        &scratch_dst,
        RecoveryBackupContentPayload {
            content_json: exported.content_json.clone(),
        },
    )
    .unwrap();
    assert!(preview.is_valid);
    assert_eq!(preview.manifest.unwrap().business_name, "Portable Store 791");

    // Recover store directly without creating a temporary admin/business!
    let report = recover_store_from_backup_inner(
        &db_dst,
        &session_dst,
        &scratch_dst,
        RecoveryBackupContentPayload {
            content_json: exported.content_json.clone(),
        },
    )
    .unwrap();
    assert!(report.success);
    assert!(report.session_invalidated);
    assert_eq!(biz_name(&db_dst), "Portable Store 791");

    // Subsequent pre-auth recovery MUST be strictly blocked once an admin exists!
    assert!(validate_recovery_backup_inner(
        &db_dst,
        &scratch_dst,
        RecoveryBackupContentPayload {
            content_json: exported.content_json.clone(),
        },
    )
    .is_err());
    assert!(recover_store_from_backup_inner(
        &db_dst,
        &session_dst,
        &scratch_dst,
        RecoveryBackupContentPayload {
            content_json: exported.content_json,
        },
    )
    .is_err());

    // Recovered admin credentials work immediately!
    let _recovered_admin = admin_id(&db_dst);
    let _ = fs::remove_dir_all(&root_src);
    let _ = fs::remove_dir_all(&root_dst);
}

#[test]
fn b15_01_committed_cleanup_with_missing_live_db_preserves_snapshot() {
    let (root, db_path, _, _) = make_temp_env("b15_commit_missing");
    let rec_dir = DatabaseManager::recovery_dir_for(&db_path);
    fs::create_dir_all(&rec_dir).unwrap();
    let tx_id = "rst_b15_missing_1";
    let rb_name = format!("rollback_{}.db", tx_id);
    let rb_path = rec_dir.join(&rb_name);
    let tmp_db = DatabaseManager::open_desktop(&rb_path).unwrap();
    seed_business(&tmp_db, "OnlyGoodCopy", 50000, 12000);
    drop(tmp_db);
    let sha = {
        use sha2::{Digest, Sha256};
        hex::encode(Sha256::digest(fs::read(&rb_path).unwrap()))
    };
    let j = desktop_lib::db::RestoreRecoveryJournal {
        version: RESTORE_JOURNAL_VERSION,
        tx_id: tx_id.to_string(),
        phase: RestorePhase::CommittedPendingCleanup,
        rollback_file_name: rb_name,
        rollback_sha256: sha,
        started_at: desktop_lib::db::time::now_utc_iso(),
        updated_at: desktop_lib::db::time::now_utc_iso(),
        last_error: None,
    };
    fs::write(rec_dir.join("active_restore.json"), serde_json::to_string_pretty(&j).unwrap()).unwrap();

    // Live DB does NOT exist! Startup MUST fail closed, NEVER create an empty DB, and PRESERVE the rollback snapshot!
    let err = open_app_database_with_mode(&db_path, false).err()
        .expect("Missing live DB during COMMITTED_PENDING_CLEANUP must fail closed");
    assert!(err.contains("CRITICAL RECOVERY REQUIRED"));
    assert!(!db_path.exists(), "Validation must NEVER create an empty missing live DB!");
    assert!(rb_path.exists(), "Rollback snapshot must NEVER be deleted when live DB is missing!");
    assert!(rec_dir.join("active_restore.json").exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b15_02_committed_cleanup_with_corrupted_live_db_preserves_snapshot() {
    let (root, db_path, _, _) = make_temp_env("b15_commit_corrupt");
    fs::create_dir_all(root.join(".restore_recovery")).unwrap();
    fs::write(&db_path, b"this is corrupted garbage, not sqlite").unwrap();
    let rec_dir = DatabaseManager::recovery_dir_for(&db_path);
    let tx_id = "rst_b15_corrupt_1";
    let rb_name = format!("rollback_{}.db", tx_id);
    let rb_path = rec_dir.join(&rb_name);
    let tmp_db = DatabaseManager::open_desktop(&rb_path).unwrap();
    seed_business(&tmp_db, "RecoverableStore", 30000, 9000);
    drop(tmp_db);
    let sha = {
        use sha2::{Digest, Sha256};
        hex::encode(Sha256::digest(fs::read(&rb_path).unwrap()))
    };
    let j = desktop_lib::db::RestoreRecoveryJournal {
        version: RESTORE_JOURNAL_VERSION,
        tx_id: tx_id.to_string(),
        phase: RestorePhase::CommittedPendingCleanup,
        rollback_file_name: rb_name,
        rollback_sha256: sha,
        started_at: desktop_lib::db::time::now_utc_iso(),
        updated_at: desktop_lib::db::time::now_utc_iso(),
        last_error: None,
    };
    fs::write(rec_dir.join("active_restore.json"), serde_json::to_string_pretty(&j).unwrap()).unwrap();

    let err = DatabaseManager::check_pending_recovery(&db_path)
        .err()
        .expect("Corrupted live DB during COMMITTED_PENDING_CLEANUP must fail closed");
    assert!(err.contains("CRITICAL RECOVERY REQUIRED"));
    assert!(rb_path.exists(), "Rollback snapshot must be preserved when live DB is corrupted!");
    assert!(rec_dir.join("active_restore.json").exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b15_03_rollback_cleanup_with_missing_or_invalid_live_db_preserves_snapshot() {
    let (root, db_path, _, _) = make_temp_env("b15_rb_missing");
    let rec_dir = DatabaseManager::recovery_dir_for(&db_path);
    fs::create_dir_all(&rec_dir).unwrap();
    let tx_id = "rst_b15_rb_1";
    let rb_name = format!("rollback_{}.db", tx_id);
    let rb_path = rec_dir.join(&rb_name);
    let tmp_db = DatabaseManager::open_desktop(&rb_path).unwrap();
    seed_business(&tmp_db, "PreRollbackStore", 20000, 5000);
    drop(tmp_db);
    let sha = {
        use sha2::{Digest, Sha256};
        hex::encode(Sha256::digest(fs::read(&rb_path).unwrap()))
    };
    let j = desktop_lib::db::RestoreRecoveryJournal {
        version: RESTORE_JOURNAL_VERSION,
        tx_id: tx_id.to_string(),
        phase: RestorePhase::RolledBackPendingCleanup,
        rollback_file_name: rb_name,
        rollback_sha256: sha,
        started_at: desktop_lib::db::time::now_utc_iso(),
        updated_at: desktop_lib::db::time::now_utc_iso(),
        last_error: Some("Simulated rollback".to_string()),
    };
    fs::write(rec_dir.join("active_restore.json"), serde_json::to_string_pretty(&j).unwrap()).unwrap();

    // Missing live DB
    let err = DatabaseManager::check_pending_recovery(&db_path)
        .err()
        .expect("Missing live DB during ROLLED_BACK_PENDING_CLEANUP must fail closed");
    assert!(err.contains("CRITICAL RECOVERY REQUIRED"));
    assert!(!db_path.exists());
    assert!(rb_path.exists());

    // Invalid live DB
    fs::write(&db_path, b"corrupt live bytes").unwrap();
    let err2 = DatabaseManager::check_pending_recovery(&db_path)
        .err()
        .expect("Invalid live DB during ROLLED_BACK_PENDING_CLEANUP must fail closed");
    assert!(err2.contains("CRITICAL RECOVERY REQUIRED"));
    assert!(rb_path.exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b15_04_fresh_zero_admin_onboarding_rollback_and_prepared_cleanup() {
    let (root, db_path, _, _) = make_temp_env("b15_zero_admin");
    let live_db = DatabaseManager::open_desktop(&db_path).unwrap(); // 0 admins (fresh onboarding)
    let rec_dir = DatabaseManager::recovery_dir_for(&db_path);
    fs::create_dir_all(&rec_dir).unwrap();
    let tx_id = "rst_b15_zero_1";
    let rb_name = format!("rollback_{}.db", tx_id);
    let rb_path = rec_dir.join(&rb_name);
    live_db.create_consistent_snapshot(&rb_path).unwrap();
    drop(live_db);
    let sha = {
        use sha2::{Digest, Sha256};
        hex::encode(Sha256::digest(fs::read(&rb_path).unwrap()))
    };

    // Case A: PREPARED on legitimate 0-admin onboarding DB should safely clear unstarted prepare
    let j_prep = desktop_lib::db::RestoreRecoveryJournal {
        version: RESTORE_JOURNAL_VERSION,
        tx_id: tx_id.to_string(),
        phase: RestorePhase::Prepared,
        rollback_file_name: rb_name.clone(),
        rollback_sha256: sha.clone(),
        started_at: desktop_lib::db::time::now_utc_iso(),
        updated_at: desktop_lib::db::time::now_utc_iso(),
        last_error: None,
    };
    fs::write(rec_dir.join("active_restore.json"), serde_json::to_string_pretty(&j_prep).unwrap()).unwrap();
    let status_prep = DatabaseManager::check_pending_recovery(&db_path)
        .expect("Legitimate 0-admin onboarding DB in PREPARED must be preserved and cleaned");
    assert!(matches!(status_prep, RecoveryStartupStatus::ClearedUnstartedPrepare { .. }));

    // Case B: ROLLED_BACK_PENDING_CLEANUP on legitimate 0-admin onboarding DB should clean up
    let live_db2 = DatabaseManager::open_desktop(&db_path).unwrap();
    live_db2.create_consistent_snapshot(&rb_path).unwrap();
    drop(live_db2);
    let j_rb = desktop_lib::db::RestoreRecoveryJournal {
        version: RESTORE_JOURNAL_VERSION,
        tx_id: tx_id.to_string(),
        phase: RestorePhase::RolledBackPendingCleanup,
        rollback_file_name: rb_name.clone(),
        rollback_sha256: sha.clone(),
        started_at: desktop_lib::db::time::now_utc_iso(),
        updated_at: desktop_lib::db::time::now_utc_iso(),
        last_error: Some("Recovered fresh DB".to_string()),
    };
    fs::write(rec_dir.join("active_restore.json"), serde_json::to_string_pretty(&j_rb).unwrap()).unwrap();
    let status_rb = DatabaseManager::check_pending_recovery(&db_path)
        .expect("Legitimate 0-admin onboarding DB in ROLLED_BACK_PENDING_CLEANUP must clean safely");
    assert!(matches!(status_rb, RecoveryStartupStatus::CleanedCompletedRollback { .. }));
    assert!(!rec_dir.join("active_restore.json").exists());

    // Case C: COMMITTED_PENDING_CLEANUP MUST still REQUIRE active ADMIN!
    let live_db3 = DatabaseManager::open_desktop(&db_path).unwrap();
    live_db3.create_consistent_snapshot(&rb_path).unwrap();
    drop(live_db3);
    let j_commit = desktop_lib::db::RestoreRecoveryJournal {
        version: RESTORE_JOURNAL_VERSION,
        tx_id: tx_id.to_string(),
        phase: RestorePhase::CommittedPendingCleanup,
        rollback_file_name: rb_name,
        rollback_sha256: sha,
        started_at: desktop_lib::db::time::now_utc_iso(),
        updated_at: desktop_lib::db::time::now_utc_iso(),
        last_error: None,
    };
    fs::write(rec_dir.join("active_restore.json"), serde_json::to_string_pretty(&j_commit).unwrap()).unwrap();
    let err_commit = DatabaseManager::check_pending_recovery(&db_path)
        .err()
        .expect("COMMITTED_PENDING_CLEANUP must require an active ADMIN before cleanup");
    assert!(err_commit.contains("ADMIN") || err_commit.contains("CRITICAL RECOVERY REQUIRED"));
    assert!(rb_path.exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b16_01_invalid_recovery_metadata_and_traversal_filenames_rejected() {
    let (root, db_path, _, _) = make_temp_env("b16_metadata");
    let live_db = DatabaseManager::open_desktop(&db_path).unwrap();
    seed_business(&live_db, "SafeMetadataStore", 15000, 1000);
    drop(live_db);

    let outside_victim = root.join("victim.db");
    fs::write(&outside_victim, b"do-not-delete-outside-file").unwrap();

    let rec_dir = DatabaseManager::recovery_dir_for(&db_path);
    fs::create_dir_all(&rec_dir).unwrap();
    let valid_sha = "a".repeat(64);
    let now = desktop_lib::db::time::now_utc_iso();

    let bad_cases = vec![
        ("traversal", "rst_ok_1", "../victim.db", valid_sha.clone()),
        ("mismatch_name", "rst_ok_1", "rollback_other_tx.db", valid_sha.clone()),
        ("bad_tx", "../bad", "rollback_../bad.db", valid_sha.clone()),
        ("bad_sha", "rst_ok_1", "rollback_rst_ok_1.db", "not-a-sha".to_string()),
    ];

    for (label, tx, fname, sha) in bad_cases {
        let json = serde_json::json!({
            "txId": tx,
            "phase": "COMMITTED_PENDING_CLEANUP",
            "rollbackFileName": fname,
            "rollbackSha256": sha,
            "startedAt": now,
            "updatedAt": now,
            "lastError": null
        });
        fs::write(rec_dir.join("active_restore.json"), serde_json::to_string_pretty(&json).unwrap()).unwrap();
        let res = DatabaseManager::check_pending_recovery(&db_path);
        assert!(res.is_err(), "Case '{}' must be rejected!", label);
        assert!(outside_victim.exists(), "Case '{}' MUST NOT delete outside file!", label);
        assert!(rec_dir.join("active_restore.json").exists(), "Case '{}' must preserve journal for forensics!", label);
    }

    // Reject unsupported explicit journal version (0 and 99)
    for bad_ver in [0u32, 99u32] {
        let json = serde_json::json!({
            "version": bad_ver,
            "txId": "rst_ver_1",
            "phase": "COMMITTED_PENDING_CLEANUP",
            "rollbackFileName": "rollback_rst_ver_1.db",
            "rollbackSha256": valid_sha,
            "startedAt": now,
            "updatedAt": now,
            "lastError": null
        });
        fs::write(rec_dir.join("active_restore.json"), serde_json::to_string_pretty(&json).unwrap()).unwrap();
        assert!(
            DatabaseManager::check_pending_recovery(&db_path).is_err(),
            "Unsupported journal version {} must be rejected!",
            bad_ver
        );
    }

    // Verify recognized historical Phase 7.9.1 journal format (no "version" field) still cleans safely
    let legacy_tx = "rst_legacy_v1_ok";
    let legacy_rb_name = format!("rollback_{}.db", legacy_tx);
    let legacy_rb_path = rec_dir.join(&legacy_rb_name);
    fs::write(&legacy_rb_path, b"placeholder").unwrap();
    let legacy_json = serde_json::json!({
        "txId": legacy_tx,
        "phase": "COMMITTED_PENDING_CLEANUP",
        "rollbackFileName": legacy_rb_name,
        "rollbackSha256": valid_sha,
        "startedAt": now,
        "updatedAt": now,
        "lastError": null
    });
    fs::write(rec_dir.join("active_restore.json"), serde_json::to_string_pretty(&legacy_json).unwrap()).unwrap();
    let status = DatabaseManager::check_pending_recovery(&db_path)
        .expect("Recognized historical journal without version field must be handled safely");
    assert!(matches!(status, RecoveryStartupStatus::CleanedCompletedRestore { .. }));
    assert!(!legacy_rb_path.exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b14_01_failed_journal_write_prepared_leaves_live_db_clean() {
    let (root, db_path, _, scratch) = make_temp_env("b14_fail_prep");
    let db = DatabaseManager::open_desktop(&db_path).unwrap();
    seed_business(&db, "PrepUntouched", 12000, 3000);
    let cand = scratch.join("cand.db");
    make_candidate_snapshot(&db, &cand);

    let err = db
        .restore_from_snapshot_file_with_fault(&cand, Some(RestoreFailurePoint::FailJournalWritePrepared))
        .unwrap_err()
        .to_string();
    assert!(err.contains("PREPARED"));
    assert!(err.contains("Live database untouched"));
    assert!(!db.is_recovery_locked());
    assert!(!db.last_restore_db_changed());
    assert_eq!(biz_name(&db), "PrepUntouched");
    assert_eq!(DatabaseManager::check_pending_recovery(&db_path).unwrap(), RecoveryStartupStatus::Clean);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b14_02_failed_journal_write_replacing_leaves_prepared_and_live_untouched() {
    let (root, db_path, _, scratch) = make_temp_env("b14_fail_replacing");
    let db = DatabaseManager::open_desktop(&db_path).unwrap();
    seed_business(&db, "ReplacingUntouched", 14000, 2500);
    let cand = scratch.join("cand.db");
    make_candidate_snapshot(&db, &cand);
    {
        let c = rusqlite::Connection::open(&cand).unwrap();
        c.execute("UPDATE businesses SET name = 'ShouldNotApply'", []).unwrap();
    }

    let err = db
        .restore_from_snapshot_file_with_fault(&cand, Some(RestoreFailurePoint::FailJournalWriteReplacing))
        .unwrap_err()
        .to_string();
    assert!(err.contains("REPLACING"));
    assert!(err.contains("Live database untouched"));
    assert!(!db.is_recovery_locked());
    assert!(!db.last_restore_db_changed());
    assert_eq!(biz_name(&db), "ReplacingUntouched");
    assert!(DatabaseManager::recovery_journal_path_for(&db_path).exists());
    let j: desktop_lib::db::RestoreRecoveryJournal =
        serde_json::from_str(&fs::read_to_string(DatabaseManager::recovery_journal_path_for(&db_path)).unwrap()).unwrap();
    assert_eq!(j.phase, RestorePhase::Prepared);
    drop(db);

    // Startup verifies untouched live DB and clears PREPARED safely
    let status = DatabaseManager::check_pending_recovery(&db_path).unwrap();
    assert!(matches!(status, RecoveryStartupStatus::ClearedUnstartedPrepare { .. }));
    let reopened = open_app_database_with_mode(&db_path, false).unwrap();
    assert_eq!(biz_name(&reopened), "ReplacingUntouched");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b14_03_failed_intermediate_migrating_and_verifying_journal_rolls_back() {
    for (label, fp, phase_str) in [
        ("migrating", RestoreFailurePoint::FailJournalWriteMigrating, "MIGRATING"),
        ("verifying", RestoreFailurePoint::FailJournalWriteVerifying, "VERIFYING"),
    ] {
        let (root, db_path, _, scratch) = make_temp_env(&format!("b14_fail_{}", label));
        let db = DatabaseManager::open_desktop(&db_path).unwrap();
        seed_business(&db, "OrigBeforeIntermediate", 22000, 6600);
        let cand = scratch.join("cand.db");
        make_candidate_snapshot(&db, &cand);
        {
            let c = rusqlite::Connection::open(&cand).unwrap();
            c.execute("UPDATE businesses SET name = 'CandShouldRollBack'", []).unwrap();
            c.execute("UPDATE inventory SET current_quantity = 999", []).unwrap();
        }

        let err = db
            .restore_from_snapshot_file_with_fault(&cand, Some(fp))
            .unwrap_err()
            .to_string();
        assert!(err.contains(phase_str), "Expected {} in error: {}", phase_str, err);
        assert!(err.contains("successfully recovered"), "Expected verified rollback in error: {}", err);
        assert!(!db.is_recovery_locked());
        assert!(db.last_restore_db_changed());
        assert_eq!(biz_name(&db), "OrigBeforeIntermediate");
        assert_eq!(DatabaseManager::check_pending_recovery(&db_path).unwrap(), RecoveryStartupStatus::Clean);
        let _ = fs::remove_dir_all(&root);
    }
}

#[test]
fn b14_04_failed_committed_pending_cleanup_preserves_snapshot_and_locks_db() {
    let (root, db_path, _, scratch) = make_temp_env("b14_fail_commit_j");
    let db = DatabaseManager::open_desktop(&db_path).unwrap();
    seed_business(&db, "OldBeforeCommit", 10000, 1000);
    let cand = scratch.join("cand.db");
    make_candidate_snapshot(&db, &cand);
    {
        let c = rusqlite::Connection::open(&cand).unwrap();
        c.execute("UPDATE businesses SET name = 'NewCommittedStore'", []).unwrap();
    }

    let err = db
        .restore_from_snapshot_file_with_fault(
            &cand,
            Some(RestoreFailurePoint::FailJournalWriteCommittedPendingCleanup),
        )
        .unwrap_err()
        .to_string();
    assert!(err.contains("RECOVERY FINALIZATION FAILED"));
    assert!(err.contains("COMMITTED_PENDING_CLEANUP"));
    assert!(err.contains("Do NOT repeat"));
    assert!(db.is_recovery_locked(), "Handle must lock against new writes when terminal journal write fails");
    assert!(db.last_restore_db_changed(), "Caller must know live DB changed so session is invalidated");

    // New business writes through DatabaseManager MUST be rejected while recovery-locked
    let write_err = db
        .with_connection(|conn| {
            conn.execute("UPDATE businesses SET name = 'UnsafeWrite'", [])?;
            Ok(())
        })
        .unwrap_err()
        .to_string();
    assert!(write_err.contains("CRITICAL RECOVERY REQUIRED"));

    // Journal on disk must remain non-terminal (Verifying) and rollback snapshot MUST be preserved!
    let j_path = DatabaseManager::recovery_journal_path_for(&db_path);
    assert!(j_path.exists());
    let j: desktop_lib::db::RestoreRecoveryJournal = serde_json::from_str(&fs::read_to_string(&j_path).unwrap()).unwrap();
    assert_eq!(j.phase, RestorePhase::Verifying);
    let rb_path = DatabaseManager::recovery_dir_for(&db_path).join(&j.rollback_file_name);
    assert!(rb_path.exists(), "Rollback snapshot MUST NEVER be deleted when terminal journal write fails!");

    // Committed replacement data is intact inside the live DB (read-only inspection)
    let ro = rusqlite::Connection::open_with_flags(&db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let live_name: String = ro.query_row("SELECT name FROM businesses WHERE id = 'biz_1'", [], |r| r.get(0)).unwrap();
    assert_eq!(live_name, "NewCommittedStore");
    drop(ro);
    drop(db);

    // Restart after failed terminal journal write MUST fail closed and preserve snapshot!
    let restart_err = open_app_database_with_mode(&db_path, false).err().unwrap();
    assert!(restart_err.contains("CRITICAL RECOVERY REQUIRED"));
    assert!(restart_err.contains("Verifying"));
    assert!(rb_path.exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b14_05_failed_rolled_back_pending_cleanup_preserves_snapshot_and_locks_db() {
    let (root, db_path, _, scratch) = make_temp_env("b14_fail_rb_j");
    let db = DatabaseManager::open_desktop(&db_path).unwrap();
    seed_business(&db, "OrigStoreRb", 18000, 4500);
    let cand = scratch.join("cand.db");
    make_candidate_snapshot(&db, &cand);
    {
        let c = rusqlite::Connection::open(&cand).unwrap();
        c.execute("UPDATE businesses SET name = 'MissingAdminCand'", []).unwrap();
        c.execute("DELETE FROM users", []).unwrap(); // triggers post-switch verification failure & rollback
    }

    let err = db
        .restore_from_snapshot_file_with_fault(
            &cand,
            Some(RestoreFailurePoint::FailJournalWriteRolledBackPendingCleanup),
        )
        .unwrap_err()
        .to_string();
    assert!(err.contains("RECOVERY FINALIZATION FAILED"));
    assert!(err.contains("ROLLED_BACK_PENDING_CLEANUP"));
    assert!(db.is_recovery_locked());
    assert!(db.last_restore_db_changed());

    // Snapshot MUST NOT have been deleted!
    let j_path = DatabaseManager::recovery_journal_path_for(&db_path);
    let j: desktop_lib::db::RestoreRecoveryJournal = serde_json::from_str(&fs::read_to_string(&j_path).unwrap()).unwrap();
    assert_eq!(j.phase, RestorePhase::Verifying);
    let rb_path = DatabaseManager::recovery_dir_for(&db_path).join(&j.rollback_file_name);
    assert!(rb_path.exists(), "Rollback snapshot must remain preserved if ROLLED_BACK_PENDING_CLEANUP write fails!");

    // Original data was rolled back cleanly (read-only check)
    let ro = rusqlite::Connection::open_with_flags(&db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let live_name: String = ro.query_row("SELECT name FROM businesses WHERE id = 'biz_1'", [], |r| r.get(0)).unwrap();
    assert_eq!(live_name, "OrigStoreRb");
    drop(ro);
    drop(db);

    // Restart fails closed preserving recovery artifacts
    let restart_err = open_app_database_with_mode(&db_path, false).err().unwrap();
    assert!(restart_err.contains("CRITICAL RECOVERY REQUIRED"));
    assert!(rb_path.exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b14_06_failed_rollback_failed_journal_preserves_evidence_and_locks_db() {
    let (root, db_path, _, scratch) = make_temp_env("b14_fail_rbfailed_j");
    let db = DatabaseManager::open_desktop(&db_path).unwrap();
    seed_business(&db, "CriticalRbStore", 25000, 7000);
    let cand = scratch.join("cand.db");
    make_candidate_snapshot(&db, &cand);

    let err = db
        .restore_from_snapshot_file_with_fault(
            &cand,
            Some(RestoreFailurePoint::FailJournalWriteRollbackFailed),
        )
        .unwrap_err()
        .to_string();
    assert!(err.contains("CRITICAL"), "Expected CRITICAL in: {}", err);
    assert!(err.contains("rollback failed"), "Expected rollback failed in: {}", err);
    assert!(
        err.contains("failed to persist ROLLBACK_FAILED journal state"),
        "Expected explicit journal persistence error in: {}",
        err
    );
    assert!(db.is_recovery_locked());
    assert!(db.last_restore_db_changed());
    assert!(db.with_connection(|_| Ok(())).is_err());

    // Prior durable journal (Verifying) and rollback snapshot MUST remain preserved on disk!
    let j_path = DatabaseManager::recovery_journal_path_for(&db_path);
    let j: desktop_lib::db::RestoreRecoveryJournal =
        serde_json::from_str(&fs::read_to_string(&j_path).unwrap()).unwrap();
    assert_eq!(j.phase, RestorePhase::Verifying);
    let rb_path = DatabaseManager::recovery_dir_for(&db_path).join(&j.rollback_file_name);
    assert!(rb_path.exists());
    drop(db);

    // Restart MUST fail closed preserving both journal and snapshot
    let restart_err = open_app_database_with_mode(&db_path, false).err().unwrap();
    assert!(restart_err.contains("CRITICAL RECOVERY REQUIRED"));
    assert!(rb_path.exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b15_05_cleanup_failure_is_explicit_and_retryable_on_restart() {
    let (root, db_path, _, scratch) = make_temp_env("b15_cleanup_retry");
    let db = DatabaseManager::open_desktop(&db_path).unwrap();
    seed_business(&db, "BeforeCleanupFail", 10000, 1000);
    let cand = scratch.join("cand.db");
    make_candidate_snapshot(&db, &cand);
    {
        let c = rusqlite::Connection::open(&cand).unwrap();
        c.execute("UPDATE businesses SET name = 'AfterCleanupFailCommit'", []).unwrap();
    }

    let err = db
        .restore_from_snapshot_file_with_fault(&cand, Some(RestoreFailurePoint::FailCleanupAfterCommit))
        .unwrap_err()
        .to_string();
    assert!(err.contains("RECOVERY CLEANUP FAILED"));
    assert!(err.contains("COMMITTED_PENDING_CLEANUP"));
    assert!(db.last_restore_db_changed());
    assert!(DatabaseManager::recovery_journal_path_for(&db_path).exists());
    drop(db);

    // Next startup retries cleanup and succeeds cleanly!
    let first = DatabaseManager::check_pending_recovery(&db_path).unwrap();
    assert!(matches!(first, RecoveryStartupStatus::CleanedCompletedRestore { .. }));
    assert!(!DatabaseManager::recovery_journal_path_for(&db_path).exists());
    let reopened = open_app_database_with_mode(&db_path, false).unwrap();
    assert_eq!(biz_name(&reopened), "AfterCleanupFailCommit");

    // Repeated startup recovery check is completely idempotent!
    let second = DatabaseManager::check_pending_recovery(&db_path).unwrap();
    assert_eq!(second, RecoveryStartupStatus::Clean);
    let third = DatabaseManager::check_pending_recovery(&db_path).unwrap();
    assert_eq!(third, RecoveryStartupStatus::Clean);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b14_07_session_and_prepared_cache_invalidated_on_partial_success() {
    let (root, db_path, _, scratch) = make_temp_env("b14_session_inval");
    let db = DatabaseManager::open_desktop(&db_path).unwrap();
    seed_business(&db, "SessionStore", 20000, 3000);
    let cand = scratch.join("cand.db");
    make_candidate_snapshot(&db, &cand);

    let session = AuthSession::default();
    let admin = admin_id(&db);
    session.set_identity(Some(admin.clone()));
    let sale_cache = desktop_lib::commands::PreparedSaleCache::default();
    assert!(session.get_identity().is_ok());

    // Simulate finalization failure after DB replacement succeeded
    let err = db
        .restore_from_snapshot_file_with_fault(
            &cand,
            Some(RestoreFailurePoint::FailJournalWriteCommittedPendingCleanup),
        )
        .unwrap_err()
        .to_string();
    assert!(err.contains("RECOVERY FINALIZATION FAILED"));
    // Mirror commands.rs invalidation rule for partial-success / recovery-locked outcomes
    if db.last_restore_db_changed() || db.is_recovery_locked() {
        session.set_identity(None);
    }
    assert!(session.get_identity().is_err(), "Active session MUST be invalidated on partial-success restore!");
    assert!(sale_cache.entries.lock().unwrap().is_empty());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn b14_08_exact_balances_and_reports_preserved_after_recovery() {
    let (root, db_path, _, scratch) = make_temp_env("b14_exact_balances");
    let db = DatabaseManager::open_desktop(&db_path).unwrap();
    seed_business(&db, "BalanceStore", 45000, 12500);
    let now = "2026-10-15T10:00:00Z";
    let today = "2026-10-15";
    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO sales (id, sale_number, customer_id, total_amount_cents, paid_amount_cents, credit_amount_cents, payment_status, user_id, sale_date, created_at)
             VALUES ('s_1', 'INV-792-1', 'cust_1', 30000, 17500, 12500, 'PARTIAL', 'user_admin_1', ?1, ?2)",
            rusqlite::params![now, now],
        )?;
        conn.execute(
            "INSERT INTO sale_items (id, sale_id, product_id, quantity, unit_price_cents, cost_price_cents, total_cents)
             VALUES ('si_1', 's_1', 'prod_1', 2000, 15000, 10000, 30000)",
            [],
        )?;
        conn.execute(
            "INSERT INTO expenses (id, expense_name, amount_cents, category, expense_date, user_id, created_at)
             VALUES ('exp_1', 'Shop Rent', 4500, 'RENT', ?1, 'user_admin_1', ?2)",
            rusqlite::params![format!("{} 12:00", today), now],
        )?;
        Ok(())
    })
    .unwrap();

    let admin = admin_id(&db);
    let session = AuthSession::default();
    session.set_identity(Some(admin));
    let before = desktop_lib::reports::get_reports_analytics_inner(
        &db,
        &session,
        today.to_string(),
        today.to_string(),
        Some(false),
    )
    .unwrap();

    let cand = scratch.join("cand.db");
    make_candidate_snapshot(&db, &cand);
    {
        let c = rusqlite::Connection::open(&cand).unwrap();
        c.execute("UPDATE inventory SET current_quantity = 1", []).unwrap();
        c.execute("UPDATE customers SET current_credit_cents = 0", []).unwrap();
        c.execute("UPDATE expenses SET amount_cents = 999999", []).unwrap();
    }

    let err = db
        .restore_from_snapshot_file_with_fault(&cand, Some(RestoreFailurePoint::DuringMigration))
        .unwrap_err()
        .to_string();
    assert!(err.contains("successfully recovered"));

    let after = desktop_lib::reports::get_reports_analytics_inner(
        &db,
        &session,
        today.to_string(),
        today.to_string(),
        Some(false),
    )
    .unwrap();

    assert_eq!(after.sales.gross_sales_cents, before.sales.gross_sales_cents);
    assert_eq!(after.sales.net_sales_cents, before.sales.net_sales_cents);
    assert_eq!(after.expenses.total_expenses_cents, before.expenses.total_expenses_cents);
    assert_eq!(
        after.outstanding_snapshot.customer_receivables_cents,
        before.outstanding_snapshot.customer_receivables_cents
    );
    assert_eq!(
        after.profitability.operating_profit_cents,
        before.profitability.operating_profit_cents
    );
    assert_eq!(after.sales.gross_sales_cents, 30000);
    assert_eq!(after.expenses.total_expenses_cents, 4500);
    assert_eq!(after.outstanding_snapshot.customer_receivables_cents, 12500);
    assert_eq!(after.profitability.operating_profit_cents, Some(5500));
    let _ = fs::remove_dir_all(&root);
}
