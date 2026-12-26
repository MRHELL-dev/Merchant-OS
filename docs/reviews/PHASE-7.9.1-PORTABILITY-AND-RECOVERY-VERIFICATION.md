# Phase 7.9.1 · Backup Portability, Interrupted Restore Recovery & Final Acceptance Verification

Status: **VERIFIED (Android Emulator Native SAF + Bidirectional Android ↔ Windows Native Tauri; Physical Android Device Not Connected; Windows OS File-Dialog Click-Through Not Automated)**

Published baseline: `aa043e695d5dddee1768411a1bd316fea876c51d` (`main...origin/main`, remote `git@github.com:MRHELL-dev/Merchant-OS.git`).

No Git staging, commits, or pushes were performed. Neither `merchant_os.db` nor `dev_merchant_os.db` was modified.

---

## 1. Scope & Findings Resolved

| ID | Finding | Implementation | Verification Status |
|---|---|---|---|
| **B-11** | Real Android user-facing export/import portability & fresh-device recovery | Native Android SAF bridge (`window.MerchantOsSaf` in `MainActivity.kt`) using `ACTION_CREATE_DOCUMENT` / `ACTION_OPEN_DOCUMENT` with zero broad storage permissions, `flush()` / `fd.sync()` / close, **read-back SHA-256 verification**, 100 MB safety cap, and distinct outcomes (`SAVED`, `SELECTED`, `CANCELLED`, `UNSUPPORTED`, `PERMISSION_DENIED`, `INSUFFICIENT_STORAGE`, `FAILED`). Cross-platform `apps/desktop/src/utils/backup-portability.ts` wraps Android SAF, Windows File System Access API (`showSaveFilePicker` / `showOpenFilePicker` with read-back verification), and honest `DOWNLOAD_INITIATED` fallback. Added **Recover Existing Store from Backup** entry point & preview modal on `FIRST_RUN_ADMIN_SETUP` backed by `validate_recovery_backup` / `recover_store_from_backup` (strictly `admin_count == 0`), plus explicit non-encryption/sensitivity disclosure. | **PASS** (Emulator SAF Save, Cancel, Open, Fresh Recovery, & Bidirectional Android ↔ Windows) |
| **B-12** | Interrupted restore recovery & rollback snapshot preservation | Durable recovery journal (`.restore_recovery/active_restore.json` + `rollback_<tx_id>.db`) in `apps/desktop/src-tauri/src/db/mod.rs` with `RestorePhase` (`Prepared`, `Replacing`, `Migrating`, `Verifying`, `CommittedPendingCleanup`, `RolledBackPendingCleanup`, `RollbackFailed`), `RestoreRecoveryJournal`, `RecoveryStartupStatus`, `RestoreFailurePoint`, `check_pending_recovery()` invoked in `lib.rs` before `open_desktop` (failing closed even in debug mode when unresolved recovery evidence exists), `AtomicBool` concurrent restore guard, and fsync + SHA-256 rollback verification. Added `verify_live_state_with_options(conn, require_active_admin)` so fresh-device (`0`-admin) rollback snapshots remain valid while every restored candidate DB strictly requires an active `ADMIN`. | **PASS** (`10/10` tests in `restore_recovery_test.rs`) |
| **B-13** | Backup checksum documentation discrepancy | Explicitly separated **Complete `.mosbackup` Archive SHA-256** (hash of full JSON envelope file on disk) from **Embedded SQLite Snapshot SHA-256** (manifest `checksumSha256` over raw SQLite bytes) in `PHASE-7.9-BACKUP-RESTORE-VERIFICATION.md`, `BackupExportPayload.archiveSha256`, the recovery preview modal, and this report. | **PASS** (Independently recomputed & matched) |

---

## 2. Backup Checksum Reference Table (B-13)

| Archive | Size (bytes) | Records | Complete `.mosbackup` Archive SHA-256 | Embedded SQLite Snapshot SHA-256 |
|---|---:|---:|---|---|
| Phase 7.9: `android_exported_backup_A.mosbackup` | `1,022,734` | — | `A1D3545C280AA7E145592AA579D35FB1FD4854BC307C75807386BCB7F9897659` | `9955E43B6732544CEC91B05D6AAF476A34C28D03E9F8CF91E2FF7F1E769CBDF4` |
| Phase 7.9.1 (Android SAF export): `backup_manual_biz_default_17983001159370002.mosbackup` (`p791_pulled_from_android_downloads.mosbackup`) | `1,022,744` | `57` | `C512924CEF37124CE75DF4C8781E0F0F0A9621DF7A80868AC13B96AD3E906C7A` | `6EF3B25E205411A16FBB4368D221381ADE5CF0187AB1D3B3E2ED15F471F614FB` |
| Phase 7.9.1 (Windows export): `p791_windows_created.mosbackup` | `1,022,776` | `60` | `7272B145B643D1BB7B17E75430B67AC08818DEB2FCE0769D59E2A41674B48692` | `9B28DF8C1769D423BD62B962F94B6CE67D966F272D5B618FD97987DEB9086B53` |

*(Timestamps: `p791_pulled_from_android_downloads.mosbackup` created `2026-12-26T15:48:35.888Z`; `p791_windows_created.mosbackup` created `2026-12-26T15:57:34.239Z`. All three pairs were independently verified via PowerShell `Get-FileHash` and JSON `manifest.checksumSha256`.)*

---

## 3. Live Interactive Portability & Financial Parity Evidence

### 3.1 Android Emulator Native SAF (`MerchantOS77_QA`, API 37, Offline)

- **Fresh launch:** Booted straight to onboarding with `Recover Existing Store from Backup` visible and `window.MerchantOsSaf` available (no forced relaunch, no slow-init retry needed).
- **Native SAF Save (`ACTION_CREATE_DOCUMENT`):** Created `QA791 Portable Store` (`qa791_admin`), tapped `Export`, interacted with real Android `DocumentsUI`, tapped **`SAVE`**, and confirmed read-back verified toast: `Backup saved & verified: backup_manual_biz_default_17983001159370002.mosbackup (Archive SHA-256: c512924cef37...)`.
- **Cancelled Export:** Pressed Back in `DocumentsUI` → displayed `Backup export cancelled. No external file was saved.` (zero false success).
- **Fresh-Device Recovery (`ACTION_OPEN_DOCUMENT`):** Cleared app data (`pm clear com.merchantos.desktop`), launched offline, tapped `Recover Existing Store from Backup`, selected the `.mosbackup` archive via native `DocumentsUI`, verified both distinct SHA-256 checksums + non-encryption notice in the preview modal, confirmed recovery, signed in with `qa791_admin`, and confirmed `0` console errors plus full cold-restart persistence.

### 3.2 Bidirectional Android ↔ Windows Financial Parity (minor units / paise)

| Metric (paise) | Android Source (`57` records) | Android Recovered (from SAF) | Windows Recovered (Android → Win) | Android Recovered (Win → Android, after `₹75` Win expense, `60` records) |
|---|---:|---:|---:|---:|
| Gross Sales | `54,000` | `54,000` | `54,000` | `54,000` |
| Net Sales | `54,000` | `54,000` | `54,000` | `54,000` |
| Total Purchases | `100,000` | `100,000` | `100,000` | `100,000` |
| Operating Expenses | `5,000` | `5,000` | `5,000` | `12,500` |
| Gross Profit | `16,000` | `16,000` | `16,000` | `16,000` |
| Operating Profit | `11,000` | `11,000` | `11,000` | `3,500` |
| Net Cash Movement | `−41,000` | `−41,000` | `−41,000` | `−48,500` |
| Receivables | `30,000` | `30,000` | `30,000` | `30,000` |
| Payables | `40,000` | `40,000` | `40,000` | `40,000` |

*(Windows WebView2 confirmed `showSaveFilePicker AVAILABLE: true` and `sessionInvalidated: true` on recovery with `0` console errors.)*

---

## 4. Automated Test & Build Verification

### 4.1 New Recovery & Portability Tests (`apps/desktop/src-tauri/tests/restore_recovery_test.rs` — 10/10 PASS)

- `b12_01_existing_unresolved_rollback_snapshot_preserved_and_blocks_new_restore`
- `b12_02_failure_before_snapshot_leaves_live_db_and_recovery_clean`
- `b12_03_interrupted_after_prepared_preserves_newer_live_data_on_restart`
- `b12_04_interrupted_after_replace_before_verify_blocks_startup_and_preserves_snapshot`
- `b12_05_migration_failure_rolls_back_and_preserves_exact_balances`
- `b12_06_failed_rollback_retains_snapshot_and_blocks_subsequent_restore_and_restart`
- `b12_07_committed_restore_with_interrupted_cleanup_completes_safely_on_restart`
- `b12_08_damaged_journal_and_tampered_recovery_snapshot_fail_closed`
- `b12_09_concurrent_restore_attempts_are_serialized_or_rejected`
- `b11_01_fresh_device_recovery_and_post_init_lockout_and_archive_checksum`

### 4.2 Full Verification Matrix

| Verification | Result |
|---|---|
| Full Rust regression suite (`cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --no-fail-fast`) | **PASS** (`60 suites` incl. 0-test doc-tests, **`1,080 passed, 0 failed, 0 ignored`**, exit 0, 24m 4s) |
| `backup_restore_test` | **PASS** (`18 passed, 0 failed, 0 ignored`) |
| `restore_recovery_test` | **PASS** (`10 passed, 0 failed, 0 ignored`) |
| `wave6_security_test` | **PASS** (`6 passed, 0 failed, 0 ignored`) |
| `reports_analytics_test` | **PASS** (`22 passed, 0 failed, 0 ignored`) |
| `daily_report_test` | **PASS** (`14 passed, 0 failed, 0 ignored`) |
| `npm.cmd --workspace=@merchant-os/desktop run typecheck` (`tsc --noEmit`) | **PASS** (exit 0) |
| Frontend production build (`vite build`) | **PASS** (`dist/assets/index-CDys1RR6.js`, `774.88 kB`) |
| `npm.cmd test` | **PASS** (`36 passed, 0 failed`: 10 `@merchant-os/admin-portal` + 26 `@merchant-os/tests`) |
| Windows native `cargo build --bin desktop` | **PASS** (pre-existing MinGW `.rsrc merge failure` linker warning) |
| Android ARM64 debug APK build | **PASS** (exit 0) |
| `git diff --check` | **PASS** (zero whitespace/conflict issues; LF/CRLF warnings only) |
| `apps/desktop/src/App.tsx` line count & truncation check | **PASS** (`16,355` lines, `0` `truncated for diff preview` markers) |

---

## 5. Final Android Debug APK Metadata

- **Path:** `C:\Users\adity\Merchant OS\apps\desktop\src-tauri\gen\android\app\build\outputs\apk\universal\debug\app-universal-debug.apk`
- **Timestamp:** `2026-12-26T21:14:46.4548090+05:30`
- **Size:** `367,190,502` bytes
- **Package ID:** `com.merchantos.desktop`
- **SHA-256:** `1C18FF86A8875BCE11686DC2686B213F1F7D7F02B73B26D2254AE528750AB5F2`

---

## 6. Screenshot Evidence

All saved in `C:\Users\adity\.gemini\antigravity\brain\bec1754c-e27d-4cab-9f1f-e10032dc1772\scratch\`:

- **Android Emulator:** `p791_android_01_onboarding_recover.png`, `p791_android_02_backups_ui.png`, `p791_android_03_saf_save_dialog.png`, `p791_android_04_after_saf_save.png`, `p791_android_05_saf_open_dialog.png`, `p791_android_06_recovery_modal.png`
- **Windows Native Tauri:** `p791_win_01_onboarding_recover.png`

---

## 7. AppData Database Safety

Verified untouched post-QA:

- `dev_merchant_os.db`: `4,096` bytes (`9/20/2026 1:36:18 PM`), WAL `2,628,592` bytes (`12/7/2026 11:05:37 PM`)
- `merchant_os.db`: `794,624` bytes (`12/1/2026 8:12:48 PM`), WAL `4,124,152` bytes (`12/15/2026 1:45:24 AM`)

---

## 8. Remaining Limitations & Operational Notes

- **Physical Android device:** Not connected via ADB; hardware verification remains pending.
- **Windows native OS file-dialog click-through:** `window.showSaveFilePicker` availability (`true`), fresh-device recovery, and export IPC were verified on Windows WebView2; interactive OS file-dialog click-through was not automated via UIAutomation.
- **Host IDE diff-tab note:** Earlier sessions observed the IDE's diff preview buffer truncating `apps/desktop/src/App.tsx` to ~11,198 lines with `... [truncated for diff preview]`. Disk copy is verified clean at `16,355` lines (`0` markers); close any stale IDE diff tab for `App.tsx` without saving over disk.
- **Pre-existing non-blocking warnings:** Windows MinGW linker emits `.rsrc merge failure: multiple non-default manifests`, and a few existing Rust test files carry unused-variable compiler warnings.
