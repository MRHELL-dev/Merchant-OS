# Phase 7.9 · Backup & Restore — Android-First Audit, Remediation & Cross-Platform Verification

Status: **VERIFIED (Android Emulator + Native Windows Tauri + Cross-Platform Android → Windows Restore; Physical Android Device Not Connected)**

Published baseline: `aa043e695d5dddee1768411a1bd316fea876c51d` (`main...origin/main`, remote `git@github.com:MRHELL-dev/Merchant-OS.git`).

No Git staging, commits, or pushes were performed. Neither `merchant_os.db` nor `dev_merchant_os.db` was modified.

## 1. Architecture & Storage Model

- **Snapshot format:** `.mosbackup` JSON envelope containing `BackupManifest` (`backupFormatVersion`, `appVersion`, ISO-8601 `createdAt`, `backupType`, `businessId`, `businessName`, `checksumSha256`, per-table row counts, `totalRecords`, `payloadSizeBytes`, optional `note`) and base64-encoded raw SQLite 3 database bytes.
- **Consistency:** `DatabaseManager::create_consistent_snapshot` holds the exclusive connection mutex, runs `PRAGMA wal_checkpoint(PASSIVE)`, and executes `VACUUM INTO` to produce a single self-contained snapshot including all committed WAL transactions and excluding uncommitted work.
- **Storage locations (100% offline, app-private):**
  - Android: `<app_data_dir>/backups/` (scratch: `<app_cache_dir>/backup_scratch/`).
  - Windows: `<db_dir>/backups/` (sibling of active SQLite database; scratch: `<app_cache_dir>/backup_scratch/`).
- **Uninstall / device-replacement limitation:** App-private storage is permanently deleted on app uninstall or device replacement. The UI now explicitly displays an **App-Private Local Storage** disclosure and provides Admin-only **Export** (Web Share API on Android with download fallback) and **Import** (validated in scratch storage before atomic save under a server-generated filename) with zero broad storage permissions and zero cloud dependency.
- **Restore lifecycle:** Admin authorization → single-handle no-follow read → full sandbox validation (JSON, format version, SQLite magic header, payload length, SHA-256, `PRAGMA integrity_check`, `PRAGMA foreign_key_check`, 20 core tables, unknown/future `schema_migrations` rejection, active `ADMIN` invariant) → durable `VACUUM INTO` pre-restore rollback copy → SQLite Online Backup API page transfer → `PRAGMA wal_checkpoint(TRUNCATE)` → idempotent forward schema migration (for older supported backups) → post-switch verification (or immediate rollback, retaining the recovery snapshot path if rollback itself fails) → audit log write → **mandatory `AuthSession` invalidation & purge of all 8 `Prepared*Cache` entries** → forced re-authentication in the UI.
- **Automatic backup policy:** Honest on-demand / startup trigger policy (no background OS service). When `autoBackupEnabled = true` and `internetAvailable = true`, creates at most **1 automatic backup per UTC calendar date** and retains the newest **7** auto-backups (sorted deterministically by manifest ISO-8601 `createdAt`). Manual and imported backups are never purged by retention cleanup.

## 2. Numbered Findings & Resolutions

| ID | Severity | Finding | Root Cause / Files | Resolution | Status |
|---|---|---|---|---|---|
| **B-01** | Critical | Stale session & prepared caches survived DB restore | `restore_backup_inner_with_paths` (`commands.rs`) never called `session.set_identity(None)`; `handleExecuteRestore` (`App.tsx`) never logged out | Invalidates `AuthSession` + purges all 8 `Prepared*Cache` entries; sets `sessionInvalidated: true`; UI clears local token/caches and forces re-login | **Resolved** |
| **B-02** | Critical | Incomplete validation & no future/older schema handling | `backup/mod.rs` checked only 3 tables (`users`, `businesses`, `products`), ignored `schema_migrations`, and `db/mod.rs` skipped post-restore migrations | Added `REQUIRED_CORE_TABLES` (20 tables), `KNOWN_MIGRATION_VERSIONS` (`V1..V21`) future-version rejection (`INCOMPATIBLE`), error propagation, and idempotent post-restore migration (`run_license_migrations` / `run_migrations`) | **Resolved** |
| **B-03** | High | No backup export/import portability | Backups trapped in app-private storage with zero export/import IPC or UI | Added Admin-only `export_backup` / `import_backup` (`backup/mod.rs`, `commands.rs`, `lib.rs`, `shared/src/contracts/backup.ts`, `backup.service.ts`, `App.tsx`) with native Share Sheet/download and strict sandbox validation | **Resolved** |
| **B-04** | High | `SystemTime` debug strings displayed as `"Invalid Date"` | `backup/mod.rs` used `format!("{:?}", SystemTime::now())`; `next_audit_token` used `now + seq` | Switched to `now_utc_iso()` and `format_timestamp_to_iso()` (`db/time.rs`) + collision-free `now_ms * 10_000 + (seq % 10_000)` | **Resolved** |
| **B-05** | High | Temp-file leaks, missing Unix `O_NOFOLLOW`, silent corrupt files | `backup/mod.rs` skipped `.tmp` cleanup on write/rename errors, omitted `O_NOFOLLOW` on Unix/Android, and ignored corrupted `.mosbackup` entries | Added `.tmp` cleanup on all error paths, arch-accurate `O_NOFOLLOW` on Unix/Android, symlink checks & `corruptedFilesCount` in `list_backups_with_corrupted_count`, and WAL `TRUNCATE` checkpoints + retained rollback path on critical failure | **Resolved** |
| **B-06** | High | Misleading auto-backup copy, no duplicate guard, nondeterministic retention sort | `run_auto_backup_inner` had no daily guard; `apply_auto_retention` relied on `meta.created()` | Added UTC same-day duplicate prevention, ISO-based deterministic retention sort, and truthful UI copy | **Resolved** |
| **B-07** | Medium | Frontend/backend RBAC mismatch on Admin-only controls | Employees with `BACKUP_RESTORE` saw Restore/Auto-Toggle buttons that backend rejected | Gated Auto-Backup toggle, Export, Import, and Restore to `ADMIN` role in UI and backend | **Resolved** |
| **B-08** | Medium | Narrow-screen overflow & wrapping in Backups workspace/modals | Missing `overflowX: "auto"`, long filenames overflowed toast/modal checkbox, inaccurate integrity label | Added horizontal table scroll wrapper, `wordBreak`/`overflowWrap` on `.notification-toast`, filenames, and restore checkbox, padded/wrapping modal footer, stable IDs, and `"SQLite Integrity Check"` label | **Resolved** |
| **B-09** | Medium | Stale backup UI state on logout | `handleLogout` did not clear backup state | Added `clearBackupSession()` invoked on logout and restore | **Resolved** |
| **B-10** | Medium | Android first-launch-after-clear stall (`"Initializing sovereign database..."`) | Live diagnosis proved React mounted (~1.2–1.5s) before Rust `setup()` finished migrations (~2.5s) and called `app.manage(db)`; first IPC call either rejected with `state not managed for field 'db'` or stayed unsettled indefinitely | Added bounded `1500ms` per-attempt `Promise.race` startup retry (12 attempts max, retrying **only** transient startup-readiness races) + `15s` slow-init `Retry Initialization` button; **never** retries real DB errors or fakes readiness | **Resolved** (verified across consecutive `pm clear` launches) |
| **B-11** | Low | Missing format version `0` / SQLite magic / payload size / 100 MB caps | `validate_and_extract_backup_content` accepted `backup_format_version == 0` and unbounded strings | Rejected version `0` and `> 1`, enforced `SQLite format 3\0` header check, manifest payload size parity, empty check, and 100 MB cap | **Resolved** |

## 3. Financial Reconciliation & Cross-Platform Portability

Executed identically on **Android Emulator (`MerchantOS77_QA`)** and **Native Windows Tauri (`desktop.exe`)** — including exporting Backup A from Android (`android_exported_backup_A.mosbackup`, `1,022,734` bytes; **Complete Archive SHA-256:** `A1D3545C280AA7E145592AA579D35FB1FD4854BC307C75807386BCB7F9897659`, **Embedded SQLite Snapshot SHA-256:** `9955E43B6732544CEC91B05D6AAF476A34C28D03E9F8CF91E2FF7F1E769CBDF4`), importing it into Windows, validating, restoring, authenticating with Android's `qa79_admin` credentials, and comparing integer paise reports:

> **Correction note (Phase 7.9.1, B-13):** The original Phase 7.9 draft labeled the embedded SQLite snapshot checksum (`9955E43B...CBDF4`) as the exported archive checksum. Both distinct values are now explicitly labeled above. See [Phase 7.9.1 verification](PHASE-7.9.1-PORTABILITY-AND-RECOVERY-VERIFICATION.md) for freshly generated SAF export/import checksums and native dialog evidence.

| Metric (minor units / paise) | Android State A | Android After Restore A | Windows Restored from Android Export | Match |
|---|---:|---:|---:|:---:|
| Gross Sales | `78,000` | `78,000` | `78,000` | **EXACT** |
| Customer Returns | `6,000` | `6,000` | `6,000` | **EXACT** |
| Net Sales | `72,000` | `72,000` | `72,000` | **EXACT** |
| Total Purchases | `100,000` | `100,000` | `100,000` | **EXACT** |
| Operating Expenses | `5,000` | `5,000` | `5,000` | **EXACT** |
| Gross Profit | `24,000` | `24,000` | `24,000` | **EXACT** |
| Operating Profit | `19,000` | `19,000` | `19,000` | **EXACT** |
| Net Recorded Movement | `−33,000` | `−33,000` | `−33,000` | **EXACT** |
| Live Receivables | `20,000` | `20,000` | `20,000` | **EXACT** |
| Live Payables | `20,000` | `20,000` | `20,000` | **EXACT** |

*(State B before restoring A had `grossSales: 123,000` and `expenses: 15,000`. Cancelled restore preserved `123,000` with zero side effects.)*

## 4. Automated Test & Build Results

| Verification | Result |
|---|---|
| `npm.cmd --workspace=@merchant-os/shared run build` | **PASS** (exit 0) |
| `npm.cmd --workspace=@merchant-os/desktop run typecheck` | **PASS** (exit 0) |
| `npm.cmd --workspace=@merchant-os/desktop run build` | **PASS** (`dist/assets/index-Bfx8-OO6.js`, `765.25 kB`) |
| `npm.cmd test` | **PASS** (`36 passed, 0 failed`: 10 admin-portal + 26 `@merchant-os/tests`) |
| `cargo test --test backup_restore_test` | **PASS** (`18 passed, 0 failed, 0 ignored` — includes 8 new tests `test_11`–`test_18`) |
| `cargo test --test wave6_security_test` | **PASS** (`6 passed, 0 failed, 0 ignored` — updated to assert B-01 session invalidation & B-06 dup guard) |
| `cargo test --test reports_analytics_test` | **PASS** (`22 passed, 0 failed, 0 ignored`) |
| `cargo test --test daily_report_test` | **PASS** (`14 passed, 0 failed, 0 ignored`) |
| Full Rust regression suite (`cargo test --no-fail-fast`) | **PASS** (`59 suites, 1,070 passed, 0 failed, 0 ignored`, exit 0) |
| Windows native `cargo build --bin desktop` | **PASS** (pre-existing `.rsrc merge failure` linker warning) |
| Android ARM64 debug APK build | **PASS** (exit 0) |
| `git diff --check` | **PASS** (zero whitespace/conflict issues) |

## 5. Final Android Debug APK Metadata

- **Path:** `C:\Users\adity\Merchant OS\apps\desktop\src-tauri\gen\android\app\build\outputs\apk\universal\debug\app-universal-debug.apk`
- **Timestamp:** `2026-12-26T20:16:17.4701470+05:30`
- **Size:** `367,184,406` bytes
- **Package ID:** `com.merchantos.desktop`
- **SHA-256:** `9B768F71BE8E75AB1F85139866892405D7D2902D771C67C512D3B0BBBFF54848`

## 6. Screenshot Evidence

All saved in `C:\Users\adity\.gemini\antigravity\brain\bec1754c-e27d-4cab-9f1f-e10032dc1772\scratch\`:

- **Android Emulator:** `p79_android_01_backups_empty.png`, `p79_android_02_backups_list.png`, `p79_android_03_inspect_modal.png`, `p79_android_04_restore_modal.png`.
- **Windows Native Tauri:** `p79_win_01_backups.png`, `p79_win_02_restore_modal.png`.

## 7. Production Database Safety Evidence

Unchanged before and after all tests:
- `dev_merchant_os.db`: `4,096` bytes (`9/20/2026 1:36:18 PM`), WAL `2,628,592` bytes (`12/7/2026 11:05:37 PM`).
- `merchant_os.db`: `794,624` bytes (`12/1/2026 8:12:48 PM`), WAL `4,124,152` bytes (`12/15/2026 1:45:24 AM`).

## 8. Remaining Limitations

- **Physical Android device:** Not connected via ADB; hardware verification remains pending.
- **Native Android file picker UI click-through:** Export/import backend IPC and cross-platform Android→Windows transfer are verified end-to-end; interactive OS system file-picker / share-sheet dialog dismissal on a physical handset remains unverified.
- **Windows → Android live UI import:** Tested via Rust automated tests (`test_14`) and Android → Windows live UI; reverse live emulator file-picker click-through not executed.
- **Pre-existing non-blocking notes:** Two background order notification poller console errors appear for restricted `BACKUP_RESTORE`-only employees (same behavior noted in Phase 7.8.4 for `REPORTS`-only employees). Windows MinGW emits the pre-existing `.rsrc merge failure` linker warning.
- **Host IDE note:** During this session the IDE's diff preview buffer briefly wrote a truncation marker (`... [truncated for diff preview]`) into `apps/desktop/src/App.tsx`; it was immediately restored from `HEAD` and cleanly re-patched (`16,143` lines verified, `tsc` + `vite build` clean). Close any stale IDE diff tab for `App.tsx` without saving over disk.
