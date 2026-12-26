# Phase 7.9.2 · Final Recovery Journal Durability & Cleanup Safety Verification

Status: **VERIFIED (Automated Failure-Injection + Full 1,094-Test Rust Suite + 36/36 Frontend Tests + Windows Binary + Android ARM64 Debug APK; Physical Android Device Not Connected; Windows OS Native File-Dialog Click-Through Not Automated)**

Published baseline: `aa043e695d5dddee1768411a1bd316fea876c51d` (`main...origin/main`, remote `git@github.com:MRHELL-dev/Merchant-OS.git`).

No Git staging, commits, or pushes were performed. Neither `merchant_os.db` nor `dev_merchant_os.db` was modified.

---

## 1. Findings & Root Causes Resolved

| ID | Finding | Root Cause (Confirmed in Source) | Correction |
|---|---|---|---|
| **B-14** | Ignored recovery journal persistence results | `apps/desktop/src-tauri/src/db/mod.rs` used `let _ = Self::write_journal_atomic(...)` at 5 sites (prior lines `620` `RollbackFailed`, `627` `RolledBackPendingCleanup`, `709` `Migrating`, `745` `Verifying`, `785` `CommittedPendingCleanup`) and unconditionally invoked `cleanup_journal_and_rollback` after failed `RolledBackPendingCleanup` persistence; `cleanup_journal_and_rollback` also ignored `fs::remove_file` errors; `commands.rs` only invalidated `AuthSession` / prepared caches on `Ok(_)`; `backup/mod.rs` wrote `RESTORE_FAILURE` audit logs even after ambiguous failure states. | Handled every journal write and cleanup result explicitly via `write_journal_atomic_with_fault` (adding `#[cfg(unix)]` parent-directory `sync_all()` after atomic rename). Added `recovery_locked` and `last_restore_db_changed` flags on `DatabaseManager`: `with_connection` fails closed when `recovery_locked` is set; failed `CommittedPendingCleanup` / `RolledBackPendingCleanup` writes **never** delete the rollback snapshot, lock the DB handle, and return explicit finalization errors distinct from restore failures (instructing callers not to repeat completed replacements); failed `Migrating`/`Verifying` writes trigger rollback; failed `RollbackFailed` writes lock the handle and report both errors while preserving prior journal + snapshot; `commands.rs` invalidates `AuthSession` and all 8 `Prepared*Cache` entries whenever `restore_res.is_ok() || db.last_restore_db_changed() || db.is_recovery_locked()`; `backup/mod.rs` skips post-failure `audit_logs` writes when `recovery_locked` or `last_restore_db_changed` is set. |
| **B-15** | Unsafe startup cleanup & `SQLITE_OPEN_CREATE` during validation | `check_pending_recovery` immediately deleted recovery artifacts for `CommittedPendingCleanup` and `RolledBackPendingCleanup` without checking if the live DB existed or was healthy; `Connection::open` (with default `SQLITE_OPEN_CREATE`) risked creating an empty DB file during validation; `Prepared` called `verify_live_state` requiring an active `ADMIN`, falsely rejecting legitimate fresh-device onboarding databases. | Replaced validation opens with `open_readonly_no_create` (`symlink_metadata` regular non-symlink check + `SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NO_MUTEX`). `CommittedPendingCleanup` requires full integrity, 0 FK violations, required core tables, **and ≥ 1 active `ADMIN`** before cleanup. `RolledBackPendingCleanup` and `Prepared` require full integrity while allowing legitimate zero-admin onboarding DBs. Cleanup removes `rollback_*.db` and sidecars **before** `active_restore.json`, returning explicit retryable errors on failure so orphaned snapshots are never left without their journal and repeated startup checks are idempotent. |
| **B-16** | Unvalidated recovery journal metadata & path traversal | `check_pending_recovery` blindly joined `recovery_dir.join(&journal.rollback_file_name)` without validating journal version, transaction ID, filename structure, SHA-256 format, symlink status, or directory containment. | Added `version: u32` (`RESTORE_JOURNAL_VERSION = 1`, with `#[serde(default)]` safely preserving recognized Phase 7.9.1 journals lacking `"version"` while rejecting explicit `0` or `> 1`). Added `validate_recovery_journal` enforcing `tx_id` (`rst_*`, ASCII alnum/`_`/`-`, ≤ 128), single relative `Component::Normal` filename strictly equal to `rollback_{tx_id}.db`, 64-hex SHA-256, non-empty timestamps, non-symlink directory/file checks via `symlink_metadata`, and canonical parent containment inside `recovery_dir`. Never performs destructive cleanup using unvalidated metadata. |

### Platform Durability Notes (Android vs Windows)

- **Android / Unix (`#[cfg(unix)]`):** `write_journal_atomic_with_fault` syncs the temp journal file (`File::sync_all`), atomically renames (`fs::rename`), and performs a best-effort parent-directory `sync_all()` (`sync_dir_best_effort`) to make the rename and artifact removals durable across sudden power loss on ext4/f2fs. Virtual/FUSE document providers may ignore directory fsync.
- **Windows (`#[cfg(not(unix))]`):** Relies on `File::sync_all()` (`FlushFileBuffers`) plus NTFS-journaled atomic rename; directory `FlushFileBuffers` requires `FILE_FLAG_BACKUP_SEMANTICS` and is documented as a best-effort no-op on Windows.

---

## 2. Pre-Fix Reproduction (Failing Before Correction)

Executed against the unmodified Phase 7.9.1 `db/mod.rs` (`task-7512`, exit 1: **`10 passed; 5 failed`**):

- `b15_01_committed_cleanup_with_missing_live_db_preserves_snapshot` — **FAILED** (deleted snapshot when live DB missing)
- `b15_02_committed_cleanup_with_corrupted_live_db_preserves_snapshot` — **FAILED** (deleted snapshot when live DB corrupted)
- `b15_03_rollback_cleanup_with_missing_or_invalid_live_db_preserves_snapshot` — **FAILED** (deleted snapshot on missing/corrupt live DB)
- `b15_04_fresh_zero_admin_onboarding_rollback_and_prepared_cleanup` — **FAILED** (`PREPARED` falsely rejected legitimate 0-admin DB)
- `b16_01_invalid_recovery_metadata_and_traversal_filenames_rejected` — **FAILED** (`../victim.db` traversal was accepted)

---

## 3. Post-Fix Verification & Regression Matrix

### 3.1 `restore_recovery_test` (`24/24` PASS)

Includes all 10 prior Phase 7.9.1 tests (`b12_01`–`b12_09`, `b11_01`) plus 14 Phase 7.9.2 tests covering all 16 requested scenarios:

- `b14_01_failed_journal_write_prepared_leaves_live_db_clean`
- `b14_02_failed_journal_write_replacing_leaves_prepared_and_live_untouched`
- `b14_03_failed_intermediate_migrating_and_verifying_journal_rolls_back`
- `b14_04_failed_committed_pending_cleanup_preserves_snapshot_and_locks_db`
- `b14_05_failed_rolled_back_pending_cleanup_preserves_snapshot_and_locks_db`
- `b14_06_failed_rollback_failed_journal_preserves_evidence_and_locks_db`
- `b14_07_session_and_prepared_cache_invalidated_on_partial_success`
- `b14_08_exact_balances_and_reports_preserved_after_recovery`
- `b15_01_committed_cleanup_with_missing_live_db_preserves_snapshot`
- `b15_02_committed_cleanup_with_corrupted_live_db_preserves_snapshot`
- `b15_03_rollback_cleanup_with_missing_or_invalid_live_db_preserves_snapshot`
- `b15_04_fresh_zero_admin_onboarding_rollback_and_prepared_cleanup`
- `b15_05_cleanup_failure_is_explicit_and_retryable_on_restart` *(also verifies idempotent repeated startup checks)*
- `b16_01_invalid_recovery_metadata_and_traversal_filenames_rejected` *(also verifies recognized Phase 7.9.1 journals without `version` remain supported safely)*

*(Note: `b12_08` fixture filename was aligned from `rollback_fake.db` to `rollback_rst_fake.db` so `b12_08` continues testing tampered checksum mismatch under strict B-16 metadata validation.)*

### 3.2 Full Verification Matrix

| Verification | Result |
|---|---|
| Full Rust regression suite (`cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --no-fail-fast`) | **PASS** — `60` suites (incl. 0-test doc-tests), **`1,094` passed, `0` failed, `0` ignored** (13m 19s, exit 0) |
| `backup_restore_test` | **PASS** (`18/18`) |
| `restore_recovery_test` | **PASS** (`24/24`) |
| `wave6_security_test` | **PASS** (`6/6`) |
| `reports_analytics_test` | **PASS** (`22/22`) |
| `daily_report_test` | **PASS** (`14/14`) |
| Frontend `typecheck` (`tsc --noEmit`) | **PASS** (exit 0) |
| Workspace tests (`npm.cmd test`) | **PASS** (`36/36`: `10` `@merchant-os/admin-portal` + `26` `@merchant-os/tests`) |
| Frontend production build (`vite build`) | **PASS** (`dist/assets/index-CDys1RR6.js`, `774.88 kB`) |
| Windows native build (`cargo build --bin desktop`) | **PASS** (pre-existing MinGW `.rsrc merge failure` linker warning) |
| Android ARM64 debug APK build | **PASS** (1m 57s, exit 0) |
| `git diff --check` | **PASS** (LF/CRLF warnings only) |
| `apps/desktop/src/App.tsx` integrity | **PASS** (`16,355` lines, `0` truncation markers) |

---

## 4. Final Android Debug APK Metadata

- **Path:** `C:\Users\adity\Merchant OS\apps\desktop\src-tauri\gen\android\app\build\outputs\apk\universal\debug\app-universal-debug.apk`
- **Timestamp:** `2026-12-26T22:36:00.5919442+05:30`
- **Size:** `367,319,486` bytes
- **Package ID:** `com.merchantos.desktop`
- **SHA-256:** `70497497DB534E634EF8AA674481A67226C6E6CE3C30FD5FBF5D6DF0B4D63D99`

---

## 5. AppData Database Safety

Verified untouched before and after Phase 7.9.2:

- `dev_merchant_os.db`: `4,096` bytes (`9/20/2026 1:36:18 PM`), WAL `2,628,592` bytes (`12/7/2026 11:05:37 PM`)
- `merchant_os.db`: `794,624` bytes (`12/1/2026 8:12:48 PM`), WAL `4,124,152` bytes (`12/15/2026 1:45:24 AM`)

---

## 6. Remaining Limitations

- **Physical Android handset:** **NOT RUN** (no physical device connected via ADB).
- **Windows native OS `showSaveFilePicker` dialog click-through:** **NOT RUN** via UIAutomation (`window.showSaveFilePicker` availability was confirmed in Phase 7.9.1; interactive OS dialog save/reopen remains unverified).
- **Host IDE diff-tab note:** Close any stale IDE diff tab for `apps/desktop/src/App.tsx` without saving over the clean `16,355`-line file on disk.
- **Pre-existing non-blocking warnings:** Windows MinGW emits `.rsrc merge failure: multiple non-default manifests`, and a few older test files carry unused-variable warnings. `db/mod.rs` and `restore_recovery_test.rs` compiled with **0 warnings**.
