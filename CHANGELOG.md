# Changelog

All notable changes to Merchant OS are documented in this file based on verified repository history and completed phases.

---

## [Unreleased] — Phase 7.9.2 Recovery Journal Durability & Cleanup Safety

- Handled every recovery journal write and artifact cleanup result explicitly in `apps/desktop/src-tauri/src/db/mod.rs` (`B-14`), adding `#[cfg(unix)]` parent-directory `sync_all()`, `recovery_locked` write protection, and `last_restore_db_changed` tracking so partial-success restores never delete the rollback snapshot and always invalidate `AuthSession` + prepared caches in `commands.rs` (skipping post-failure `audit_logs` writes in `backup/mod.rs`).
- Hardened startup cleanup (`B-15`) with `open_readonly_no_create` (`symlink_metadata` + `SQLITE_OPEN_READ_ONLY`, never creating missing DBs), requiring active `ADMIN` + integrity for `COMMITTED_PENDING_CLEANUP`, allowing legitimate zero-admin onboarding DBs for `ROLLED_BACK_PENDING_CLEANUP` and `PREPARED`, and ordering removals rollback-first/journal-last with retryable cleanup errors.
- Added strict recovery journal metadata validation (`B-16`: `version = 1` defaulting recognized Phase 7.9.1 journals, `rst_*` `tx_id`, exact `rollback_{tx_id}.db` single relative component, 64-hex SHA-256, non-symlink checks, and canonical directory containment).
- Verified with `1,094/1,094` Rust tests (`24/24` `restore_recovery_test`, `18/18` `backup_restore_test`, `6/6` `wave6_security_test`), `36/36` frontend tests, Windows native build, and fresh Android ARM64 debug APK; see [Phase 7.9.2 verification](docs/reviews/PHASE-7.9.2-RECOVERY-DURABILITY-VERIFICATION.md).

## [Unreleased] — Phase 7.9.1 Backup Portability, Interrupted Restore Recovery & Checksum Clarification

- Implemented native Android Storage Access Framework (`window.MerchantOsSaf` in `MainActivity.kt`) using `ACTION_CREATE_DOCUMENT` / `ACTION_OPEN_DOCUMENT` with zero broad storage permissions, `flush()`/`fd.sync()`/close, read-back SHA-256 verification, 100 MB safety cap, and distinct outcomes (`SAVED`, `SELECTED`, `CANCELLED`, `UNSUPPORTED`, `PERMISSION_DENIED`, `INSUFFICIENT_STORAGE`, `FAILED`) (`B-11`).
- Added cross-platform `backup-portability.ts` helper (Android SAF, Windows File System Access API with read-back verification, and honest `DOWNLOAD_INITIATED` fallback), explicit non-encryption/sensitivity disclosure, and **Recover Existing Store from Backup** on `FIRST_RUN_ADMIN_SETUP` (`validate_recovery_backup` / `recover_store_from_backup`, strictly `admin_count == 0`).
- Implemented durable restore recovery journal (`.restore_recovery/active_restore.json` + `rollback_<tx_id>.db`) in `apps/desktop/src-tauri/src/db/mod.rs` with startup detection failing closed in `lib.rs`, `AtomicBool` concurrent restore guard, and preserved rollback snapshots on failure (`B-12`).
- Fixed fresh-device rollback verification bug by preserving `live_had_active_admin` (`verify_live_state_with_options`) while continuing to require an active `ADMIN` on every restored candidate database.
- Explicitly distinguished **complete `.mosbackup` archive SHA-256** from **embedded SQLite snapshot SHA-256** across docs and recovery preview UI (`B-13`).
- Verified with `1,080/1,080` Rust tests (`18/18` `backup_restore_test`, `10/10` `restore_recovery_test`, `6/6` `wave6_security_test`), `36/36` frontend tests, live offline Android emulator SAF save/cancel/open/fresh-recovery QA, and bidirectional Android ↔ Windows native Tauri recovery; see [Phase 7.9.1 verification](docs/reviews/PHASE-7.9.1-PORTABILITY-AND-RECOVERY-VERIFICATION.md).

## [Unreleased] — Phase 7.9 Backup & Restore

- Fixed post-restore session persistence (`B-01`) by invalidating `AuthSession` and purging all 8 `Prepared*Cache` entries after successful restore, forcing re-authentication in the UI.
- Hardened backup validation (`B-02`, `B-11`) to require all 20 core tables, validate SQLite magic header and payload size, reject format version `0` or future/unknown `schema_migrations`, enforce 100 MB cap, and run idempotent forward migrations on older supported backups during restore.
- Added Admin-only offline backup portability (`B-03`: `export_backup` / `import_backup` IPC + UI) and an explicit App-Private Local Storage disclosure.
- Fixed `"Invalid Date"` backup timestamps (`B-04`) using `now_utc_iso()` and `format_timestamp_to_iso()`, added temp-file cleanup + Unix `O_NOFOLLOW` + `corruptedFilesCount` (`B-05`), and added same-day duplicate prevention + ISO-sorted auto-backup retention (`B-06`).
- Resolved the Android first-launch-after-clear initialization stall (`B-10`) with a bounded `1500ms` per-attempt startup IPC retry for the transient Tauri unmanaged-state race plus a `15s` slow-init retry button.
- Verified with `1,070/1,070` Rust tests (`18/18` `backup_restore_test`, `6/6` `wave6_security_test`), `36/36` frontend tests, live offline Android emulator QA, and live cross-platform Android → Windows native Tauri restore; see [Phase 7.9 verification](docs/reviews/PHASE-7.9-BACKUP-RESTORE-VERIFICATION.md).

## [Unreleased] — Phase 7.8 Reports & Analytics (7.8.1 / 7.8.2 / 7.8.3 Hardening)

- Fixed fractional multi-sale-line COGS rounding discrepancy (F23) by preserving `total_recognized_cost_cents` in `SaleProductCostPool::Uniform` and allocating returned COGS via pure `i128` `allocate_cumulative_cost`.
- Fixed cross-date payment recognition (F20), return header/line-item total reconciliation (F21), and split return line COGS overcounting (F22) in `apps/desktop/src-tauri/src/reports.rs`.
- Completed interactive acceptance QA on offline Android emulator (F16) and isolated Windows native Tauri (F17) with exact cross-platform financial parity, RBAC denial, session invalidation, and restart persistence; see [Phase 7.8.4 report](docs/reviews/PHASE-7.8.4-INTERACTIVE-ACCEPTANCE-QA.md).
- See [Phase 7.8.3 report](docs/reviews/PHASE-7.8.3-ROUNDING-AND-ACCEPTANCE-QA.md).

- Added date-range `ReportsAnalyticsDto` (`get_reports_analytics` Tauri IPC command in `apps/desktop/src-tauri/src/reports.rs`) with presets, custom date ranges, period comparison, and daily trend breakdown.
- Reconciled Gross/Net Sales, Collections by payment method, Khata recoveries, Purchases, Supplier returns & settlements, Phase 7.7 Operating Expenses, Historical COGS (with missing-cost detection), Operating Profit, Recorded Cash Movement, and Product Performance in integer paise / milli-units.
- Fixed leap-day underflow in `days_to_ymd` (`src/db/time.rs`) and enforced strict Gregorian calendar validation (`parse_and_validate_ymd`) across daily and range reports.
- Added `ReportsAnalyticsWorkspace` (`Reports` tab in `App.tsx`) with stale-request cancellation and logout/session-switch cache clearing.
- See [Phase 7.8 verification](docs/reviews/PHASE-7.8-REPORTS-ANALYTICS-VERIFICATION.md).

## [Unreleased] — Phase 7.7 Expenses

- Expense entry now parses decimal rupees and Indian grouping directly into paise. The ledger distinguishes loading from a confirmed zero balance.
- Cancelling a review discards its server-side quote. Signing out or switching users invalidates pending quotes across all eight transaction caches.
- Android expense dialogs support a reduced keyboard viewport and landscape scrolling. Receipts use the stored actor.
- See [Phase 7.7 verification](docs/reviews/PHASE-7.7-EXPENSES-VERIFICATION.md).

## [Unreleased] — Android Compatibility & Core Merchant Workflows (Phases 7.1–7.6)

### Added & Improved
- **Android Platform Support (Phases 7.1–7.2E):**
  - Added `cdylib` crate type in `apps/desktop/src-tauri/Cargo.toml` and completed the Tauri 2 Android Gradle scaffold (`apps/desktop/src-tauri/gen/android/`).
  - Configured edge-to-edge safe-area inset handling in `MainActivity.kt` and `index.html`.
  - Isolated Windows-only `WebView2Loader.dll` into `apps/desktop/src-tauri/tauri.windows.conf.json` so it is excluded from Android APKs.
  - Updated Rust backup temporary storage (`apps/desktop/src-tauri/src/backup/mod.rs`) to use app-managed directories compatible with Android.
  - Fixed Android portrait responsive layout in Product Catalog and Stock Adjustments (`apps/desktop/src/index.css`).
- **Inventory & Dashboard Integration (Phase 7.5B):**
  - Fixed Android portrait card overlap in `.stock-corrections-layout-grid` (`apps/desktop/src/index.css`).
  - Added `loadCorrectionsData()` refresh when navigating via Dashboard `Manage Stock ->` (`apps/desktop/src/App.tsx`).
- **Customer Credits Reliability (Phase 7.5E):**
  - Added duplicate-submission guard (`confirmingPayment` + `activeConfirmTokensRef`) to `handleConfirmPayment` (`apps/desktop/src/App.tsx`).
- **Returns Transaction Linking & Cumulative Validation (Phase 7.6 Follow-up):**
  - Extended `ReturnsFormData` (`commands.rs`, `shared/src/contracts/returns.ts`) with recent `sales` and `purchases` and per-item remaining returnable quantities.
  - Enforced backend validation and historical `sale_items.unit_price_cents` / `purchase_items.unit_cost_cents` pricing for linked returns in `prepare_*_return_inner` and `confirm_*_return_inner` using `TransactionBehavior::Immediate`.
  - Added Original Sale / Original Purchase selectors in Customer Return and Supplier Return modals (`apps/desktop/src/App.tsx`).
  - Added `test_27`, `test_28`, and `test_29` to `apps/desktop/src-tauri/tests/returns_ipc_test.rs`.
- **Repository Documentation:**
  - Updated `README.md` and added `docs/ARCHITECTURE.md`, `docs/DEVELOPMENT_GUIDE.md`, `docs/ANDROID_BUILD.md`, `docs/DATABASE.md`, `docs/FEATURES.md`, `docs/ROADMAP.md`, `docs/AI_HANDOVER.md`, `CONTRIBUTING.md`, and `CHANGELOG.md`.

---

## [0.1.0 Foundation & Workspace Modularization] — Prior Commits on `main`

- `b6f36e4` — `docs: add project documentation and development scripts`
- `3df89a8` — `feat: add cloud infrastructure and admin portal`
- `893084a` — `refactor: modularize desktop frontend`
- `d33f7b0` — `test: add Rust backend coverage`
- `03df53f` — `refactor: organize Rust backend modules`
- `c295803` — `feat: organize database schema and shared contracts`
- `ffe2571` — `chore: prepare repository for Android development`
- `ecfdd8a` — `style: refine UI to professional business aesthetic`
- `c076a24` — `fix: make migrations compatible with existing databases`
- `f75bd71` — `feat: add daily sales report`
