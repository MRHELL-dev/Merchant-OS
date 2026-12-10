# Merchant OS — Wave 6 Security Remediation Report

**Completion Date:** 2026-12-09
**Scope:** Strictly Wave 6 Security Remediation (`STAB-BE-02`, `STAB-BE-03`, `STAB-BE-01`)
**Baseline Review:** `docs/reviews/FINAL-STABILITY-REVIEW.md`
**Git Branch / Base HEAD:** `main` @ `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1` (uncommitted working tree preserved; zero commits/resets performed)

---

## 1. Executive Summary

All three **High-severity** security findings identified in `docs/reviews/FINAL-STABILITY-REVIEW.md` (`STAB-BE-02`, `STAB-BE-03`, `STAB-BE-01`) have been remediated, covered by dedicated regression tests in `apps/desktop/src-tauri/tests/wave6_security_test.rs`, and verified against the full Rust test suite and workspace JS/TS checks without modifying SQLite schemas, business calculations, or production merchant data.

| Finding ID | Vulnerability | Remediation Status | Verification Summary |
| :--- | :--- | :--- | :--- |
| **STAB-BE-02** | Backup Path Traversal (`validate_backup`, `restore_backup`) | **FIXED AND VERIFIED** | `BackupService::resolve_backup_path` rejects traversal (`../`), nested separators, absolute/drive/UNC paths, symlinks, non-files, and canonical escapes while sanitizing error messages. Verified via `stab_be_02_backup_path_traversal_and_containment_enforced` (`ok`). |
| **STAB-BE-03** | Empty-Token Admin Auto-Elevation (`subscription/commands.rs`, `license/commands.rs`) | **FIXED AND VERIFIED** | Removed all empty-token DB fallback queries from `require_owner_or_admin_session`; updated `App.tsx` handlers to forward stored session tokens; separated explicit authenticated desktop `AuthSession` DB-verified onboarding wrappers. Verified via `stab_be_03_strict_session_validation_rejects_empty_and_invalid_tokens`, `subscription_test` (`53/53`), `license_test` (`36/36`), and `first_run_offline_startup_test` (`5/5`). |
| **STAB-BE-01** | Backup Authorization / RBAC (`create_manual_backup`, `trigger_auto_backup`, `validate_backup`, `get_backup_status`) | **FIXED AND VERIFIED** | Enforced authentication + `PermissionKey::BackupRestore` or `is_admin()` checks consistently across `commands.rs` IPC handlers and `BackupService::create_backup` / `trigger_auto_backup`, and separated a non-IPC `BackupService::run_scheduled_auto_backup` scheduler path. Verified via `stab_be_01_backup_rbac_and_trusted_scheduler_enforced` (`ok`) and `hardening_stress_test` (`13/13`). |

---

## 2. Original Vulnerability & Root Cause for Each Finding

### `STAB-BE-02` — Backup Path Traversal
- **Original Vulnerability:** `validate_backup` and `restore_backup` in `apps/desktop/src-tauri/src/commands.rs` executed `backup_dir.join(&input.file_name)` directly on unvalidated client-supplied `file_name`. `BackupService::validate_backup_file` (`apps/desktop/src-tauri/src/backup/mod.rs`) also did not reject symlinks and returned raw `format!("File does not exist: {:?}", path)` paths in error reports.
- **Root Cause:** Lack of strict single-basename path validation, symlink rejection (`fs::symlink_metadata`), and canonical directory containment (`canonicalize` check against `backup_dir`).

### `STAB-BE-03` — Empty-Token Admin Auto-Elevation
- **Original Vulnerability:** `require_owner_or_admin_session` in `apps/desktop/src-tauri/src/subscription/commands.rs` and `apps/desktop/src-tauri/src/license/commands.rs` treated empty/missing `session_token` values as valid whenever no `ACTIVE` `EMPLOYEE` row existed in `auth_sessions`, falling back to querying `SELECT id FROM merchant_accounts WHERE status = 'ACTIVE' LIMIT 1` and `SELECT id FROM users WHERE role = 'ADMIN' LIMIT 1`. Additionally, invalid tokens triggered `AuthSessionError::SessionNotFound(token)`, which could reflect caller tokens in error messages.
- **Root Cause:** Direct callers (and V1 password login onboarding) relied on `require_owner_or_admin_session` for empty-token fallback rather than requiring a valid `auth_sessions` bearer token in `require_owner_or_admin_session` and separating explicit authenticated desktop `AuthSession` verification (`AuthSession` -> DB `users.role = 'ADMIN' AND is_active = 1`). Meanwhile, five handlers in `apps/desktop/src/App.tsx` hardcoded `sessionToken: ""` instead of reading `localStorage.getItem("merchant_session_token")`.

### `STAB-BE-01` — Backup Authorization / RBAC
- **Original Vulnerability:** In `apps/desktop/src-tauri/src/commands.rs`, `validate_backup` ignored `_session` completely (callable unauthenticated), `get_backup_status` ignored `_session`, and `create_manual_backup` and `trigger_auto_backup` checked only `session.get_identity()?` without enforcing RBAC at the command layer. Furthermore, `BackupService::create_backup` (`apps/desktop/src-tauri/src/backup/mod.rs`) skipped `AuthorizationService::authorize` whenever `backup_type != "MANUAL"`, enabling any authenticated employee to trigger `"AUTO"` backups via `trigger_auto_backup`.
- **Root Cause:** Command handlers lacked uniform `AuthSession` + `AuthorizationService` enforcement before path resolution/service dispatch, and `"AUTO"` backup creation lacked separation between user-initiated IPC calls and internal scheduled execution.

---

## 3. Files Modified & Created

| File Path | Change Role |
| :--- | :--- |
| `apps/desktop/src-tauri/src/backup/mod.rs` | Added `resolve_backup_path`, symlink/non-file hardening in `validate_backup_file` & `restore_backup_file`, sanitized missing/read errors, enforced `PermissionKey::BackupRestore` on all user `create_backup` & `trigger_auto_backup` calls, and added `run_scheduled_auto_backup`. |
| `apps/desktop/src-tauri/src/commands.rs` | Extracted & hardened `get_backup_status_inner`, `toggle_auto_backup_inner`, `create_manual_backup_inner`, `trigger_auto_backup_inner`, `validate_backup_inner`, and `restore_backup_inner` with RBAC + `resolve_backup_path`. |
| `apps/desktop/src-tauri/src/subscription/commands.rs` | Removed empty-token DB fallback from `require_owner_or_admin_session`, sanitized `SessionNotFound` errors against token reflection, and added explicit DB-verified `require_trusted_desktop_admin_context` + `subscription_*_desktop_inner` for authenticated desktop V1 `AuthSession` IPC flows. |
| `apps/desktop/src-tauri/src/license/commands.rs` | Removed empty-token DB fallback from `require_owner_or_admin_session` and added explicit DB-verified `require_trusted_desktop_admin_license_context` for authenticated desktop V1 `AuthSession` IPC flows when `session_token` is omitted. |
| `apps/desktop/src/App.tsx` | Updated 5 subscription/license IPC handlers (`handleActivatePlan`, `handleStartTrial`, `handleCancelSubscription`, `handleImportLicense`, `handleActivateThisDevice`) to send `localStorage.getItem("merchant_session_token") || ""` instead of hardcoded `""`. |
| `apps/desktop/src-tauri/tests/first_run_offline_startup_test.rs` | Migrated first-run V1 Admin onboarding assertions (`test_02`, `test_03`, `test_04`) from the removed empty-token fallback to the explicit authenticated `subscription_*_desktop_inner` API, and strengthened `test_04` to assert strict rejection of both empty tokens and employee `AuthSession`. |
| `apps/desktop/src-tauri/tests/wave6_security_test.rs` *(New)* | Added dedicated Wave 6 security regression suite testing `STAB-BE-02`, `STAB-BE-03`, and `STAB-BE-01`. |

---

## 4. Exact Implementation Changes

1. **`BackupService::resolve_backup_path` (`apps/desktop/src-tauri/src/backup/mod.rs`):**
   - Rejects empty strings, leading/trailing whitespace, `\0`, `/`, `\`, `:`, `.`, `..`, nested paths, Windows drive/UNC prefixes, symlinks (`fs::symlink_metadata`), non-regular files, and non-contained canonical targets (`!canon_target.starts_with(&canon_dir) || canon_target.parent() != Some(canon_dir.as_path())`).
   - Returns generic errors (`"Selected backup file does not exist."`, `"Invalid backup file name..."`) without leaking absolute OS filesystem paths.
2. **Symlink & Error Hardening in `validate_backup_file` & `restore_backup_file` (`backup/mod.rs`):**
   - Checks `fs::symlink_metadata(path)` prior to file reads, rejecting symlinks and non-files, and sanitizes missing/IO error strings.
3. **Backup Command & Service Authorization (`commands.rs`, `backup/mod.rs`):**
   - Extracted `require_backup_permission` (`session.get_identity()?` + `AuthorizationService::authorize(conn, &identity, PermissionKey::BackupRestore.as_str())`).
   - Applied RBAC checks **before** filesystem path resolution in `validate_backup_inner` and `restore_backup_inner`.
   - Enforced `AuthorizationService::authorize` unconditionally in `BackupService::create_backup` and `BackupService::trigger_auto_backup`, and introduced `BackupService::run_scheduled_auto_backup` as the non-IPC trusted internal scheduler path.
4. **Strict Session Enforcement (`subscription/commands.rs`, `license/commands.rs`, `App.tsx`):**
   - `require_owner_or_admin_session` now unconditionally rejects missing, empty, whitespace-only, invalid, expired, revoked, non-`OWNER`/`ADMIN`, or cross-account tokens without querying fallback admin rows or echoing submitted tokens.
   - Tauri `#[tauri::command]` wrappers dispatch non-empty or whitespace tokens exclusively through strict `*_inner` -> `require_owner_or_admin_session`. Only when `session_token` is omitted (`None` or exact `""`), Tauri IPC requires an active in-memory `AuthSession` proven in SQLite to be an active `'ADMIN'` (`require_trusted_desktop_admin_*`).

---

## 5. Authorization Behavior: Before vs. After

| Surface / Operation | Behavior Before Wave 6 | Behavior After Wave 6 |
| :--- | :--- | :--- |
| `validate_backup` (`commands.rs`) | Ignored `_session`; unauthenticated callers could read arbitrary files via `backup_dir.join(file_name)` and inspect backup metadata/errors with raw path disclosure. | Requires authenticated session with `BACKUP_RESTORE` permission (Admin or permitted Employee); enforces single-basename canonical containment inside `backup_dir`; generic errors only. |
| `restore_backup` (`commands.rs`) | Verified `session` + Admin inside `restore_backup_file`, but resolved unvalidated `backup_dir.join(&input.file_name)` without traversal/symlink rejection. | Verifies `session` + `identity.is_admin()` first, then enforces `resolve_backup_path` containment + symlink rejection before sandbox validation/atomic restore. |
| `get_backup_status` (`commands.rs`) | Ignored `_session`; any caller could list backup metadata. | Enforces `session.get_identity()` + `AuthorizationService::authorize(..., BACKUP_RESTORE)`. |
| `create_manual_backup` (`commands.rs`) | Checked `session.get_identity()?` in command, delegated `"MANUAL"` auth check solely to `BackupService`. | Enforces `session.get_identity()?` + `PermissionKey::BackupRestore` at both command layer (`commands.rs`) and service layer (`backup/mod.rs`). |
| `trigger_auto_backup` (`commands.rs` & `backup/mod.rs`) | `BackupService::create_backup` skipped auth when `backup_type != "MANUAL"`, letting any Employee trigger `"AUTO"` snapshots over IPC. | IPC handler requires Admin (`identity.is_admin()`); `BackupService::create_backup` & `trigger_auto_backup` enforce `PermissionKey::BackupRestore` unconditionally; background scheduling uses explicit non-IPC `run_scheduled_auto_backup`. |
| `subscription_create` / `activate` / `start_trial` / `cancel` (`*_inner`) | Empty/whitespace `session_token` auto-elevated to first `ADMIN` whenever no `ACTIVE` `EMPLOYEE` existed in `auth_sessions`. | `*_inner` unconditionally rejects missing, empty, whitespace, forged, expired, revoked, Employee, and cross-account tokens. Tauri IPC falls back ONLY to verified active DB `ADMIN` via `State<AuthSession>` when `session_token == ""`. |
| `license_import` / `activate_device` / `revoke` (`*_inner`) | `None` / empty / whitespace `session_token` auto-elevated to first `ADMIN` whenever no `ACTIVE` `EMPLOYEE` existed in `auth_sessions`. | `*_inner` unconditionally rejects `None`, empty, whitespace, forged, expired, revoked, Employee, and cross-account tokens. Tauri IPC falls back ONLY to verified active DB `ADMIN` via `State<AuthSession>` when `session_token` is `None` or `""`. |

---

## 6. Tests Added & Updated

### New Regression File: `apps/desktop/src-tauri/tests/wave6_security_test.rs` (`3 / 3` Passed)
1. **`stab_be_02_backup_path_traversal_and_containment_enforced`:**
   - Tests valid basename acceptance, `../` and `..\` traversal targeting real backup files outside `backup_dir`, nested `sub/` paths, `.` / `..`, `./file`, absolute UNIX/Windows paths, Windows drive-relative paths (`C:...`), UNC paths (`\\127.0.0.1\...`, `//server/share/...`), whitespace/empty strings, missing files, error-message path non-leakage, and symlink escape rejection (when supported by OS symlink privileges).
2. **`stab_be_03_strict_session_validation_rejects_empty_and_invalid_tokens`:**
   - Verifies strict rejection across Subscription & License helpers and `*_inner` commands for missing (`None`), empty (`""`), whitespace (`"   "`, `"\t\n"`), forged/invalid tokens (asserting non-reflection of token text in errors), valid Employee sessions, cross-account mismatches, revoked sessions, expired sessions, databases with no active sessions at all (even with an `ADMIN` row in DB), valid Admin bearer sessions, and trusted desktop `AuthSession` boundaries (rejecting unauthenticated/Employee `AuthSession`, accepting verified DB `ADMIN`).
3. **`stab_be_01_backup_rbac_and_trusted_scheduler_enforced`:**
   - Verifies Admin manual backup/validate/restore success, unauthenticated denial across all 6 backup IPC operations, unauthorized Employee denial across all 6 IPC commands plus direct `BackupService::create_backup(..., "AUTO", ...)` and `trigger_auto_backup`, Employee with granted `BACKUP_RESTORE` permission following permission policy (allowed status/create/validate; still strictly denied on Admin-only restore/toggle/trigger), and `BackupService::run_scheduled_auto_backup` offline/disabled/online behavior.

### Strengthened Existing First-Run Test: `apps/desktop/src-tauri/tests/first_run_offline_startup_test.rs` (`5 / 5` Passed)
- Updated `test_02`, `test_03`, `test_04` onboarding calls to invoke the explicit authenticated `subscription_activate_desktop_inner` / `subscription_start_trial_desktop_inner` API requiring a valid `&AuthSession`, and updated `test_04` to assert both strict empty-token rejection (`SubscriptionUnauthorized`) and Employee `AuthSession` rejection (`UnauthorizedRole("EMPLOYEE")`).

---

## 7. Commands Executed & Exact Final Results

All checks below ran cleanly after the final code edit:

| Command | Outcome | Exact Count / Output |
| :--- | :--- | :--- |
| `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test wave6_security_test --test subscription_test --test license_test --test first_run_offline_startup_test --no-fail-fast` | **PASSED** (`exit 0`) | `first_run_offline_startup_test`: `5/5`, `license_test`: `36/36`, `subscription_test`: `53/53`, `wave6_security_test`: `3/3` |
| `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test hardening_stress_test` | **PASSED** (`exit 0`) | `13/13` passed |
| `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --no-fail-fast` | **EXIT 1** (pre-existing baseline failures only) | **`1,021` passed (+3), `9` failed (pre-existing only), `0` ignored** across `58` test runs (`53` passing targets, `5` pre-existing failing targets) |
| `npm.cmd run dev:desktop:check` | **PASSED** (`exit 0`) | Preflight passed (`Node v24.19.0`, `cargo 1.98.1`, prod DB protected) |
| `npm.cmd run typecheck --workspaces` | **PASSED** (`exit 0`) | All 5 workspaces passed cleanly (`shared`, `database`, `desktop`, `admin-portal`, `tests`) |
| `npm.cmd test --workspace=@merchant-os/tests` | **PASSED** (`exit 0`) | `24/24` contract tests passed (`1117.15ms`) |
| `npm.cmd run build --workspace=@merchant-os/desktop` | **PASSED** (`exit 0`) | `tsc && vite build` clean (`99` modules transformed in `5.14s`) |
| `node --experimental-strip-types --test apps/desktop/tests/*.test.ts` | **EXIT 1** (pre-existing failure only) | `45/46` passed, `1` pre-existing failure (`apps/desktop/tests/stock-display.test.ts:479` stale CSS regex) |

---

## 8. Full Rust Suite Comparison (Baseline vs. Post-Wave-6)

| Target | Pre-Wave-6 Baseline | Post-Wave-6 Run | Status Classification |
| :--- | :--- | :--- | :--- |
| `wave6_security_test` *(new)* | N/A | `3 pass / 0 fail` | **PASS (New Wave 6 regression suite)** |
| `first_run_offline_startup_test` | `5 pass / 0 fail` | `5 pass / 0 fail` | **PASS (Updated to explicit desktop-admin path)** |
| `subscription_test`, `license_test`, `auth_test`, `auth_session_test`, `device_auth_test`, `staff_permissions_test`, `hardening_stress_test`, + all 45 other passing suites | `100% pass` | `100% pass` | **PASS (Zero regressions)** |
| `lib` (`desktop_lib`) | `29 pass / 2 fail` | `29 pass / 2 fail` | **Pre-existing failure** (legacy V1 26-table assertions at `src/db/mod.rs:323, 367`) |
| `backup_restore_test` | `9 pass / 1 fail` | `9 pass / 1 fail` | **Pre-existing failure** (`test_02` legacy 26-table manifest assertion; all 9 security/rollback/auth tests pass) |
| `business_schema_test` | `13 pass / 1 fail` | `13 pass / 1 fail` | **Pre-existing failure** (`test_all_26_tables_exist` at `:96`) |
| `migration_compatibility_test` | `3 pass / 4 fail` | `3 pass / 4 fail` | **Pre-existing failure** (legacy 26-table / V1 ledger count assertions) |
| `reseller_protection_test` | `20 pass / 1 fail` | `20 pass / 1 fail` | **Pre-existing failure** (`test_10` hardcoded `2026-12-04T00:00:00Z` expiry) |
| **Total** | **`1,018 pass / 9 fail`** *(57 targets)* | **`1,021 pass / 9 fail`** *(58 targets)* | **0 newly introduced failures** |

---

## 9. Compatibility Considerations

- **First-Run Onboarding & V1 Password Login:** V1 `create_initial_admin` and `login` authenticate via Rust's `AuthSession` without creating an `auth_sessions` bearer token row. The desktop IPC wrappers preserve this workflow safely using explicit DB-verified `require_trusted_desktop_admin_context` / `require_trusted_desktop_admin_license_context` ONLY when `session_token` is absent (`""`/`None`), while rejecting unauthenticated, Employee, or invalid-token requests.
- **OTP Sessions:** Updating `App.tsx` handlers (`L1918-2025`) ensures OTP-authenticated desktop admins forward their real cryptographic bearer token from `localStorage` so strict `require_owner_or_admin_session` validates them end-to-end.
- **Database Schema / Migrations / Production Executable:** Zero schema changes, zero migrations, and zero `.exe` rebuilds were performed.

---

## 10. Production Database & Backup Safety Confirmation

- **Production DB:** `C:\Users\adity\AppData\Roaming\com.merchantos.desktop\merchant_os.db` (`794,624` bytes, `LastWriteTime: 2026-12-01 20:12:48`) verified untouched.
- **Dev DB:** `C:\Users\adity\AppData\Roaming\com.merchantos.desktop\dev_merchant_os.db` (`4,096` bytes, `LastWriteTime: 2026-09-20 13:36:18`) verified untouched.
- **Isolation:** Every Wave 6 test used isolated in-memory SQLite or temporary `std::env::temp_dir()` databases cleaned up on completion.
- **Git Safety:** Zero commits, tags, resets, pushes, or reverts executed.

---

## 11. Remaining Risks & Limitations

1. **Windows Unprivileged Symlink Creation in CI/Local User Sessions:** On standard Windows without Developer Mode / `SeCreateSymbolicLinkPrivilege`, `std::os::windows::fs::symlink_file` in `stab_be_02` skips symlink creation (`if sym_res.is_ok()`); symlink rejection logic in `resolve_backup_path`, `validate_backup_file`, and `restore_backup_file` was verified by code inspection and unit assertions, and should also be executed in an environment with symlink privileges enabled.
2. **Pre-Existing Out-of-Scope Issues (`FINAL-STABILITY-REVIEW.md`):**
   - `STAB-BE-04` (stock corrections read IPC endpoints), `STAB-TEST-01` (9 stale V1 26-table / expired-date Rust test failures), `STAB-TEST-02` (`stock-display.test.ts:479`), `STAB-FE-*`, and `STAB-TIME-01` remain outside Wave 6 scope for Wave 7+.
   - Interactive runtime execution against a live compiled Tauri window (`npm.cmd run dev:desktop`) was not run in Wave 6 (Tauri command behavior verified via `*_inner` functions and `tsc && vite build`).

---

## 12. Final Status

- **`STAB-BE-02` (Backup Path Traversal):** **FIXED AND VERIFIED**
- **`STAB-BE-03` (Empty-Token Admin Auto-Elevation):** **FIXED AND VERIFIED**
- **`STAB-BE-01` (Backup Authorization / RBAC):** **FIXED AND VERIFIED**
