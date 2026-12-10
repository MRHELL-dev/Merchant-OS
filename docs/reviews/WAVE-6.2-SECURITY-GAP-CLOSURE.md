# Merchant OS — Wave 6.2 Security Gap Closure Report

**Date:** 2026-12-10  
**Scope:** Closure of remaining follow-up concerns identified in `docs/reviews/WAVE-6.1-SECURITY-VERIFICATION.md` (`STAB-BE-02` restoration TOCTOU, `STAB-BE-03` auth error token leakage, and `STAB-BE-02` Windows symlink runtime verification).  
**Git Baseline Preserved:** Branch `main`, HEAD `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1` (no commits, resets, stashes, or schema changes; production `merchant_os.db` and `dev_merchant_os.db` untouched).

---

## 1. Executive Summary & Overall Verdict

**Wave 6.2 Outcome: CONDITIONAL PASS**

- **TOCTOU Single-Read Backup Restore (`STAB-BE-02`):** **FIXED AND VERIFIED**
- **Authentication Error Token Leakage (`STAB-BE-03`):** **FIXED AND VERIFIED**
- **Windows Symlink Runtime Verification (`STAB-BE-02`):** **PARTIALLY VERIFIED** — NTFS directory junction reparse-point containment (`mklink /J`) is **VERIFIED** at runtime without elevation; `symlink_file` creation remains **NOT VERIFIED** in the current unprivileged shell (`os error 1314`: `SeCreateSymbolicLinkPrivilege` absent and Windows Developer Mode disabled).

---

## 2. Modified Files

| File | Purpose |
| :--- | :--- |
| `apps/desktop/src-tauri/src/backup/mod.rs` | Replaced double-read validate-then-reopen restore flow with single-handle open/metadata-check/read (`open_and_read_backup_once`, Windows `FILE_FLAG_OPEN_REPARSE_POINT`, opened-handle `FILE_ATTRIBUTE_REPARSE_POINT` / `is_symlink()` / `is_file()` verification, `validate_and_extract_backup_content`, and single-read `restore_backup_file_with_post_validation_hook`). |
| `apps/desktop/src-tauri/src/auth_session/service.rs` | Normalized empty/whitespace tokens in `validate_session` and `revoke_session` and stopped passing raw caller `token_or_id` strings into `AuthSessionError::SessionNotFound(...)` (`"unrecognized_session"`). |
| `apps/desktop/src-tauri/src/auth_session/error.rs` | Masked `AuthSessionError::SessionNotFound(_)` formatting to fixed text (`"Authenticated session not found"`). |
| `apps/desktop/src-tauri/src/subscription/error.rs` | Masked `AuthSessionError::SessionNotFound(_)` conversion to static `"Invalid or inactive session"` in `From<AuthSessionError> for SubscriptionError`. |
| `apps/desktop/src-tauri/src/subscription/commands.rs` | Rejected empty/whitespace `input.session_token` upfront in `subscription_evaluate_access_inner` before session validation. |
| `apps/desktop/src-tauri/src/device_auth/error.rs` | Masked `AuthSessionError::SessionNotFound(_)` conversion to static `"Invalid or inactive session"` in `From<AuthSessionError> for DeviceAuthError`. |
| `apps/desktop/src-tauri/tests/wave6_security_test.rs` | Added TOCTOU single-read & corruption/checksum regression test (`stab_be_02_backup_restore_single_read_prevents_toctou_and_rejects_corruption`), auth error token leakage test (`stab_be_03_auth_error_sanitization_prevents_token_leakage`), and explicit Windows `1314` logging + unprivileged NTFS junction containment checks (`stab_be_02_backup_path_traversal_and_containment_enforced`). |
| `docs/reviews/FINAL-STABILITY-REVIEW.md` | Appended Section 16 recording Wave 6.2 gap closure status while preserving Sections 1–15. |

---

## 3. Security Remediation Details

### A. Backup Restoration TOCTOU Remediation (`STAB-BE-02`) — **FIXED AND VERIFIED**

- **Root Cause:** `BackupService::restore_backup_file` previously read `file_path` inside `validate_backup_file(file_path)` (`fs::read_to_string`) and then re-checked `symlink_metadata(file_path)` and performed a second `fs::read_to_string(file_path)` + Base64 decode during restore extraction without verifying SHA-256 over the second read.
- **Remediation (`apps/desktop/src-tauri/src/backup/mod.rs`):**
  1. Added `open_backup_file_no_follow` using Windows `OpenOptionsExt::custom_flags(0x0020_0000)` (`FILE_FLAG_OPEN_REPARSE_POINT`) so NTFS symlinks/junctions are opened as reparse points rather than dereferenced.
  2. Added `metadata_is_disallowed_backup_target` rejecting `is_symlink()`, Windows `FILE_ATTRIBUTE_REPARSE_POINT` (`0x0400`), and non-regular files (`!meta.is_file()`), invoked both on `fs::symlink_metadata` and on the opened `File` handle's `file.metadata()` before reading bytes.
  3. Added `open_and_read_backup_once(path)` to read the JSON backup package exactly once from the verified handle.
  4. Extracted `validate_and_extract_backup_content(content)` returning `(BackupValidationReport, Option<Vec<u8>>)` containing the exact Base64-decoded SQLite bytes that passed SHA-256 verification and sandbox SQLite `PRAGMA integrity_check` / `PRAGMA foreign_key_check` / table & active-admin invariants.
  5. Updated `restore_backup_file` (via `restore_backup_file_with_post_validation_hook`) to write those already-validated `raw_bytes` directly to the temporary restore candidate file with **zero** second path open or disk re-read.
- **Verification (`wave6_security_test::stab_be_02_backup_restore_single_read_prevents_toctou_and_rejects_corruption`):** Proved corrupted JSON and tampered SHA-256 packages are rejected cleanly, and overwriting the backup file on disk inside `after_validation_hook` immediately after validation passes still restores `"ValidatedBaselineStore"` from the exact pre-validated snapshot bytes rather than re-reading unvalidated bytes from disk.
- **Documented Limitation:** `open_backup_file_no_follow` uses `FILE_FLAG_OPEN_REPARSE_POINT` under `#[cfg(windows)]`; non-Windows builds fall back to `symlink_metadata` + handle `metadata()` without `libc::O_NOFOLLOW` (not a runtime blocker on this Windows desktop codebase, documented transparently). Note also that before reaching `BackupService::restore_backup_file`, Tauri command wrappers in `commands.rs` still resolve single-basename `file_name` through `BackupService::resolve_backup_path(&backup_dir, &input.file_name)` first.

### B. Authentication Error Propagation & Token Leakage (`STAB-BE-03`) — **FIXED AND VERIFIED**

- **Root Cause:** `AuthSessionService::validate_session` and `AuthSessionService::revoke_session` constructed `AuthSessionError::SessionNotFound(token_or_id.to_string())`, which formatted caller-supplied bearer tokens directly in `AuthSessionError`, `SubscriptionError` (returned via `?` in `subscription_evaluate_access_inner`), and `DeviceAuthError`. Additionally, `subscription_evaluate_access_inner` did not short-circuit empty/whitespace tokens prior to DB lookup.
- **Remediation:**
  1. Trimmed empty/whitespace tokens cleanly and replaced `token_or_id.to_string()` with static `"unrecognized_session"` inside `AuthSessionService::validate_session` and `AuthSessionService::revoke_session`.
  2. Masked `AuthSessionError::SessionNotFound(_)` Display formatting and `From<AuthSessionError>` mappings in `subscription/error.rs` and `device_auth/error.rs` so raw session/token text cannot appear even if constructed elsewhere.
  3. Added upfront empty/whitespace rejection in `subscription_evaluate_access_inner` (`"Authenticated session token is required"`).
- **Verification (`wave6_security_test::stab_be_03_auth_error_sanitization_prevents_token_leakage`):** Verified `validate_session`, `revoke_session`, `subscription_evaluate_access_inner`, `DeviceAuthError::from(...)`, and `auth_audit_logs` never reflect empty, whitespace, forged bearer (`tok_...`), raw session IDs, or revoked session tokens. Confirmed `auth_session_test` (`21/21`), `device_auth_test` (`35/35`), and `subscription_test` (`53/53`) continue passing cleanly.

### C. Windows Symlink & NTFS Reparse-Point Verification (`STAB-BE-02`) — **PARTIALLY VERIFIED**

- **Host Privilege Inspection (`whoami /priv` + Registry `AppModelUnlock`):** `SeCreateSymbolicLinkPrivilege` is **not present** in the current user token and `AllowDevelopmentWithoutDevLicense` (Developer Mode) is **not enabled**.
- **Runtime Test Results (`cargo test --test wave6_security_test -- --nocapture`):**
  - `std::os::windows::fs::symlink_file` returned `os error 1314`, emitting explicit trace:  
    `[NOT_VERIFIED_OS_PRIVILEGE_1314] Windows symlink_file requires SeCreateSymbolicLinkPrivilege or Developer Mode (os error 1314); unprivileged NTFS reparse junction check runs next.`
  - Unprivileged NTFS directory junction fixture (`cmd /C mklink /J` pointing `backup_dir/junction_escape` -> outside directory) succeeded without elevation and was **rejected across all paths** (`resolve_backup_path`, nested `junction_escape/escaped.mosbackup`, `validate_backup_file`, `restore_backup_file`, `validate_backup_inner`, and `restore_backup_inner`), emitting:  
    `[VERIFIED_WINDOWS_REPARSE_JUNCTION] NTFS directory junction reparse point rejected across resolve/validate/restore paths.`
- **Status Classification:** `PARTIALLY VERIFIED` — NTFS directory junction reparse-point blocking is runtime-verified; Windows file-level `symlink_file` blocking relies on `FILE_FLAG_OPEN_REPARSE_POINT` + `is_symlink()` + `FILE_ATTRIBUTE_REPARSE_POINT` (`0x0400`) + canonical path containment checks and remains **NOT VERIFIED at runtime** on unprivileged Windows hosts without Developer Mode or `SeCreateSymbolicLinkPrivilege`.

---

## 4. Verification Results

| Check Command | Outcome | Notes |
| :--- | :--- | :--- |
| `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test wave6_security_test --test hardening_stress_test` | **PASSED** (`4/4` Wave 6 after Phase 1 + `13/13` hardening) | Verified TOCTOU single-read + corrupted/checksum rejection. |
| `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test wave6_security_test --test subscription_test --test auth_session_test --test device_auth_test` | **PASSED** (`5/5` Wave 6, `53/53` subscription, `21/21` auth_session, `35/35` device_auth) | Verified auth error token sanitization and session semantics. |
| `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test wave6_security_test -- --nocapture` | **PASSED** (`5/5`) | Confirmed `[VERIFIED_WINDOWS_REPARSE_JUNCTION]` and honest `[NOT_VERIFIED_OS_PRIVILEGE_1314]` reporting. |
| `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --no-fail-fast` | **`1,023 passed`, `9 failed`, `0 ignored`** (`0` new failures) | Up from Wave 6's `1,021 passed` due to 2 new Wave 6.2 tests. Only the 5 pre-existing failing targets failed: `--lib` (`db::tests::test_sqlite_migration_idempotency`, `test_sqlite_v1_migration_execution_all_tables`), `backup_restore_test` (`test_02_manual_backup_creation_and_integrity`), `business_schema_test` (`test_all_26_tables_exist`), `migration_compatibility_test` (`4` V1 table count assertions), and `reseller_protection_test` (`test_10_minor_backward_clock_adjustment_cannot_extend_expiration`). |
| Database Preservation Check | **VERIFIED** | `C:\Users\adity\AppData\Roaming\com.merchantos.desktop\merchant_os.db` (`794,624` bytes, `12/1/2026 8:12:48 PM`) and `dev_merchant_os.db` (`4,096` bytes, `9/20/2026 1:36:18 PM`) untouched. |
