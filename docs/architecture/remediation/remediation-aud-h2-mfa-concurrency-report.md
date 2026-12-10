# Merchant OS — AUD-H2 Remediation Report: MFA Concurrency & TOCTOU Protection

**Document ID:** `REMEDIATION-AUD-H2-MFA-CONCURRENCY-01`  
**Audit Finding Addressed:** `AUD-H2` (High — Phase C2.1.2 Post-Implementation Security Audit)  
**Active Git Branch / Baseline:** `main` (`HEAD` `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1`) | Frozen Release Tag `v0.1.0` (`e247206cfbd306db1614848388d47b7140509bc4`)  
**Status:** **`REMEDIATED & VERIFIED`**  
**Scope Boundary:** Strictly limited to `AUD-H2` (`AUD-H1`, `AUD-H3`, and `AUD-H4` preserved intact; `AUD-M1`–`AUD-M5` and `AUD-L1`–`AUD-L2` intentionally untouched).

---

## 1. Original Vulnerabilities and Root Causes (All 5 Areas)

| # | Area | Original Vulnerability | Root Cause |
|---:|---|---|---|
| 1 | **Final MFA Factor Deletion (`delete_authenticator`)** | Two independent SQLite connections simultaneously deleting two remaining factors (e.g., `totp` and `passkey_1`, or `passkey_1` and `passkey_2`) could both observe active count ≥ 2 and delete their respective factor, leaving the administrator with **0 active confirmed MFA factors**. | Separate `count_active_mfa_factors` (`SELECT`) and unconditional `delete_totp` / `delete_passkey` (`DELETE`) statements ran outside any SQLite write transaction and ignored `DELETE` affected-row counts. |
| 2 | **TOTP Enrollment (`enroll_totp`, CLI initial enrollment, and recovery TOTP enrollment/confirmation)** | `enroll_totp` racing against `delete_authenticator(passkey)` could overwrite the administrator's now-sole confirmed TOTP with `is_confirmed = 0` (leaving 0 active factors); `enroll_totp_via_recovery` racing against `confirm_totp_via_recovery` could clobber a newly confirmed recovery TOTP back to `is_confirmed = 0`; `verify_and_confirm_totp` confirmed and advanced timestep in two separate non-transactional updates unbound to the verified secret. | Eligibility checks (`count_active_mfa_factors` / `validate_recovery_mfa_challenge`) and unconditional `upsert_totp` / `confirm_totp` / `update_totp_last_used_timestep` executed outside serialized SQLite write transactions without conditional SQL predicates. |
| 3 | **TOTP Replay Protection (`update_totp_last_used_timestep` / `totp_login`)** | Two concurrent `totp_login` requests arriving on separate SQLite connections with **two distinct valid `PRE_AUTH_LOGIN` tokens** and the **same 6-digit TOTP code** (same timestep `T`) could both observe `last_used_timestep < T`, pass OTP verification, execute unconditional `UPDATE ... SET last_used_timestep = T`, and mint **two administrator sessions** from a single TOTP code. | `ControlCenterRepository::update_totp_last_used_timestep` executed an unconditional `UPDATE platform_admin_totp SET last_used_timestep = ?1 WHERE admin_id = ?3` returning `()` instead of a conditional monotonic predicate (`AND last_used_timestep < ?1`) checked inside a `BEGIN IMMEDIATE` transaction. |
| 4 | **WebAuthn Registration Challenge Consumption (`verify_webauthn_register`)** | Concurrent registration requests using the same `WEBAUTHN_REG` challenge (with distinct credential IDs) could both register passkeys; furthermore, challenge consumption and passkey insertion were not transactional, risking inconsistent challenge/credential state on insertion failures. | `verify_webauthn_register` discarded the `bool` return value from `self.repo.consume_auth_challenge(conn, &input.challenge)?` and ran challenge consumption, duplicate/10-passkey checks, and `create_passkey` outside a write transaction. |
| 5 | **Recovery MFA WebAuthn Registration (`verify_webauthn_register_via_recovery`)** | Two concurrent requests using the same `tok_recov_mfa_*` token (with distinct `WEBAUTHN_REG` challenges) both executed `verify_webauthn_register` and persisted passkeys *before* calling `consume_recovery_mfa_challenge`, leaving an **orphaned passkey** in SQLite when the second request failed challenge consumption; session insertion failures also left partial state. | `verify_webauthn_register_via_recovery` called `verify_webauthn_register` (persisting the passkey) prior to calling `consume_recovery_mfa_challenge` and `issue_admin_session`, without a single enclosing atomic SQLite transaction. |

---

## 2. Files Modified and Why

### Modified Production Files
1. **[`apps/desktop/src-tauri/src/control_center/repository.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs#L497-L760)**
   - Added `delete_passkey_preserving_mfa` and `delete_totp_preserving_mfa` (conditional atomic SQL `DELETE` returning `Result<bool, ControlCenterError>`).
   - Added `upsert_totp_preserving_mfa` and `upsert_totp_if_no_active_mfa` (conditional SQLite `ON CONFLICT(admin_id) DO UPDATE ... WHERE ...` returning `Result<bool, ControlCenterError>`).
   - Added `confirm_totp_and_advance_timestep` (single atomic SQL `UPDATE` bound to `admin_id`, exact verified `secret_encrypted`, optional `is_confirmed = 0`, and strictly monotonic `last_used_timestep < ?1`, returning `Result<bool, ControlCenterError>`).
   - Hardened `update_totp_last_used_timestep` to enforce `WHERE admin_id = ?3 AND last_used_timestep < ?1` and return `Result<bool, ControlCenterError>` (`Ok(affected == 1)`).
   - Added `consume_auth_challenge_scoped` (`WHERE challenge_token = ?1 AND challenge_type = ?2 AND admin_id = ?3 AND is_used = 0`, returning `Result<bool, ControlCenterError>`).
   - Preserved existing AUD-H4 `update_passkey_sign_count` intact.

2. **[`apps/desktop/src-tauri/src/control_center/service.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs)**
   - Added private RAII transaction helper `ControlCenterService::with_immediate_tx` (`BEGIN IMMEDIATE` / `COMMIT` / `ROLLBACK`, with `SAVEPOINT` fallback if already inside an outer transaction and `Drop`-based rollback on error or panic).
   - Wrapped `delete_authenticator`, `enroll_totp`, `initiate_cli_initial_totp_enrollment`, `verify_and_confirm_totp`, `totp_login`, `enroll_totp_via_recovery`, `confirm_totp_via_recovery`, `verify_webauthn_register`, `verify_webauthn_register_via_recovery`, and Steps 7–8 + session issuance of `verify_webauthn_login` inside `with_immediate_tx`.
   - Refactored WebAuthn registration payload validation (`validate_webauthn_register_payload`), scoped challenge consumption (`validate_and_consume_webauthn_reg_challenge_in_tx`), and passkey persistence (`insert_verified_passkey_in_tx`) so both authenticated and recovery WebAuthn registration enforce strict atomicity without ignoring any consumption result.
   - Kept failure rate-limiting (`record_auth_failure`) and rejection audit logs outside rolled-back transactions so failed attempts remain audited and rate-limited while rejected business writes roll back cleanly.

### Modified Test Files
3. **[`apps/desktop/src-tauri/tests/control_center_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs#L7122-L8195)**
   - Added 6 multi-connection SQLite WAL concurrency and trigger-injected transaction rollback tests covering all five AUD-H2 areas plus rollback invariants.

### Created Documentation
4. **[`docs/architecture/remediation/remediation-aud-h2-mfa-concurrency-report.md`](file:///c:/Users/adity/Merchant%20OS/docs/architecture/remediation/remediation-aud-h2-mfa-concurrency-report.md)** — This report.

No database migrations were needed or modified. All repository methods operate directly on the caller-supplied `conn: &Connection` (zero hidden secondary connections).

---

## 3. Transaction Strategy Across Independent SQLite Connections

- **Why `BEGIN IMMEDIATE` (Not `BEGIN DEFERRED` or In-Memory Locks):**
  - `CloudDatabaseManager` opens SQLite in `journal_mode = WAL` with `busy_timeout = 5000` and `foreign_keys = ON`.
  - Under WAL mode, `BEGIN DEFERRED` allows two independent connections (or separate processes such as CLI + HTTP daemon) to read the same pre-write snapshot and then fail immediately with `SQLITE_BUSY_SNAPSHOT` without honoring `busy_timeout`.
  - `BEGIN IMMEDIATE` acquires SQLite's RESERVED write lock *before* executing any read, so SQLite's `busy_timeout` cleanly serializes competing connections at the database engine level and guarantees that the second connection always reads the fresh committed state written by the first connection.
  - Because serialization occurs inside SQLite itself, protection holds across independent connections, worker threads, and separate OS processes — not merely within a single in-memory `Mutex`.
- **RAII Rollback & Nested Safety (`with_immediate_tx`):**
  - If `conn.is_autocommit()` is `true`, executes `BEGIN IMMEDIATE;`, runs the closure, and executes `COMMIT;` on `Ok(...)`.
  - If `conn.is_autocommit()` is `false`, uses an atomic `SAVEPOINT` / `RELEASE SAVEPOINT` / `ROLLBACK TO SAVEPOINT`.
  - A `TxGuard` `Drop` implementation guarantees automatic `ROLLBACK` on any `Err(...)`, failed `COMMIT`, or unwind panic so no connection can remain stuck in an open transaction.
  - If `busy_timeout` is exceeded under extreme contention, `BEGIN IMMEDIATE;` returns `rusqlite::Error` -> `ControlCenterError::DatabaseError(...)` (fail-closed, zero writes committed).

---

## 4. SQL-Level Conditional Update / Delete Protections (Defense-in-Depth)

Every critical invariant is enforced **both** by `BEGIN IMMEDIATE` serialization **and** by conditional SQLite predicates whose affected-row count (`affected == 1`) is explicitly verified:

1. **Passkey Deletion (`delete_passkey_preserving_mfa`):**
   ```sql
   DELETE FROM platform_admin_passkeys
   WHERE id = ?1
     AND admin_id = ?2
     AND (
       (SELECT COUNT(*) FROM platform_admin_passkeys WHERE admin_id = ?2) > 1
       OR EXISTS (
         SELECT 1 FROM platform_admin_totp
         WHERE admin_id = ?2 AND is_confirmed = 1
       )
     )
   ```
2. **TOTP Deletion (`delete_totp_preserving_mfa`):**
   ```sql
   DELETE FROM platform_admin_totp
   WHERE admin_id = ?1
     AND (
       is_confirmed = 0
       OR (SELECT COUNT(*) FROM platform_admin_passkeys WHERE admin_id = ?1) > 0
     )
   ```
3. **TOTP Enrollment (`upsert_totp_preserving_mfa` & `upsert_totp_if_no_active_mfa`):**
   - `upsert_totp_preserving_mfa`: `INSERT ... ON CONFLICT(admin_id) DO UPDATE SET ... WHERE platform_admin_totp.is_confirmed = 0 OR (SELECT COUNT(*) FROM platform_admin_passkeys WHERE admin_id = excluded.admin_id) > 0` (`affected == 1`).
   - `upsert_totp_if_no_active_mfa`: `INSERT ... SELECT ... WHERE passkey_count = 0 AND NOT EXISTS(confirmed totp) ON CONFLICT(admin_id) DO UPDATE ... WHERE platform_admin_totp.is_confirmed = 0 AND passkey_count = 0` (`affected == 1`).
4. **TOTP Confirmation & Replay Protection (`confirm_totp_and_advance_timestep` & `update_totp_last_used_timestep`):**
   ```sql
   UPDATE platform_admin_totp
   SET last_used_timestep = ?1, updated_at = ?2
   WHERE admin_id = ?3 AND last_used_timestep < ?1
   ```
   and on confirmation:
   ```sql
   UPDATE platform_admin_totp
   SET is_confirmed = 1, last_used_timestep = ?1, updated_at = ?2
   WHERE admin_id = ?3 AND secret_encrypted = ?4 [AND is_confirmed = 0] AND last_used_timestep < ?1
   ```
5. **WebAuthn & Recovery Challenge Consumption (`consume_auth_challenge_scoped` & `consume_recovery_mfa_challenge`):**
   ```sql
   UPDATE platform_admin_auth_challenges
   SET is_used = 1
   WHERE challenge_token = ?1
     AND challenge_type = ?2
     AND admin_id = ?3
     AND is_used = 0
   ```
   and
   ```sql
   UPDATE platform_admin_recovery_mfa_challenges
   SET is_used = 1, used_at = ?1
   WHERE challenge_token_hash = ?2 AND is_used = 0
   ```
   Every caller checks the returned `bool` (`affected == 1`) and fails closed on `false`.

---

## 5. Concurrency Test Methodology and Results

All 6 new AUD-H2 tests in [`control_center_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs#L7122-L8195) use isolated temporary SQLite WAL databases (`journal_mode = WAL`, `foreign_keys = ON`, `busy_timeout = 5s`, RAII file cleanup on drop), independent `rusqlite::Connection` instances per worker thread, `std::sync::Barrier` synchronization to maximize collision probability, and direct post-race SQLite state verification:

| # | Test Name | Scenario Verified | Observed Result |
|---:|---|---|---|
| 1 | `test_aud_h2_concurrent_final_factor_deletion_preserves_mfa` | Direct SQL guard checks + 4 concurrent rounds racing `delete_authenticator("totp")` vs `delete_authenticator(passkey)` + concurrent dual-passkey race (`pk_pair_0` vs `pk_pair_1`) on independent connections. Asserts exactly 1 succeeds, 1 returns `BadRequest`, and SQLite retains **exactly 1 confirmed active MFA factor** (never 0). | **PASS** |
| 2 | `test_aud_h2_concurrent_totp_enrollment_and_recovery_races` | (a) Concurrent `enroll_totp` against sole confirmed TOTP (both rejected; secret untouched) + direct SQL predicate checks; (b) `enroll_totp` racing `delete_authenticator(passkey)` (exactly 1 succeeds; DB retains 1 confirmed factor); (c) `confirm_totp_via_recovery` racing `enroll_totp_via_recovery` on same `tok_recov_mfa_*` (exactly 1 succeeds; confirmed TOTP never clobbered, no session issued without confirmed factor). | **PASS** |
| 3 | `test_aud_h2_concurrent_totp_replay_across_distinct_preauth_tokens` | Two independent connections with **two distinct valid `PRE_AUTH_LOGIN` tokens** racing `totp_login` with the **same TOTP code** at a `Barrier(2)` + direct SQL `update_totp_last_used_timestep` checks. Asserts exactly 1 succeeds, 1 returns `Unauthorized`, SQLite contains **1** session and `last_used_timestep == current_step`. | **PASS** |
| 4 | `test_aud_h2_concurrent_webauthn_register_same_challenge` | Two independent connections submitting two distinct valid P-256 CBOR attestations against the **same `WEBAUTHN_REG` challenge** at a `Barrier(2)`. Asserts exactly 1 succeeds, 1 returns `BadRequest`, SQLite contains **1** passkey and `is_used == 1`. | **PASS** |
| 5 | `test_aud_h2_concurrent_recovery_webauthn_registration_race` | Two independent connections racing `verify_webauthn_register_via_recovery` with the **same `tok_recov_mfa_*`** and **two distinct valid `WEBAUTHN_REG` challenges** at a `Barrier(2)`. Asserts exactly 1 succeeds, 1 returns `Unauthorized`, SQLite contains **1** passkey (zero orphaned passkey), **1** active session, and `is_used == 1`. | **PASS** |
| 6 | `test_aud_h2_transaction_rollback_leaves_no_partial_state` | Trigger-injected mid-transaction SQLite aborts (`RAISE(ABORT, ...)`) across `verify_webauthn_register`, `verify_webauthn_register_via_recovery`, and `totp_login`. Verifies complete rollback of challenges, passkeys, and timesteps (zero partial/orphaned state) and clean retry after trigger removal. | **PASS** |

---

## 6. Rollback and Failure-Handling Verification

Verified directly in `test_aud_h2_transaction_rollback_leaves_no_partial_state`:
- **`verify_webauthn_register`:** `BEFORE INSERT ON platform_admin_passkeys` abort rolls back both passkey insertion and `WEBAUTHN_REG` challenge consumption (`is_used` remains `0`, `passkeys == 0`). Meanwhile, tampered ceremony/attestation payloads (`webauthn.get`, mismatched origin) still explicitly burn the single-use `WEBAUTHN_REG` challenge without inserting a passkey (preserving `test_phase_b_webauthn_rejection_client_data_ceremony_origin_challenge`).
- **`verify_webauthn_register_via_recovery`:** `BEFORE INSERT ON platform_admin_sessions` abort (triggered *after* `consume_recovery_mfa_challenge`, `consume_auth_challenge_scoped`, and `create_passkey`) rolls back ALL writes (`passkeys == 0`, `recovery_mfa_challenge.is_used == 0`, `auth_challenge.is_used == 0`, `sessions == 0`). Subsequent retry after clearing the injected failure succeeds cleanly.
- **`totp_login`:** `BEFORE INSERT ON platform_admin_sessions` abort (triggered *after* `consume_auth_challenge(preauth)` and `update_totp_last_used_timestep`) rolls back both `last_used_timestep` and `PRE_AUTH_LOGIN` `is_used = 0`.

---

## 7. Exact Verification and Regression Results (Including H1, H3, H4)

All commands were executed sequentially on `2026-11-18` against isolated test databases:

| # | Command | Exit Code | Observed Result |
|---:|---|:---:|---|
| 1 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test control_center_test aud_h2` | `0` | `6 passed; 0 failed; 0 ignored; 90 filtered out` (2.01s) |
| 2 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test control_center_test` | `0` | `96 passed; 0 failed; 0 ignored` (15.91s) — includes all 6 AUD-H2 tests, all 2 AUD-H3 tests, and all 3 AUD-H4 tests (including `test_aud_h4_concurrent_webauthn_assertions_cannot_regress_counter`) |
| 3 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test cloud_security_audit_test` | `0` | `44 passed; 0 failed; 0 ignored` (4.08s) — includes all AUD-H1, AUD-H3 HTTP, C2.1.1, and C2.1.2 mandatory MFA HTTP tests |
| 4 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test cloud_auth_challenge_test` | `0` | `40 passed; 0 failed; 0 ignored` (12.24s) |
| 5 | `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --bins` | `0` | `Finished dev profile [unoptimized + debuginfo]` (6.45s; zero compiler warnings) |
| 6 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --no-run` | `0` | All library, binary, and integration test targets compiled cleanly |

Portal (`apps/admin-portal`) files were not modified and require no portal rebuild/changes for this backend SQLite atomicity remediation.

---

## 8. Remaining Limitations & Unresolved Findings (Out of Scope for AUD-H2)

- **Medium and Low audit findings remain intentionally untouched:** `AUD-M1` (invalidating pre-existing `PRE_AUTH_LOGIN`/`WEBAUTHN_AUTH` challenges during `complete_recovery` and pre-confirmation TOTP replacement policy during recovery), `AUD-M2` (`revoke_session_by_id` ownership scoping), `AUD-M3` (additional rate-limiting & challenge pruning), `AUD-M4` (CORS `OPTIONS` preflight headers / `Sec-Fetch-Site`), `AUD-M5` (legacy Desktop Control Center storage), `AUD-L1`, and `AUD-L2`.
- **`complete_recovery` & `initiate_recovery`:** Step 1 recovery code consumption already used atomic conditional SQL (`consume_recovery_code`) and Step 1 recovery token hashing was remediated in `AUD-H3`; `AUD-M1` recovery challenge invalidation remains tracked separately.
- **SQLite `busy_timeout` contention ceiling:** Under extreme multi-process contention exceeding the configured `5000ms` SQLite `busy_timeout`, `BEGIN IMMEDIATE` fails closed with `ControlCenterError::DatabaseError` (zero partial writes).
- **Pre-existing non-blocking MinGW linker warning:** `ld.exe: .rsrc merge failure: multiple non-default manifests` on test binaries is pre-existing in the Windows toolchain environment and unrelated to AUD-H2.

---

## 9. Scope Discipline Confirmation

Confirmed: **No Medium (`AUD-M1`–`AUD-M5`) or Low (`AUD-L1`–`AUD-L2`) findings were modified**, and no unrelated UI, deployment, migration, or architectural refactoring was performed. All existing protections from C2.1.1, C2.1.2, AUD-H1, AUD-H3, and AUD-H4 remain intact and verified.

---

## 10. Git and Release Safety Confirmation

- **Current branch:** `main` (`HEAD` `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1`)
- **Working-tree status:** Preserves all pre-existing user/session modifications plus the AUD-H2 edits in `repository.rs`, `service.rs`, `control_center_test.rs`, and this report. No environment files (`.env`, `.env.local`, `.env.cloud`) were modified or exposed.
- **Staged changes (`git diff --cached --name-only`):** None (empty)
- **Git write/release operations:** Confirmed **none** — no `git add`, `commit`, `push`, `tag`, `release`, `deploy`, `reset`, or destructive Git commands were executed.
- **Frozen `v0.1.0` confirmation:** Confirmed via read-only `git rev-parse v0.1.0` that tag `v0.1.0` remains unchanged at `e247206cfbd306db1614848388d47b7140509bc4`.
