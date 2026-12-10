# Merchant OS — AUD-H3 Remediation Report: Step 1 Recovery Token Hashing at Rest

**Document ID:** `REMEDIATION-AUD-H3-RECOVERY-TOKEN-HASH-01`  
**Audit Finding Addressed:** `AUD-H3` (High — Phase C2.1.2 Post-Implementation Security Audit)  
**Active Git Branch / Baseline:** `main` | Frozen Release Tag `v0.1.0` (`e247206cfbd306db1614848388d47b7140509bc4`)  
**Status:** **`REMEDIATED & VERIFIED`**  
**Scope Boundary:** Strictly limited to `AUD-H3` (AUD-H1 already remediated; AUD-H2, AUD-H4, and Medium/Low audit findings intentionally untouched).

---

## 1. Original Vulnerability (`AUD-H3`)

In `apps/desktop/src-tauri/src/control_center/service.rs`:
- `ControlCenterService::initiate_recovery` generated a 256-bit Step 1 emergency recovery token (`tok_recov_*`) and stored the **raw plaintext token** in `platform_admin_auth_challenges.challenge_token` (`challenge_type = 'RECOVERY'`).
- `ControlCenterService::complete_recovery` looked up and consumed `platform_admin_auth_challenges.challenge_token` using the raw token directly.

Unlike `PRE_AUTH_LOGIN` (`tok_preauth_*`) and Step 2 recovery MFA tokens (`tok_recov_mfa_*`)—both already stored exclusively as SHA-256 hashes—a read-only database/WAL/backup reader could extract an active `tok_recov_*` value during its 15-minute TTL and invoke `POST /api/v1/admin/auth/recovery/complete` to reset the administrator's password, revoke all active sessions, and enroll an attacker-controlled MFA factor.

---

## 2. Root Cause

Phase B initially persisted `'RECOVERY'` challenges directly as plaintext strings in `platform_admin_auth_challenges.challenge_token`, and Phase C2.1.2 hashed `PRE_AUTH_LOGIN` and `tok_recov_mfa_*` without updating the Step 1 `'RECOVERY'` creation, lookup, and consumption paths.

---

## 3. Files Inspected

- [`apps/desktop/src-tauri/src/control_center/service.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs)
- [`apps/desktop/src-tauri/src/control_center/repository.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/repository.rs)
- [`apps/desktop/src-tauri/src/control_center/models.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/models.rs)
- [`apps/desktop/src-tauri/src/cloud/crypto.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/crypto.rs)
- [`apps/desktop/src-tauri/src/cloud/api.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/api.rs)
- [`apps/desktop/src-tauri/src/db/migration.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/db/migration.rs)
- [`database/migrations/0017_step27_platform_admin_auth_hardening.sql`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0017_step27_platform_admin_auth_hardening.sql)
- [`database/migrations/0018_step28_mandatory_mfa_enforcement.sql`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0018_step28_mandatory_mfa_enforcement.sql)
- [`apps/desktop/src-tauri/tests/control_center_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs)
- [`apps/desktop/src-tauri/tests/cloud_security_audit_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_security_audit_test.rs)

---

## 4. Files Modified

### Created
- [`database/migrations/0019_step29_hash_recovery_tokens.sql`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0019_step29_hash_recovery_tokens.sql): Narrowly scoped idempotent migration that invalidates and scrubs any legacy plaintext Step 1 recovery tokens (`challenge_type = 'RECOVERY' AND substr(challenge_token, 1, 10) = 'tok_recov_'`).

### Modified
- [`apps/desktop/src-tauri/src/control_center/service.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs): Updated `initiate_recovery` to store only `crypto::hash_cloud_token(&recovery_token)` in `platform_admin_auth_challenges.challenge_token`; updated `complete_recovery` to validate the `tok_recov_` prefix (rejecting `tok_recov_mfa_` and raw hashes), compute `crypto::hash_cloud_token(trimmed_token)`, and perform both lookup and atomic single-use consumption exclusively by SHA-256 hash.
- [`apps/desktop/src-tauri/src/db/migration.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/db/migration.rs): Registered `MIGRATION_VERSION_V20` (`0019_step29_hash_recovery_tokens`) and applied it in `run_control_center_migrations` immediately after `MIGRATION_VERSION_V19` (desktop V1 `run_migrations` remains untouched).
- [`apps/desktop/src-tauri/tests/control_center_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs): Added 2 focused AUD-H3 SQLite and migration tests.
- [`apps/desktop/src-tauri/tests/cloud_security_audit_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_security_audit_test.rs): Added 1 focused AUD-H3 end-to-end TCP HTTP + SQLite verification test.
- [`docs/architecture/remediation-aud-h3-recovery-token-hashing-report.md`](file:///c:/Users/adity/Merchant%20OS/docs/architecture/remediation-aud-h3-recovery-token-hashing-report.md) *(this report)*.

---

## 5. Hashing Implementation

- **Token Generation:** Continues generating 256-bit cryptographically random tokens via `OsRng` prefixed with `tok_recov_` (exact existing format preserved).
- **Hash Function:** Reuses canonical [`crypto::hash_cloud_token`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/crypto.rs#L16-L20) (SHA-256 over trimmed token bytes -> 64-character lowercase hex digest), matching `tok_admin_*`, `tok_preauth_*`, and `tok_recov_mfa_*`.
- **Storage & Confidentiality:**
  - Only the 64-character SHA-256 hex digest is stored in `platform_admin_auth_challenges.challenge_token`.
  - Raw `tok_recov_*` is never stored in any database column, never written to `cloud_audit_logs` or server logs, and returned solely once via `RecoveryVerifyResponse`.
  - `PlatformAdminAuthChallenge.challenge_token` remains annotated with `#[serde(skip_serializing, default)]`, and HTTP responses/errors never expose the hash or raw token.

---

## 6. Database Compatibility Strategy & Legacy-Token Handling

- **Additive/Cleanup Migration (`0019_step29_hash_recovery_tokens.sql`):**
  ```sql
  UPDATE platform_admin_auth_challenges
  SET is_used = 1,
      challenge_token = 'legacy_invalidated_' || id
  WHERE challenge_type = 'RECOVERY'
    AND substr(challenge_token, 1, 10) = 'tok_recov_';
  ```
- **Why this strategy was chosen:**
  1. **Immediate invalidation & scrubbing:** Every outstanding legacy plaintext `tok_recov_*` row is permanently invalidated (`is_used = 1`) and its raw token material is overwritten with a unique non-secret placeholder (`legacy_invalidated_<id>`), preserving the `UNIQUE` constraint and audit row metadata while removing all plaintext secret material from SQLite.
  2. **Zero plaintext fallback:** `complete_recovery` never falls back to plaintext lookup; any legacy token submitted after upgrade is unconditionally rejected (`401 Unauthorized`).
  3. **Zero collateral impact:** Uses exact prefix matching (`substr(challenge_token, 1, 10) = 'tok_recov_'`) scoped strictly to `challenge_type = 'RECOVERY'`. Already-hashed `RECOVERY` rows (64-char hex), `PRE_AUTH_LOGIN`, `WEBAUTHN_REG`, and `WEBAUTHN_AUTH` rows are untouched. Strictly idempotent on re-run and does not alter desktop V1 tables.

---

## 7. Token Lookup and Consumption Behavior

In `ControlCenterService::complete_recovery` ([`service.rs:1996-2065`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/service.rs#L1996-L2065)):
1. Trims and checks prefix: requires `trimmed.starts_with("tok_recov_") && !trimmed.starts_with("tok_recov_mfa_")` (rejects raw SHA-256 digests, Step 2 `tok_recov_mfa_*` tokens, and malformed tokens with generic `401 Unauthorized` without revealing administrator existence).
2. Computes `recovery_token_hash = crypto::hash_cloud_token(trimmed_token)`.
3. Queries `repo.get_auth_challenge_by_token(conn, &recovery_token_hash)`.
4. Verifies `challenge_type == "RECOVERY"`, `!is_used`, `!is_expired(&expires_at)`, bound `admin_id`, active admin status, and password policy.
5. Atomically consumes the challenge via `repo.consume_auth_challenge(conn, &recovery_token_hash)` (`WHERE challenge_token = ?1 AND is_used = 0`).
6. Updates password hash, revokes all active sessions, invalidates prior `tok_recov_mfa_*` challenges, and issues a restricted Step 2 `tok_recov_mfa_*` challenge (no full session issued until MFA re-enrollment confirmation).

---

## 8. Tests Added

1. [`control_center_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs) — `test_aud_h3_step1_recovery_token_hashed_at_rest_and_lifecycle_enforced`:
   - Directly queries SQLite `platform_admin_auth_challenges` and `cloud_audit_logs` to prove only the 64-char SHA-256 hash is stored and neither raw token nor hash leaks into DB or audit logs.
   - Verifies raw DB hash cannot be replayed directly as a token, invalid tokens fail, `tok_recov_mfa_*` fails on `complete_recovery`, `tok_recov_*` is rejected by `validate_session`, valid raw token completes Step 2 + Step 3 TOTP MFA re-enrollment, consumed token replay fails, expired token fails, cross-admin identity isolation holds (`padmin_root_1` vs `padmin_support_1`), and `PRE_AUTH_LOGIN` hash-at-rest remains intact.
2. [`control_center_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs) — `test_aud_h3_legacy_plaintext_recovery_tokens_invalidated_and_scrubbed_by_migration_0019`:
   - Seeds a pre-0019 isolated SQLite DB containing a legacy plaintext `tok_recov_*` row alongside an already-hashed `RECOVERY` row, a `PRE_AUTH_LOGIN` row, and a `WEBAUTHN_AUTH` row.
   - Executes migration `0019_step29_hash_recovery_tokens` and proves the legacy row is marked `is_used = 1` with raw token completely scrubbed, `complete_recovery` rejects the legacy plaintext token, all unrelated challenge rows remain untouched, and SQL re-execution is idempotent.
3. [`cloud_security_audit_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_security_audit_test.rs) — `test_http_aud_h3_recovery_token_hashed_in_sqlite_and_never_leaks_hash_over_http`:
   - Real TCP HTTP test verifying `POST /api/v1/admin/auth/recovery/verify` stores only the SHA-256 hash in SQLite, never returns the hash in HTTP JSON, rejects raw-hash replay with `401` without leaking hash/token, redacts URL query params via `redact_sensitive_query_params`, succeeds with valid raw token on `POST /api/v1/admin/auth/recovery/complete` without exposing Step 1 or Step 2 hashes, marks Step 1 consumed (`is_used = 1`), and rejects replay with `401`.

---

## 9. Exact Verification Results

All commands were executed sequentially against isolated in-memory / temporary test databases:

| # | Command | Exit Code | Observed Result |
| :---: | :--- | :---: | :--- |
| 1 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test control_center_test --test cloud_security_audit_test` | `0` | **`cloud_security_audit_test`: 44/44 passed**; **`control_center_test`: 87/87 passed** (0 failed) |
| 2 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test cloud_auth_challenge_test` | `0` | **40 passed, 0 failed** |
| 3 | `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --bins` | `0` | Both `desktop` and `merchant-os-cloud` checked with 0 warnings / 0 errors |
| 4 | `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --no-run` | `0` | All Rust library, binary, and integration test targets compiled cleanly |

---

## 10. Remaining Limitations

- Per §6 scope restrictions, the remaining C2.1.2 audit findings were intentionally left untouched in this task:
  - **`AUD-H2`:** Multi-connection concurrency / TOCTOU races across MFA state transitions.
  - **`AUD-H4`:** WebAuthn `sign_count == 0` clone-detection bypass when `previous_sign_count > 0`.
  - **Medium/Low findings:** `AUD-M1`–`AUD-M5`, `AUD-L1`–`AUD-L2` (including invalidating pre-existing `PRE_AUTH_LOGIN` challenges on recovery).
- Existing SQLite databases require `run_control_center_migrations` / `merchant-os-cloud --migrate` (or normal service startup) to apply `0019_step29_hash_recovery_tokens` and scrub historical plaintext rows; even prior to migration execution, `complete_recovery` will reject legacy plaintext rows because lookups always hash incoming tokens with SHA-256.

---

## 11. Git State & Safety Confirmations

- **Active Branch:** `main`
- **Staged Changes (`git diff --cached --name-only`):** Empty (0 staged files)
- **Frozen `v0.1.0` Tag (`git rev-parse v0.1.0`):** `e247206cfbd306db1614848388d47b7140509bc4` (untouched)
- **No Git Write Operations:** Confirmed — zero `git add`, `commit`, `push`, `tag`, `reset`, or destructive commands were executed.
- **Secrets & `.env` Protection:** Confirmed — `.env.local`, `.env`, and operational databases were never modified.
