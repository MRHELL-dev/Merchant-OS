# Merchant OS — Wave 6.1 Independent Read-Only Security Verification

**Audit Date:** 2026-12-10
**Auditor Scope:** Read-Only Independent Verification of Wave 6 Security Remediations (`STAB-BE-02`, `STAB-BE-03`, `STAB-BE-01`)
**Reference Documents:** `docs/reviews/FINAL-STABILITY-REVIEW.md`, `docs/reviews/WAVE-6-SECURITY-REMEDIATION.md`
**Code Modifications Performed:** **None (strictly read-only; only this verification report was created)**

---

## 1. Executive Verdict

**Final Verdict: CONDITIONAL PASS — No confirmed bypass, but important verification gaps remain.**

**Reasoning:**
Independent source tracing across the latest backend Rust modules, Tauri IPC command registrations, frontend `App.tsx` call sites, and Wave 6 regression tests found **no confirmed authorization or path-traversal bypass** in the three remediated findings (`STAB-BE-02`, `STAB-BE-03`, `STAB-BE-01`). All core inner validators (`resolve_backup_path`, `require_owner_or_admin_session`, `require_backup_permission`, `BackupService::create_backup`, `BackupService::trigger_auto_backup`) enforce strict containment, token rejection, and RBAC prior to state mutation or file access.

However, **an unconditional `PASS` cannot be issued** because:
1. **Runtime Symlink Test Skipped (`STAB-BE-02`):** In `apps/desktop/src-tauri/tests/wave6_security_test.rs:205`, symlink creation requires Windows elevation/`SeCreateSymbolicLinkPrivilege` and silently skips (`if sym_res.is_ok()`) in standard user runs, leaving runtime OS symlink-rejection behavior unexecuted on this host.
2. **Outer Tauri Wrapper Dispatch & Live IPC Harness Not Executed (`STAB-BE-01`, `STAB-BE-03`):** Existing tests exercise `*_inner` functions and `require_trusted_desktop_admin_*` directly, whereas the outer `#[tauri::command]` `State<AuthSession>` wrappers (including `if session_token.is_empty()` routing in `subscription/commands.rs` and `license/commands.rs`) are verified only by Rust compilation and code inspection.
3. **Residual Architectural / Hygiene Observations (Non-Bypass):** A path-based double-read / TOCTOU window remains in `BackupService::restore_backup_file` between `validate_backup_file` and step 3 `fs::read_to_string`, and pre-existing `subscription_evaluate_access_inner` still propagates `AuthSessionError::SessionNotFound(id)` via `From<AuthSessionError>`.

### Per-Finding Audit Status

| Finding ID | Security Domain | Verification Status | Summary |
| :--- | :--- | :--- | :--- |
| **STAB-BE-02** | Backup Path Traversal | **PARTIALLY VERIFIED** | Path sanitization, traversal/drive/UNC/nested rejection, error path non-disclosure, and canonical containment verified by code + runtime test; runtime symlink test skipped without Windows symlink privilege and path-based TOCTOU double-read noted. |
| **STAB-BE-03** | Empty-Token Admin Auto-Elevation | **VERIFIED SECURE** *(with outer wrapper gap noted)* | `require_owner_or_admin_session` strictly rejects empty, missing, whitespace, forged, revoked, expired, employee, and cross-account tokens; `require_trusted_desktop_admin_*` is non-IPC and strictly requires verified DB `'ADMIN'` in `AuthSession`. |
| **STAB-BE-01** | Backup Authorization / RBAC | **VERIFIED SECURE** | All 6 backup IPC operations enforce session + `PermissionKey::BackupRestore` or `is_admin()` before disk access; service-level `"AUTO"` bypass closed; `run_scheduled_auto_backup` is strictly internal and absent from `tauri::generate_handler!`. |

---

## 2. Actual Git State Observed

- **Branch:** `main`
- **HEAD:** `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1`
- **Tracked Modified Files (`M`):** `apps/desktop/src-tauri/src/auth/error.rs`, `auth/service.rs`, `backup/mod.rs` (`+209/-33` across Wave 6), `commands.rs` (`+128/-53` across Wave 6), `db/migration.rs`, `db/mod.rs`, `engine/transaction.rs`, `lib.rs`, `apps/desktop/src/App.tsx` (`+5/-5`), and 7 Rust integration test files.
- **Relevant Untracked Files (`??`):** `apps/desktop/src-tauri/src/subscription/`, `apps/desktop/src-tauri/src/license/`, `apps/desktop/src-tauri/src/auth_session/`, `apps/desktop/src-tauri/tests/first_run_offline_startup_test.rs`, `apps/desktop/src-tauri/tests/wave6_security_test.rs`, `docs/reviews/`.
- **Git Preservation:** No commits, resets, stashes, or working-tree modifications were performed.

---

## 3. Source Files Inspected

- `apps/desktop/src-tauri/src/backup/mod.rs` (`L218-1043`)
- `apps/desktop/src-tauri/src/commands.rs` (`L1-55, L7217-7375, L7652-7767`)
- `apps/desktop/src-tauri/src/subscription/commands.rs` (`L60-506`)
- `apps/desktop/src-tauri/src/subscription/error.rs` (`L1-108`)
- `apps/desktop/src-tauri/src/license/commands.rs` (`L15-438`)
- `apps/desktop/src-tauri/src/auth_session/commands.rs` (`L60-175`)
- `apps/desktop/src-tauri/src/auth/authorization.rs` (`L1-139`)
- `apps/desktop/src-tauri/src/lib.rs` (`L260-420`)
- `apps/desktop/src/App.tsx` (`L1165-1215, L1315-1435, L1495-1670, L1855-2050`)
- `apps/desktop/src-tauri/tests/wave6_security_test.rs` (`L1-906`)
- `apps/desktop/src-tauri/tests/first_run_offline_startup_test.rs` (`L1-490`)

---

## 4. STAB-BE-02 Findings (Backup Path Security)

Both `validate_backup_inner` (`commands.rs:7294-7305`) and `restore_backup_inner` (`commands.rs:7307-7321`) share `BackupService::resolve_backup_path(&backup_dir, &input.file_name)` (`backup/mod.rs:411-497`).

### Attack Scenario Matrix

| Attack Scenario | Code Path Inspected | Protection Found | Verification Status |
| :--- | :--- | :--- | :--- |
| `../` / `..\` directory traversal | `backup/mod.rs:418-440` | Rejected via `contains("..")`, `== ".."`, slash/backslash checks, and `Component::Normal` single-component check. | **VERIFIED** (Runtime test `wave6_security_test.rs:151-152,162`) |
| Absolute paths (`/etc/passwd`, `C:\Windows\win.ini`, `temp_dir/...`) | `backup/mod.rs:418-440, 479-485` | Blocked by `/`, `\`, `:` rejection + `Component::Normal` + canonical `parent() == Some(canon_dir)`. | **VERIFIED** (Runtime test `wave6_security_test.rs:156-158`) |
| Windows drive-relative (`C:outside.mosbackup`) & UNC (`\\host\share\...`) | `backup/mod.rs:418-440` | Blocked by `contains(':')`, `contains('\\')`, `contains('/')`, and `Component::Prefix`/`RootDir` exclusion. | **VERIFIED** (Runtime test `wave6_security_test.rs:159-161`) |
| Nested subdirectories (`sub/file.mosbackup`, `sub\file.mosbackup`) | `backup/mod.rs:419-440` | Blocked by separator checks and single-component `(Some(Component::Normal(_)), None)` enforcement. | **VERIFIED** (Runtime test `wave6_security_test.rs:153-155`) |
| Empty, whitespace-only, leading/trailing padded names, `.` | `backup/mod.rs:412-429` | Blocked by `file_name.is_empty() \|\| file_name != file_name.trim()` and `file_name == "."`. | **VERIFIED** (Runtime test `wave6_security_test.rs:146-149`) |
| Symlinks / targets outside `backup_dir` | `backup/mod.rs:442-495, 503-514, 729-740` | Rejects `dir_meta.file_type().is_symlink()`, `target_meta.file_type().is_symlink()`, non-matching `canonicalize` parent, and `final_meta.file_type().is_symlink()`. | **PARTIALLY VERIFIED** (Verified by code inspection; runtime test `wave6_security_test.rs:205` skips on unprivileged Windows without symlink permission) |
| Non-regular filesystem objects (directories, pipes, devices) | `backup/mod.rs:469-473, 510-514, 736-740` | Enforces `!meta.is_file()` rejection in `resolve_backup_path`, `validate_backup_file`, and `restore_backup_file`. | **PARTIALLY VERIFIED** (Verified by code inspection; not explicitly triggered with a directory/FIFO test payload) |
| Absolute path disclosure in error messages | `backup/mod.rs:413-538, 729-804` | All missing/access/invalid errors return static generic strings (`"Selected backup file does not exist."`, `"Backup file does not exist."`, `"Failed to read backup file."`). | **VERIFIED** (Runtime test assertions `wave6_security_test.rs:175-195`) |
| TOCTOU between validation & file access | `backup/mod.rs:456-496, 536, 769, 794-804` | Re-checks `symlink_metadata` before reading JSON in `restore_backup_file` (`L794`), and SQLite snapshot bytes undergo `db.restore_from_snapshot_file` integrity/FK checks before switch. However, files are opened twice by path (`validate_backup_file` `L536` and `restore_backup_file` `L802`) rather than via one held `File` handle, and step 3 (`L802-810`) does not re-verify the SHA-256 checksum verified in step 2 (`L769`). | **PARTIALLY VERIFIED** (Remaining local-race TOCTOU hardening opportunity if an attacker already has local write access to `backup_dir`) |

---

## 5. STAB-BE-03 Findings (Authentication & Admin Privilege)

Inspected `subscription/commands.rs`, `license/commands.rs`, `auth_session/commands.rs`, `App.tsx`, and `lib.rs`:

1. **Strict Bearer Token Validation (`require_owner_or_admin_session`):**
   - `subscription/commands.rs:67-107` and `license/commands.rs:20-58` trim input tokens and **unconditionally reject** `None`, `""`, and whitespace-only strings (`SubscriptionUnauthorized` / `LicenseUnauthorized`).
   - All fallback queries to `merchant_accounts LIMIT 1` and `users WHERE role = 'ADMIN' LIMIT 1` inside `require_owner_or_admin_session` have been completely removed.
   - `auth_service.validate_session(conn, token)` validates hash/ID, `REVOKED`/`EXPIRED` status, `expires_at`, `merchant_accounts.status`, `subscriptions` status/expiry, `devices` revocation, `business_users` status, and `users.is_active`.
   - Role is restricted to `OWNER` or `ADMIN`; employees (`UNAUTHORIZED_ROLE`) and cross-account callers (`MerchantAccountMismatch`) are rejected.
   - `AuthSessionError::SessionNotFound(_)` is mapped cleanly without echoing submitted tokens in both `subscription/commands.rs:81-84` and `license/commands.rs:39`. *(Note: sibling pre-existing `subscription_evaluate_access_inner` at `subscription/commands.rs:311` still uses `?` via `From<AuthSessionError>` at `subscription/error.rs:88`, which formats `Session not found: {id}`.)*
2. **Frontend Call Sites (`App.tsx`):**
   - `App.tsx:1320` (`handleOnboardingActivatePlan`) and updated `App.tsx:1918, 1938, 1960, 1998, 2021` (`handleActivatePlan`, `handleStartTrial`, `handleCancelSubscription`, `handleImportLicense`, `handleActivateThisDevice`) read `localStorage.getItem("merchant_session_token") || ""`.
   - When logged in via OTP (`auth_verify_otp`), `App.tsx:1653` stores `ctx.sessionToken` and passes it to backend; `subscription/commands.rs` and `license/commands.rs` detect `!token.is_empty()` and route exclusively to `*_inner` -> `require_owner_or_admin_session`.
   - When logged in via V1 username/password (`login` / `create_initial_admin`), `localStorage` has no OTP bearer token (`""`), so Tauri IPC receives `""` / `None` and routes via `require_trusted_desktop_admin_*`.

---

## 6. STAB-BE-01 Findings (Backup RBAC)

| Operation | Authentication | Authorization | Bypass Identified | Result |
| :--- | :--- | :--- | :--- | :--- |
| **`get_backup_status_inner`** (`commands.rs:7235`) | `session.get_identity()?` | `PermissionKey::BackupRestore` via `AuthorizationService::authorize` | None | **VERIFIED SECURE** |
| **`toggle_auto_backup_inner`** (`commands.rs:7248`) | `session.get_identity()?` | Strictly Admin-only (`!identity.is_admin()`) | None | **VERIFIED SECURE** |
| **`create_manual_backup_inner`** (`commands.rs:7262`) | `session.get_identity()?` | `PermissionKey::BackupRestore` at BOTH `commands.rs:7267` and `BackupService::create_backup` (`backup/mod.rs:246`) | None | **VERIFIED SECURE** |
| **`trigger_auto_backup_inner`** (`commands.rs:7279`) | `session.get_identity()?` | Strictly Admin-only at IPC (`!identity.is_admin()` at `commands.rs:7285`); service layer enforces `PermissionKey::BackupRestore` (`backup/mod.rs:992`) | None (IPC is stricter than or equal to service) | **VERIFIED SECURE** |
| **`validate_backup_inner`** (`commands.rs:7294`) | `session.get_identity()?` | `PermissionKey::BackupRestore` enforced **before** `resolve_backup_path` (`commands.rs:7299-7301`) | None (Employee without `BACKUP_RESTORE` cannot probe file existence) | **VERIFIED SECURE** |
| **`restore_backup_inner`** (`commands.rs:7307`) | `session.get_identity()?` | Strictly Admin-only at BOTH `commands.rs:7313` and `BackupService::restore_backup_file` (`backup/mod.rs:723`), checked **before** `resolve_backup_path` | None (Employees even with `BACKUP_RESTORE` cannot overwrite active DB) | **VERIFIED SECURE** |
| **`BackupService::create_backup`** (`backup/mod.rs:238`) | Caller passes `&AuthenticatedIdentity` | Enforces `PermissionKey::BackupRestore` unconditionally for ALL `backup_type` values (`"MANUAL"` and `"AUTO"`) | None (`create_backup_internal` at `L258` is private `fn`) | **VERIFIED SECURE** |
| **`BackupService::run_scheduled_auto_backup`** (`backup/mod.rs:1006`) | None (internal scheduler only) | Checks `settings.auto_backup_enabled && internet_available`; not registered in `lib.rs` IPC | None (Zero IPC callers found across `src-tauri/src`) | **VERIFIED SECURE** |

*(Note: `BackupService::update_auto_backup_setting` at `backup/mod.rs:218` remains an unauthenticated service helper; grep confirmed its sole production caller is Admin-gated `commands::toggle_auto_backup_inner` at `commands.rs:7258`.)*

---

## 7. Trusted Scheduled-Backup Analysis

- `BackupService::run_scheduled_auto_backup` (`backup/mod.rs:1006-1012`) delegates to private `run_auto_backup_inner(db, None, internet_available, target_dir)` and private `create_backup_internal(db, None, "AUTO", ...)`.
- Grep across `apps/desktop/src-tauri/src` and `apps/desktop/src-tauri/src/lib.rs` confirms **zero** Tauri IPC registration and **zero** user-controlled IPC routes to `run_scheduled_auto_backup` or `create_backup_internal`.
- Because `actor_user_id` is `None` and `backup_type` is `"AUTO"`, it updates `backup_last_auto_run_at`, applies 7-backup retention (`apply_auto_retention`), and does not attribute actions to an employee identity.

---

## 8. Trusted Desktop-Admin Helper Analysis

Inspected `require_trusted_desktop_admin_context` (`subscription/commands.rs:113-186`), `subscription_*_desktop_inner` (`L345-417`), and `require_trusted_desktop_admin_license_context` (`license/commands.rs:63-112`):

1. **Are they exposed through Tauri IPC registration?**
   - **No.** Neither `require_trusted_desktop_admin_*` nor `subscription_*_desktop_inner` appears in `lib.rs:260-420` `tauri::generate_handler!`. Only the Tauri `subscription_*` and `license_*` commands invoke them, and ONLY when the IPC runtime injects `session: tauri::State<AuthSession>`.
2. **Do they trust any frontend claim or `localStorage` value?**
   - **No.** Authentication derives strictly from server-side `session.get_identity()` (`commands::AuthSession` Mutex, set solely by `create_initial_admin`, `login`, `auth_verify_otp`, or `auth_validate_session`), followed immediately by a live SQLite query (`SELECT role, is_active FROM users WHERE id = ?1`) verifying `role == "ADMIN"` and `is_active == 1`.
   - `auth_revoke_session` (`auth_session/commands.rs:165`) and `logout` (`commands.rs:7765`) clear `AuthSession` immediately.
3. **Can whitespace-only tokens trigger this branch?**
   - **No.** `subscription/commands.rs:427` checks `if input.session_token.is_empty()` and `license/commands.rs:341` checks `if matches!(input.session_token.as_deref(), None | Some(""))`. Any whitespace token (`"   "`) falls into the strict `*_inner` -> `require_owner_or_admin_session` path and is rejected.
4. **Remaining architectural nuance (Non-Bypass):**
   - If an OTP session expires by wall-clock without `auth_revoke_session` and a hypothetical malicious webview caller clears `localStorage` to send `""`, `require_trusted_desktop_admin_*` checks `users.role/is_active` rather than `auth_sessions.expires_at` (since V1 password admins have no `auth_sessions` row). This does not allow escalation by unauthenticated or employee users, because `AuthSession` is only populated after prior verified admin authentication.
   - When `business_users` lacks a row for the admin user, both helpers resolve `SELECT id FROM merchant_accounts WHERE status = 'ACTIVE' LIMIT 1` (single-account desktop assumption; `target_account_id` mismatch check still applies in `require_trusted_desktop_admin_context:179-183`).

---

## 9. Test-Quality Assessment

Inspected `apps/desktop/src-tauri/tests/wave6_security_test.rs` (`L1-906`), `first_run_offline_startup_test.rs` (`L1-490`), `subscription_test.rs`, `license_test.rs`, and `backup_restore_test.rs`:

| Coverage Area | How Tested | Assessment |
| :--- | :--- | :--- |
| Traversal, separators, drive/UNC, nested, padding, missing, error path non-leakage | Directly invokes `validate_backup_inner` and `restore_backup_inner` against real temp DB + copied external files outside `backup_dir` (`wave6_security_test.rs:97-196`). | **High quality (direct IPC-inner negative & positive testing)** |
| Symlink escape | Guarded by `if sym_res.is_ok()` (`wave6_security_test.rs:205`). On standard unprivileged Windows, `symlink_file` returns privilege error, so the assertion block **skips at runtime**. | **Skipped under unprivileged Windows** |
| Empty, missing, whitespace, invalid, expired, revoked, employee, mismatch, no-active-session | Directly invokes `require_owner_or_admin_session` plus `subscription_*_inner` and `license_*_inner` (`wave6_security_test.rs:413-650`). | **High quality (direct helper + inner IPC command coverage)** |
| Trusted desktop admin helpers | Directly exercises `require_trusted_desktop_admin_context` and `require_trusted_desktop_admin_license_context` (`L651-677`) and `subscription_*_desktop_inner` (`first_run_offline_startup_test.rs:175, 323, 402, 474`). | **High quality on helpers**, though outer `#[tauri::command]` `State<AuthSession>` dispatch (`subscription/commands.rs:420-493`, `license/commands.rs:333-424`) is verified piecewise + by compilation rather than live Tauri `AppHandle` invocation. |
| Backup RBAC & trusted scheduler | Exercises unauthenticated `AuthSession`, unauthorized Employee, `BACKUP_RESTORE`-permitted Employee, Admin, direct `"AUTO"` `BackupService` rejection, and `run_scheduled_auto_backup` (`wave6_security_test.rs:682-906`). | **High quality (full matrix + negative disk-mutation assertion)** |

---

## 10. Remaining Attack Surfaces & Verification Limitations

1. **Unprivileged Windows Symlink Test Execution:** Symlink rejection (`STAB-BE-02`) is confirmed in source code (`backup/mod.rs:445, 464, 490, 505, 736`) but must be executed in CI/Developer Mode (`SeCreateSymbolicLinkPrivilege`) to achieve runtime proof.
2. **Path-Based Double-Read TOCTOU in `restore_backup_file` (`STAB-BE-02`):** Step 2 (`validate_backup_file`) and step 3 (`fs::read_to_string` at `backup/mod.rs:802`) open `file_path` twice without re-verifying SHA-256 on the second read (low local risk since attacker needs write access to `backup_dir`, and SQLite snapshot validation still runs).
3. **Live Tauri `State<AuthSession>` Command Dispatch:** Outer `#[tauri::command]` wrappers and `App.tsx` runtime `invoke()` serialization were verified statically and via compilation + Vite build, not via interactive Tauri WebView E2E.
4. **Pre-Existing Out-of-Scope Items:** `subscription_evaluate_access_inner` raw token formatting (`subscription/error.rs:88`), `App.tsx:1864, 1885` `devicePairingService` empty `sessionToken` (`device_auth` outside Wave 6), `STAB-BE-04` (`commands.rs:6856-6895`), and legacy failing test assertions (`FINAL-STABILITY-REVIEW.md`) remain outside Wave 6 scope.

---

## 11. Exact Evidence References

- Path validation & symlink/error sanitization: [backup/mod.rs](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/backup/mod.rs#L395-L538), [L717-L805](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/backup/mod.rs#L717-L805)
- Service RBAC & isolated internal scheduler: [backup/mod.rs](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/backup/mod.rs#L238-L264), [L985-L1043](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/backup/mod.rs#L985-L1043)
- Backup IPC command RBAC & path resolution: [commands.rs](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/commands.rs#L7217-L7355)
- Subscription & License strict session validation + desktop helpers: [subscription/commands.rs](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/subscription/commands.rs#L67-L186), [L345-L493](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/subscription/commands.rs#L345-L493); [license/commands.rs](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/license/commands.rs#L20-L112), [L333-L424](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/license/commands.rs#L333-L424)
- Frontend token forwarding: [App.tsx](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src/App.tsx#L1915-L2035)
- Regression suites: [wave6_security_test.rs](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/wave6_security_test.rs#L96-L906), [first_run_offline_startup_test.rs](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/first_run_offline_startup_test.rs#L172-L476)
