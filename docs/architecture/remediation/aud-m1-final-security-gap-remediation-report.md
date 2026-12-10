# AUD-M1 Final Security Gap Remediation Report
**Platform Administrator Recovery & MFA Factor Lifecycle Security**

* **Date:** 2026-11-29
* **Scope:** Remaining AUD-M1 gaps identified by independent verification (Tasks 1–4)
* **Branch:** `main`
* **HEAD Commit:** `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1`
* **Frozen `v0.1.0` Tag:** `e247206cfbd306db1614848388d47b7140509bc4` (Preserved)
* **Final Verdict:** **IMPLEMENTATION COMPLETE** *(All identified implementation gaps have been addressed and tested. Independent verification is still pending.)*

---

## 1. Original Findings Addressed

The independent final security verification identified four remaining gaps preventing formal closure of **AUD-M1**:

1. **Task 1 — Pending TOTP Deletion Failure & Rollback Coverage (`UNVERIFIED`):** No SQLite failure-injection test verified that an abort on `DELETE FROM platform_admin_pending_totp` inside `verify_webauthn_register_via_recovery` rolls back the entire transaction (passkey insertion, recovery MFA challenge consumption, WebAuthn registration challenge consumption, session issuance, and pending TOTP state).
2. **Task 2 — Cross-Administrator Pending TOTP Isolation (`MISSING`):** `test_aud_m1_hybrid_totp_then_webauthn_recovery_cleans_pending_totp` did not verify that cleaning up `padmin_root_1`'s pending TOTP enrollment leaves another administrator's (`padmin_support_1`) staged pending TOTP enrollment untouched and prevents cross-administrator confirmation.
3. **Task 3 — Recovery Replay & Old-Factor Regression Coverage (`PARTIAL`):** The hybrid recovery test did not test Step 1 `tok_recov_*` replay, `WEBAUTHN_REG` challenge replay on recovery and authenticated endpoints, post-WebAuthn login rejection for previously revoked TOTP/passkeys, or end-to-end login with the newly registered passkey.
4. **Task 4 — Revoked TOTP Reactivation Vulnerability:** `verify_and_confirm_totp` and `confirm_totp_and_advance_timestep` could reactivate an already-revoked TOTP row (`is_revoked = 1, is_confirmed = 0`) left behind after recovery without generating a fresh secret via `enroll_totp` or `initiate_cli_initial_totp_enrollment`.

*(Note: Prior reports `aud-m1-final-cleanup-implementation-report.md` and `aud-m1-final-closure-verification.md` also contained minor factual inaccuracies: claiming 17 tests in `cloud_pairing_flow_test` [actual: 12] and attributing auth-challenge invalidation to `initiate_recovery` instead of `complete_recovery`.)*

---

## 2. Root Cause

1. **Missing Revocation Guard in Confirmation Flow (Task 4):**
   - `ControlCenterService::verify_and_confirm_totp` loaded `platform_admin_totp` via `get_totp_by_admin_id(conn, admin_id)` without checking `totp.is_revoked` or `totp.is_confirmed`, and passed `require_unconfirmed = false` to `confirm_totp_and_advance_timestep`.
   - `ControlCenterRepository::confirm_totp_and_advance_timestep` omitted `AND is_revoked = 0` from both SQL `UPDATE` `WHERE` clauses and unconditionally executed `SET is_confirmed = 1, is_revoked = 0, revoked_at = NULL`.
   - Consequently, if an administrator had `is_revoked = 1, is_confirmed = 0` after `complete_recovery` (`revoke_totp_for_admin`), calling `POST /api/v1/admin/auth/totp/verify` (or `confirm_cli_initial_totp_enrollment` prior to recovery MFA completion) with an OTP from the **old revoked secret** flipped `is_revoked` back from `1` to `0` and reactivated the compromised credential.
2. **Test Coverage Gaps (Tasks 1–3):**
   - `test_aud_h2_transaction_rollback_leaves_no_partial_state` Case B tested `BEFORE INSERT ON platform_admin_sessions` rather than `BEFORE DELETE ON platform_admin_pending_totp` with a staged pending TOTP row.
   - `test_aud_m1_hybrid_totp_then_webauthn_recovery_cleans_pending_totp` exercised only a single administrator and omitted explicit replay/revoked-factor login checks post-WebAuthn recovery.

---

## 3. Investigation Evidence (Task 4 Call-Chain & Authorization Trace)

1. **Callers of `confirm_totp_and_advance_timestep` (`repository.rs:766–798`):**
   - Single caller: `ControlCenterService::verify_and_confirm_totp` (`service.rs:2008`).
2. **Callers of `verify_and_confirm_totp` (`service.rs:1951–2035`):**
   - **Caller A — HTTP `POST /api/v1/admin/auth/totp/verify`** (`api.rs:1320–1354`): Authenticated via `admin_service.validate_session(conn, &raw_token)` (`api.rs:1223`), binding `admin_id` to `&admin_ctx.admin.id`. Reachable by any administrator holding a valid `tok_admin_*` session (for example, after recovering via WebAuthn passkey, when `platform_admin_totp` holds the old revoked secret with `is_revoked = 1, is_confirmed = 0`). Without calling `/totp/enroll`, submitting a live OTP from the old revoked secret reached `verify_and_confirm_totp` and reactivated `is_revoked = 1 -> 0`.
   - **Caller B — `ControlCenterService::confirm_cli_initial_totp_enrollment`** (`service.rs:986–1039`), invoked by `cloud_server.rs:470, 644`: Checks `admin.status == Active` and `passkey_count == 0 && !has_confirmed_totp` (`service.rs:1012–1017`), but does not re-verify the password (only `initiate_cli_initial_totp_enrollment` at `service.rs:941` checks password) and delegated directly to `verify_and_confirm_totp` (`service.rs:1019`). If executed while an administrator was in post-recovery pending state (`passkey_count == 0 && !has_confirmed_totp`), an old revoked secret could be reactivated unless explicitly blocked.
3. **Preservation of Legitimate Flows:**
   - **Authenticated TOTP Rotation (`enroll_totp` -> `verify_and_confirm_totp`):** `enroll_totp` (`service.rs:1903–1948`) calls `build_pending_totp_enrollment` (`service.rs:1854–1898`), generating a fresh encrypted secret with `is_confirmed = false, is_revoked = false, revoked_at = None`, and `upsert_totp_preserving_mfa` (`repository.rs:634–670`) replaces the row (`WHERE is_confirmed = 0 OR active_passkeys > 0`). Thus, legitimate rotation resets `is_revoked = 0, is_confirmed = 0` on the new secret before `verify_and_confirm_totp` runs.
   - **CLI Initial Provisioning (`initiate_cli_initial_totp_enrollment` -> `confirm_cli_initial_totp_enrollment`):** `initiate_cli_initial_totp_enrollment` (`service.rs:918–982`) verifies password, builds a fresh unconfirmed/non-revoked secret (`is_confirmed = false, is_revoked = false`), and calls `upsert_totp_if_no_active_mfa` (`repository.rs:675–715`), allowing legitimate initial provisioning to confirm cleanly.
   - **Recovery MFA Enrollment (`enroll_totp_via_recovery` -> `confirm_totp_via_recovery`):** Uses `platform_admin_pending_totp` and `activate_pending_totp` (`repository.rs:933–970`), completely unaffected.

---

## 4. Files Changed

| File | Purpose of Change |
|---|---|
| [`apps/desktop/src-tauri/src/control_center/repository.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs) | Enforced `AND is_revoked = 0` in both SQL branches of `confirm_totp_and_advance_timestep` and removed `is_revoked = 0, revoked_at = NULL` mutation from `SET`. |
| [`apps/desktop/src-tauri/src/control_center/service.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs) | Added explicit checks rejecting `totp.is_revoked` and `totp.is_confirmed` in `verify_and_confirm_totp` and switched `require_unconfirmed` to `true`. |
| [`apps/desktop/src-tauri/tests/control_center_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs) | Extended `test_aud_m1_hybrid_totp_then_webauthn_recovery_cleans_pending_totp` for Tasks 2 & 3; added `test_aud_m1_pending_totp_deletion_failure_rolls_back_webauthn_recovery` (Task 1) and `test_aud_m1_revoked_totp_cannot_be_reactivated_without_new_enrollment` (Task 4). |
| [`docs/architecture/remediation/aud-m1-final-security-gap-remediation-report.md`](file:///c:/Users/adity/Merchant%20OS/docs/architecture/remediation/aud-m1-final-security-gap-remediation-report.md) | This remediation implementation report. |

---

## 5. Exact Function and Line References

* **`ControlCenterRepository::confirm_totp_and_advance_timestep`:** [`repository.rs:766–798`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L766-L798)
* **`ControlCenterService::verify_and_confirm_totp`:** [`service.rs:1951–2035`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1951-L2035) (guards at `L1971–L1983`, `require_unconfirmed = true` at `L2013`)
* **`ControlCenterService::verify_webauthn_register_via_recovery`:** [`service.rs:2672–2754`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L2672-L2754)
* **`ControlCenterService::with_immediate_tx`:** [`service.rs:51–103`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L51-L103)
* **`test_aud_m1_hybrid_totp_then_webauthn_recovery_cleans_pending_totp`:** [`control_center_test.rs:9042–9556`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs#L9042-L9556)
* **`test_aud_m1_pending_totp_deletion_failure_rolls_back_webauthn_recovery`:** [`control_center_test.rs:9558–9769`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs#L9558-L9769)
* **`test_aud_m1_revoked_totp_cannot_be_reactivated_without_new_enrollment`:** [`control_center_test.rs:9771–9991`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs#L9771-L9991)

---

## 6. Transaction and Rollback Guarantees (Task 1)

Verified in `test_aud_m1_pending_totp_deletion_failure_rolls_back_webauthn_recovery` ([`control_center_test.rs:9558–9769`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs#L9558-L9769)):
1. Real administrator (`padmin_root_1`) completes password recovery and calls `enroll_totp_via_recovery`, creating a `platform_admin_pending_totp` record.
2. Valid WebAuthn recovery registration (`generate_webauthn_register_challenge_via_recovery`) is prepared.
3. Temporary SQLite trigger `fail_pending_totp_delete` (`BEFORE DELETE ON platform_admin_pending_totp WHEN OLD.admin_id = 'padmin_root_1'`) aborts deletion with `RAISE(ABORT, 'injected_pending_totp_delete_failure')`.
4. `verify_webauthn_register_via_recovery` returns `Err(ControlCenterError::DatabaseError(_))`.
5. `TxGuard::drop` inside `with_immediate_tx` (`service.rs:61–73`) rolls back the `BEGIN IMMEDIATE` transaction cleanly:
   - `platform_admin_pending_totp` row remains identical (`id`, `recovery_mfa_token_hash`, `secret_encrypted`, `expires_at`).
   - Zero passkeys are persisted (`get_passkey_by_credential_id` is `None`; `list_active_passkeys_by_admin_id` is empty).
   - Both `platform_admin_recovery_mfa_challenges.is_used` and `platform_admin_auth_challenges.is_used` remain `false`.
   - `platform_admin_sessions` contains `0` rows for `padmin_root_1`.
6. After dropping `fail_pending_totp_delete`, retrying `verify_webauthn_register_via_recovery` succeeds, issues a valid `tok_admin_*` session, persists the passkey, and deletes the pending TOTP row.

---

## 7. Cross-Administrator Isolation Evidence (Task 2)

Verified in `test_aud_m1_hybrid_totp_then_webauthn_recovery_cleans_pending_totp` ([`control_center_test.rs:9042–9556`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs#L9042-L9556)):
1. Both `superadmin` (`padmin_root_1`) and `supportuser` (`padmin_support_1`) execute real `initiate_recovery`, `complete_recovery`, and `enroll_totp_via_recovery` flows, staging two separate rows in `platform_admin_pending_totp`.
2. When `superadmin` completes WebAuthn recovery (`verify_webauthn_register_via_recovery`), `padmin_root_1`'s pending TOTP row is deleted (`None`), while `padmin_support_1`'s row remains identical (`id`, `admin_id`, `recovery_mfa_token_hash`, `secret_encrypted`, `expires_at`).
3. Cross-administrator confirmation attempts fail with `Err(ControlCenterError::Unauthorized(_))`:
   - Submitting `supportuser`'s OTP with `superadmin`'s `recovery_mfa_token` fails.
   - Submitting `superadmin`'s OTP with `supportuser`'s `recovery_mfa_token` fails.
4. `supportuser` can subsequently confirm its own pending TOTP recovery legitimately, proving `superadmin`'s cleanup left `supportuser`'s recovery state completely intact.

---

## 8. Recovery Replay & Old-Factor Coverage (Task 3)

Verified in `test_aud_m1_hybrid_totp_then_webauthn_recovery_cleans_pending_totp` ([`control_center_test.rs:9240–9556`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs#L9240-L9556)):
* **Recovery-token replay:**
  - Replaying `recov_init.recovery_token` (`tok_recov_*`) to `complete_recovery` fails with `Unauthorized`. *(Also independently covered in `test_aud_h3_step1_recovery_token_hashed_at_rest_and_lifecycle_enforced`.)*
  - Replaying `recov_comp.recovery_mfa_token` (`tok_recov_mfa_*`) to `confirm_totp_via_recovery`, `generate_webauthn_register_challenge_via_recovery`, and `enroll_totp_via_recovery` fails with `Unauthorized`.
  - Replaying the consumed recovery code in `initiate_recovery` fails with `Unauthorized`.
* **WebAuthn registration challenge replay:**
  - Replaying `wa_chal.challenge` to `verify_webauthn_register_via_recovery` fails with `Unauthorized`.
  - Replaying `wa_chal.challenge` to the authenticated `verify_webauthn_register` endpoint fails with `BadRequest`.
  - Active session count for `padmin_root_1` remains `1` (no extra sessions issued).
* **Old authentication factors & new passkey login:**
  - Pre-recovery session token fails `validate_session` with `TokenRevoked`.
  - Post-recovery Stage A `login` returns `allowed_methods == ["webauthn"]` (excluding revoked TOTP).
  - `totp_login` with a live OTP from the old pre-recovery secret fails with `Unauthorized`.
  - `generate_webauthn_login_challenge` excludes the old revoked passkey (`allow_credentials` contains only the newly registered credential), and `verify_webauthn_login` with a cryptographically valid assertion signed by the old Ed25519 key fails with `Unauthorized`.
  - End-to-end login with the newly registered ES256 passkey (`generate_webauthn_login_challenge` -> `verify_webauthn_login`) succeeds and produces a valid `tok_admin_*` session; both recovery-issued and login-issued sessions pass `validate_session`.

---

## 9. Revoked-TOTP Reactivation Analysis (Task 4)

Verified in [`repository.rs:766–798`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L766-L798), [`service.rs:1951–2035`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1951-L2035), and `test_aud_m1_revoked_totp_cannot_be_reactivated_without_new_enrollment` ([`control_center_test.rs:9771–9991`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs#L9771-L9991)):
* After WebAuthn recovery leaves `platform_admin_totp` in `is_revoked = 1, is_confirmed = 0`:
  - Direct `verify_and_confirm_totp` with a live OTP for the revoked secret fails (`BadRequest`).
  - HTTP `POST /api/v1/admin/auth/totp/verify` with a valid `tok_admin_*` session returns `400 BadRequest`.
  - `confirm_cli_initial_totp_enrollment` without prior `initiate_cli_initial_totp_enrollment` fails (`BadRequest`).
  - Direct `repository::confirm_totp_and_advance_timestep(..., require_unconfirmed = false | true)` returns `Ok(false)` and never clears `is_revoked = 1`.
  - Re-calling `verify_and_confirm_totp` on an already-confirmed TOTP fails (`BadRequest`).
  - Calling `enroll_totp` generates a fresh distinct secret (`is_revoked = 0, is_confirmed = 0`) that confirms cleanly via `verify_and_confirm_totp`.
  - Legitimate CLI provisioning (`initiate_cli_initial_totp_enrollment` -> `confirm_cli_initial_totp_enrollment`) remains fully operational.

---

## 10. Test Commands and Actual Results

All tests below were independently executed by this session after the final code edit:

| Order | Exact Command | Passed | Failed | Ignored | Notes |
|---:|---|---:|---:|---:|---|
| 1–4 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test control_center_test test_aud_m1 -- --nocapture` | 8 | 0 | 0 | 102 filtered out; includes new Tasks 1–4 tests (3.62s) |
| 5 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test control_center_test` | 110 | 0 | 0 | Full control center suite, including migrations 0018/0019/0020 (19.19s) |
| 6 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test cloud_auth_challenge_test` | 40 | 0 | 0 | 12.25s |
| 7 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test cloud_bootstrap_test` | 13 | 0 | 0 | 3.83s |
| 8 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test cloud_pairing_flow_test` | 12 | 0 | 0 | 5.47s |
| 9 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test hybrid_operator_auth_test` | 31 | 0 | 0 | 12.10s |
| 10 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test cloud_security_audit_test` | 48 | 0 | 0 | 4.28s |
| 11a | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test migration_compatibility_test` | 3 | 4 | 0 | Pre-existing legacy assertion failures: expects 26 tables / 2 versions, actual schema has 27 tables / 4 migrations (`0000`, `0001`, `0014`, `0015`) unrelated to AUD-M1 |
| 11b | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test cloud_pairing_migration_test` | 10 | 0 | 0 | 0.76s |
| 12 | `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --bins --tests` | — | 0 | — | Compiled all binaries and test targets cleanly (`Finished` in 35.41s) |

---

## 11. Remaining Risks

1. **Independent Reviewer Separation Pending:** Formal AUD-M1 closure still requires a genuinely separate, strictly read-only Antigravity review session to verify these latest commits/working-tree changes.
2. **Pre-Existing `migration_compatibility_test` Drift (Out of AUD-M1 Scope):** `migration_compatibility_test.rs` asserts 26 baseline tables / 2 ledger versions despite `run_migrations` including `0014_step24_whatsapp_ordering` and `0015_step25_order_notifications` (pre-existing prior to AUD-M1; left untouched per safety protocol).
3. **Prior Report Errata (Historical Files Untouched):** Earlier reports (`aud-m1-final-cleanup-implementation-report.md` and `aud-m1-final-closure-verification.md`) remain as historical records with the minor errata noted in Section 1.

---

## 12. Git Working-Tree State

* **Staged Changes (`git diff --cached`):** Empty (`0` staged files; zero Git write operations performed).
* **Working Tree (`git status --short`):** `94` total entries (`17` modified `M`, `2` deleted `D`, `75` untracked `??`, with this report residing inside the untracked `docs/` entry). All pre-existing uncommitted Merchant OS changes were preserved intact.

---

## 13. Current HEAD and Frozen `v0.1.0` Tag Verification

* **Current Branch:** `main`
* **Current `HEAD`:** `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1`
* **Frozen `v0.1.0` Tag:** `e247206cfbd306db1614848388d47b7140509bc4` (verified intact and unmodified)
