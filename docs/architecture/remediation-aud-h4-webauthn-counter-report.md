# Merchant OS — AUD-H4 Remediation Report: WebAuthn Authenticator Counter & Clone-Detection Enforcement

**Document ID:** `REMEDIATION-AUD-H4-WEBAUTHN-COUNTER-01`  
**Audit Finding Addressed:** `AUD-H4` (High — Phase C2.1.2 Post-Implementation Security Audit)  
**Active Git Branch / Baseline:** `main` (`HEAD` `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1`) | Frozen Release Tag `v0.1.0` (`e247206cfbd306db1614848388d47b7140509bc4`)  
**Status:** **`REMEDIATED & VERIFIED`**  
**Scope Boundary:** Strictly limited to `AUD-H4` (`AUD-H1` and `AUD-H3` already remediated; `AUD-H2`, `AUD-M1`–`AUD-M5`, and `AUD-L1`–`AUD-L2` intentionally untouched).

---

## 1. Original Vulnerability (`AUD-H4`)

In [`apps/desktop/src-tauri/src/control_center/webauthn.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/webauthn.rs) inside `verify_authenticator_data`, the WebAuthn signature counter check was written as:

```rust
if sign_count > 0 && sign_count <= previous_sign_count {
    return Err(...);
}
```

Because the condition guarded the check with `sign_count > 0`, a cloned authenticator or attacker submitting `sign_count == 0` against a passkey with a previously positive stored counter (`previous_sign_count > 0`, e.g. `5` or `10`):
1. **Bypassed clone detection completely** (`0 > 0` evaluated to `false`).
2. **Reset the stored SQLite counter back to `0`**, because `ControlCenterRepository::update_passkey_sign_count` executed an unconditional `UPDATE platform_admin_passkeys SET sign_count = ?1, last_used_at = ?2 WHERE id = ?3`.

Additionally, because `update_passkey_sign_count` performed an unconditional write without checking the stored `sign_count` or affected row count, concurrent assertions racing on the same passkey could overwrite a higher committed counter with a lower value or allow two concurrent equal-counter assertions to both authenticate.

---

## 2. Root Cause

1. **Incomplete W3C WebAuthn Level 2 §7.2 Step 21 logic in `verify_authenticator_data`:** The check only inspected `sign_count > 0` rather than `(sign_count > 0 || previous_sign_count > 0)`. Per W3C WebAuthn Level 2 §7.2 Step 21, only the `(stored == 0, incoming == 0)` case is exempted for authenticators that do not implement signature counters; if *either* the stored counter or the incoming counter is nonzero, the incoming counter must be strictly greater than the stored counter.
2. **Unconditional SQLite counter update in `repository.rs` / unchecked persistence in `service.rs`:** `ControlCenterRepository::update_passkey_sign_count` unconditionally assigned `sign_count = ?1` and returned `Result<(), ControlCenterError>`, leaving the persistence layer without atomic monotonicity guards against concurrent counter advances or regressions.

---

## 3. Files Inspected

- [`apps/desktop/src-tauri/src/control_center/webauthn.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/webauthn.rs)
- [`apps/desktop/src-tauri/src/control_center/repository.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs)
- [`apps/desktop/src-tauri/src/control_center/service.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs)
- [`apps/desktop/src-tauri/src/control_center/models.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/models.rs)
- [`apps/desktop/src-tauri/tests/control_center_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs)
- [`apps/desktop/src-tauri/tests/cloud_security_audit_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_security_audit_test.rs)

---

## 4. Files Modified

### Modified Production Files
- [`apps/desktop/src-tauri/src/control_center/webauthn.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/webauthn.rs#L394-L403): Updated `verify_authenticator_data` to enforce W3C WebAuthn Level 2 §7.2 Step 21 via `if (sign_count > 0 || previous_sign_count > 0) && sign_count <= previous_sign_count`.
- [`apps/desktop/src-tauri/src/control_center/repository.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L465-L495): Hardened `ControlCenterRepository::update_passkey_sign_count` to execute conditional atomic SQL updates and return `Result<bool, ControlCenterError>` (`Ok(affected == 1)`).
- [`apps/desktop/src-tauri/src/control_center/service.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1637-L1661): Updated `ControlCenterService::verify_webauthn_login` (the sole caller of `update_passkey_sign_count`) to inspect the returned boolean; when `!counter_updated`, it records an `ADMIN_PASSKEY_CLONE_DETECTED` audit entry, calls `record_auth_failure`, and returns `Err(ControlCenterError::Unauthorized(...))` without issuing any admin session.

### Modified Test Files
- [`apps/desktop/src-tauri/tests/control_center_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs#L6643-L7120): Added 3 focused AUD-H4 tests covering the full W3C §7.2 Step 21 truth table, end-to-end persistence/audit/MFA/RP-origin enforcement, direct repository atomic SQL monotonicity, and real multi-threaded SQLite WAL concurrency races.

### Created Documentation
- [`docs/architecture/remediation-aud-h4-webauthn-counter-report.md`](file:///c:/Users/adity/Merchant%20OS/docs/architecture/remediation-aud-h4-webauthn-counter-report.md): This report.

No database migrations were needed or modified.

---

## 5. Corrected Counter Semantics (W3C WebAuthn Level 2 §7.2 Step 21)

In [`webauthn.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/webauthn.rs#L398-L403):

```rust
if (sign_count > 0 || previous_sign_count > 0) && sign_count <= previous_sign_count {
    return Err(format!(
        "Possible cloned authenticator detected: sign_count {} <= previous {}",
        sign_count, previous_sign_count
    ));
}
```

### Complete Truth Table

| Stored (`previous_sign_count`) | Incoming (`sign_count`) | `(incoming > 0 \|\| stored > 0)` | `incoming <= stored` | Result | Persisted Counter | Rationale |
|---:|---:|:---:|:---:|:---:|---:|---|
| `0` | `0` | `false` | `true` | **ACCEPT** | `0` (`last_used_at` updated) | Legitimate authenticator without counter support |
| `0` | `1` | `true` | `false` | **ACCEPT** | `1` | Initial advance from `0` to positive counter |
| `1` | `2` | `true` | `false` | **ACCEPT** | `2` | Strictly monotonic positive increment |
| `2` | `1` | `true` | `true` | **REJECT** | Unchanged (`2`) | Counter regression (clone/replay suspected) |
| `5` | `0` | `true` | `true` | **REJECT** | Unchanged (`5`) | Zero-counter reset bypass blocked (**AUD-H4**) |
| `5` | `5` | `true` | `true` | **REJECT** | Unchanged (`5`) | Equal nonzero counter (clone/replay suspected) |
| `u32::MAX` | `0` | `true` | `true` | **REJECT** | Unchanged (`u32::MAX`) | Zero-counter reset blocked at boundary |
| `u32::MAX` | `u32::MAX` | `true` | `true` | **REJECT** | Unchanged (`u32::MAX`) | Equal nonzero counter blocked at boundary |

---

## 6. Persistence and Concurrency Protections

### Atomic Monotonic SQLite Updates ([`repository.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L472-L495))

`ControlCenterRepository::update_passkey_sign_count` enforces counter monotonicity atomically at the SQLite row-update layer:

- **When `sign_count == 0`:**
  ```sql
  UPDATE platform_admin_passkeys
  SET last_used_at = ?1
  WHERE id = ?2 AND sign_count = 0
  ```
  Guarantees a zero-counter assertion can only update `last_used_at` while the persisted counter is still `0`, and can **never** overwrite a positive stored counter back to `0`.
- **When `sign_count > 0`:**
  ```sql
  UPDATE platform_admin_passkeys
  SET sign_count = ?1, last_used_at = ?2
  WHERE id = ?3 AND sign_count < ?1
  ```
  Guarantees strict monotonic advancement under concurrent SQLite writers: if another assertion concurrently advances `sign_count` to an equal or higher value, the conditional `WHERE sign_count < ?1` updates `0` rows and returns `Ok(false)`.

### Fail-Closed Service Handling ([`service.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1637-L1661))

In `ControlCenterService::verify_webauthn_login`:
- Counter persistence occurs **before** `issue_admin_session`.
- If `update_passkey_sign_count` returns `Ok(false)`, authentication fails closed with `ControlCenterError::Unauthorized`, records `ADMIN_PASSKEY_CLONE_DETECTED` in `cloud_audit_logs`, increments authentication failure rate-limiting, and issues **no** session.

---

## 7. Tests Added

Added 3 tests in [`apps/desktop/src-tauri/tests/control_center_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs#L6643-L7120):

1. **`test_aud_h4_verify_authenticator_data_counter_truth_table`**
   - Verifies `verify_authenticator_data` directly for valid transitions (`0 -> 0`, `0 -> 1`, `1 -> 2`, `5 -> 10`) and invalid/clone transitions (`2 -> 1`, `5 -> 0`, `1 -> 0`, `5 -> 5`, `2 -> 2`, `u32::MAX -> 0`, `u32::MAX -> u32::MAX`).
2. **`test_aud_h4_webauthn_counter_validation_and_persistence_matrix`**
   - End-to-end ES256 `ControlCenterService::verify_webauthn_login` test verifying:
     - Stored `0 -> 0` accepted and repeated `0 -> 0` logins succeed with `last_used_at` populated and `sign_count` remaining `0`.
     - Stored `0 -> 1` and `1 -> 2` accepted and persisted in SQLite.
     - Stored `2 -> 1` and `2 -> 2` rejected (`Unauthorized`), stored counter unchanged (`2`), zero new sessions issued, `ADMIN_PASSKEY_CLONE_DETECTED` audited.
     - Stored `5 -> 0` rejected (`Unauthorized`), stored counter remains `5` (never reset to `0`), zero new sessions issued, `ADMIN_PASSKEY_CLONE_DETECTED` audited.
     - Mandatory MFA (`preauth_token: None` rejected) and configured RP ID / origin enforcement remain intact, and subsequent legitimate `5 -> 6` advance succeeds.
3. **`test_aud_h4_concurrent_webauthn_assertions_cannot_regress_counter`**
   - Direct `ControlCenterRepository::update_passkey_sign_count` atomic SQL tests (`0 -> 0`, `0 -> 5`, `5 -> 0` rejected, `5 -> 5` rejected, `5 -> 3` rejected, `5 -> 6` accepted).
   - Multi-threaded SQLite WAL (`busy_timeout = 5s`) concurrency tests synchronized via `std::sync::Barrier`:
     - **Race A:** Two concurrent `verify_webauthn_login` assertions with identical `sign_count = 5` (from stored `2`) — verifies exactly `1` succeeds, `1` fails with `Unauthorized`, and stored `sign_count == 5`.
     - **Race B:** Three concurrent `verify_webauthn_login` assertions with `sign_count = 10`, `7`, and `0` (from stored `5`) — verifies `0` always fails, `10` succeeds, and final stored `sign_count == 10` (never moves backwards to `7` or `0`).

---

## 8. Exact Verification Results

All commands were executed sequentially on `2026-11-18` against isolated in-memory / temporary SQLite test databases:

| # | Command | Exit Code | Observed Result |
|---:|---|:---:|---|
| 1 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test control_center_test aud_h4` | `0` | `3 passed; 0 failed; 0 ignored; 87 filtered out` (6.27s) |
| 2 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test control_center_test` | `0` | `90 passed; 0 failed; 0 ignored; 0 filtered out` (15.45s) |
| 3 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test cloud_security_audit_test` | `0` | `44 passed; 0 failed; 0 ignored; 0 filtered out` (3.95s) |
| 4 | `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --bins` | `0` | `Finished dev profile [unoptimized + debuginfo]` (8.54s; zero warnings) |
| 5 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --no-run` | `0` | All library, binary, and integration test targets compiled cleanly |

---

## 9. Remaining Limitations (Out of Scope for AUD-H4)

- **Intentionally untouched audit findings:** Per strict remediation scope, `AUD-H2` (general MFA/challenge concurrency and TOCTOU hardening beyond WebAuthn counter monotonicity), `AUD-M1`–`AUD-M5`, and `AUD-L1`–`AUD-L2` from [`phase-c2-1-2-post-implementation-security-audit.md`](file:///c:/Users/adity/Merchant%20OS/docs/architecture/phase-c2-1-2-post-implementation-security-audit.md) were not modified and remain tracked separately.
- **Zero-counter authenticators (`stored == 0 && incoming == 0`):** In accordance with W3C WebAuthn Level 2 §7.2 Step 21, authenticators that never increment their signature counter remain permitted so standards-compliant hardware/platform authenticators without counters continue to work. Clone detection via counters applies once a passkey reports any nonzero counter.
- **Pre-existing non-blocking Windows linker warning:** MinGW `ld.exe` emits `.rsrc merge failure: multiple non-default manifests` on test binaries (pre-existing environment behavior, unrelated to AUD-H4).

---

## 10. Git State (Read-Only Verification)

- **Active branch:** `main`
- **`HEAD`:** `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1`
- **Staged changes (`git diff --cached --name-only`):** None (empty)
- **Working tree:** Preserves all prior user/session changes plus the AUD-H4 edits listed in §4 above. No files outside AUD-H4 scope were altered, and `.env` / `.env.local` were untouched.

---

## 11. Frozen Release `v0.1.0` Confirmation

Confirmed via read-only `git rev-parse v0.1.0`:
- Tag `v0.1.0` remains pinned at `e247206cfbd306db1614848388d47b7140509bc4` and is completely untouched.

---

## 12. Git Write Operations Confirmation

Confirmed: **No Git write or destructive operations** (`add`, `commit`, `push`, `tag`, `release`, `deploy`, `reset`, `checkout`, `clean`, or `stash`) were performed during this remediation.
