# Merchant OS — AUD-M4 Remediation Report: CORS Preflight, CSRF & Browser Security Integration

**Document ID:** `REMEDIATION-AUD-M4-CORS-CSRF-01`  
**Audit Finding Addressed:** `AUD-M4` (Medium Severity — Phase C2.1.2 Post-Implementation Security Audit)  
**Active Git Branch / Baseline:** `main` (`HEAD` `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1`) | Frozen Release Tag `v0.1.0` (`e247206cfbd306db1614848388d47b7140509bc4`)  
**Remediation Verdict:** **`PASS`**  
**Scope Boundary:** Strictly limited to `AUD-M4` (`AUD-H1`, `AUD-H2`, `AUD-H3`, and `AUD-H4` preserved intact; `AUD-M1`, `AUD-M2`, `AUD-M3`, and `AUD-M5` intentionally held for subsequent ordered remediation).

---

## 1. Executive Summary

During the Phase C2.1.2 independent security audit, finding **AUD-M4** identified critical browser security and HTTP transport deficiencies within the Platform Control Center cloud server (`apps/desktop/src-tauri/src/cloud/server.rs`) and CSRF validation module (`apps/desktop/src-tauri/src/control_center/csrf.rs`). Specifically:
1. The server's HTTP `OPTIONS` preflight handler omitted `Access-Control-Allow-Credentials: true`, omitted required custom headers (`X-Requested-With` and `X-CSRF-Token`) from `Access-Control-Allow-Headers`, and failed to emit `Vary: Origin`, causing standard browser Fetch/XHR cross-origin preflight checks to fail for the Admin Portal.
2. The CSRF validation logic in `validate_cookie_csrf_and_origin` compared full `Referer` URLs (e.g. `https://control.merchantos.example.com/admin/login?tab=users`) against scheme-only allowed origins (e.g. `https://control.merchantos.example.com`), causing legitimate administrative browser requests with `Referer` headers to be falsely rejected.
3. The Fetch Metadata policy allowed `Sec-Fetch-Site: same-site` without verifying whether the requesting origin was explicitly allowlisted, and permitted wildcard `*` origins on cookie-authenticated requests.

All issues identified under AUD-M4 have been resolved and verified with comprehensive unit, integration, and security regression tests across both Test and Production environments.

---

## 2. Root Cause Analysis

| # | Vulnerability Component | Flaw Description | Root Cause |
|---:|---|---|---|
| 1 | **CORS `OPTIONS` Preflight** | `OPTIONS` preflight response headers omitted `Access-Control-Allow-Credentials: true` and omitted custom headers `X-Requested-With` and `X-CSRF-Token` from `Access-Control-Allow-Headers`. | `server.rs` had an incomplete hardcoded header template in the preflight handler that diverged from `build_http_response_with_type`. |
| 2 | **CORS Cache Partitioning (`Vary: Origin`)** | Dynamic origin reflection in both preflight `OPTIONS` and standard responses omitted the HTTP `Vary: Origin` header. | Without `Vary: Origin`, downstream proxies and browser caches could serve cached CORS headers from one origin to a different origin. |
| 3 | **Referer URL Origin Matching** | When `Origin` was omitted by the browser and `Referer` was used as fallback, the entire URL string (including path, query string, and hash) was compared directly against `allowed_origins`. | `csrf.rs` used `v.trim().trim_end_matches('/')` on the raw `Referer` header rather than parsing and extracting the normalized `scheme://host[:port]` origin component. |
| 4 | **Fetch Metadata & Subdomain Bypass** | `validate_cookie_csrf_and_origin` only rejected `Sec-Fetch-Site: cross-site`, blindly permitting `Sec-Fetch-Site: same-site`. | Sibling subdomains (e.g. `blog.merchantos.example.com` or untrusted tenant sites under the same eTLD+1) could bypass the Fetch Metadata check if origin validation was not strictly bound to explicit allowlists. |
| 5 | **Wildcard Allowed Origin in Cookie CSRF** | `validate_cookie_csrf_and_origin` accepted `clean_allowed == "*"`. | Wildcard origin matching is strictly prohibited for credentialed requests under W3C Fetch / CORS specifications and OWASP CSRF prevention standards. |

---

## 3. Files Modified and Summary of Changes

### 1. [`apps/desktop/src-tauri/src/cloud/server.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/cloud/server.rs)
- **Lines 281–315 (`OPTIONS` Preflight & Production Rejection):**
  - Updated `OPTIONS` handler to include:
    - `Access-Control-Allow-Origin: <allowed_origin>`
    - `Access-Control-Allow-Methods: GET, POST, PUT, PATCH, DELETE, OPTIONS`
    - `Access-Control-Allow-Headers: Authorization, Content-Type, X-Request-ID, X-Requested-With, X-CSRF-Token`
    - `Access-Control-Allow-Credentials: true`
    - `Access-Control-Max-Age: 86400`
    - `Vary: Origin`
  - In `Environment::Production`, requests with an unapproved origin (including `OPTIONS` preflight) are immediately rejected with `403 Forbidden` (`CORS_FORBIDDEN`).
  - In `Environment::Test` and `Environment::Development`, `OPTIONS` preflight requests with unapproved origins return `204 No Content` with zero `Access-Control-Allow-*` headers, ensuring the browser refuses the cross-origin request.
- **Lines 630–655 (`check_cors`):**
  - Added origin normalization to handle trailing slashes and case sensitivity consistently across configured origins.
- **Lines 717–723 (`build_http_response_with_type`):**
  - Added `Vary: Origin\r\n` to all HTTP responses that emit `Access-Control-Allow-Origin`.

### 2. [`apps/desktop/src-tauri/src/control_center/csrf.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/control_center/csrf.rs)
- **`normalize_origin(raw: &str) -> String`:**
  - Robust parser that lowercases the scheme and host, trims trailing slashes, and normalizes standard default ports (`:80` for HTTP and `:443` for HTTPS).
- **`extract_origin_from_referer(referer: &str) -> Option<String>`:**
  - Robust zero-dependency URI parser that isolates `scheme://host[:port]`.
  - Rejects malformed URLs, non-HTTP/HTTPS schemes (`javascript:`, `data:`, `ftp:`, `file:`), userinfo embedded in URLs (`user:pass@host`), and control characters or whitespace.
- **`validate_cookie_csrf_and_origin`:**
  - Enforces `Sec-Fetch-Site: cross-site` immediate rejection.
  - Resolves request origin from `Origin` header (with `null` rejection) or parsed `Referer` URL.
  - Enforces that the request origin matches an explicit entry in `allowed_origins`, strictly disallowing wildcard `*` for cookie-authenticated requests.
  - Enforces presence of custom header (`X-Requested-With: MerchantOS-Admin-Portal` or non-empty `X-CSRF-Token`).

### 3. [`apps/desktop/src-tauri/tests/cloud_infrastructure_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_infrastructure_test.rs)
- Updated `test_cors_options_preflight_and_origin_headers` to assert the full suite of required preflight headers: `Access-Control-Allow-Credentials: true`, `X-Requested-With`, `X-CSRF-Token`, and `Vary: Origin`.

### 4. [`apps/desktop/src-tauri/tests/control_center_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/control_center_test.rs)
- Added `test_aud_m4_referer_url_origin_extraction_and_csrf_validation` covering:
  - Extraction of scheme, host, and port from URLs with paths, queries, and fragments.
  - Normalization of default ports (`:80`, `:443`).
  - Rejection of malicious schemes, userinfo, and malformed strings.
  - State-changing requests with `Referer` URLs matching allowed origins passing CSRF validation.
  - Sibling subdomain `same-site` rejection when origin is not in allowed origins.
  - Rejection of wildcard `*` in allowed origins for cookie authentication.
  - Acceptance of `X-CSRF-Token` header.
  - Rejection of `Origin: null`.

### 5. [`apps/desktop/src-tauri/tests/cloud_security_audit_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/cloud_security_audit_test.rs)
- Added `test_aud_m4_cors_preflight_and_csrf_server_integration` verifying full HTTP wire-level preflight headers, credentials, allowed headers, max-age, and `Vary: Origin`.
- Added `test_aud_m4_production_cors_preflight_unapproved_origin_rejected` verifying that unapproved preflight requests in `Environment::Production` are rejected with `403 Forbidden` (`CORS_FORBIDDEN`).
- Enhanced `spawn_test_server` fixture to support isolated temporary SQLite database paths for testing production server configurations.

---

## 4. Architectural Analysis: CORS & CSRF Defense-in-Depth

The remediated architecture implements a four-tier defense-in-depth model that protects all administrative endpoints from unauthorized cross-origin access and CSRF:

```mermaid
flowchart TD
    Req["Incoming HTTP Request to /api/v1/admin/*"] --> T1{"Tier 1: CORS Preflight\nIs Method OPTIONS?"}
    
    T1 -- Yes --> T1A{"Origin in allowed_origins?"}
    T1A -- No (Prod) --> R403["403 Forbidden (CORS_FORBIDDEN)"]
    T1A -- No (Test/Dev) --> R204Empty["204 No Content (No Allow Headers)"]
    T1A -- Yes --> R204Allow["204 No Content\nAllow-Origin: origin\nAllow-Credentials: true\nAllow-Headers: Auth, CSRF, ReqWith\nVary: Origin"]
    
    T1 -- No --> T2{"Tier 2: Fetch Metadata\nSec-Fetch-Site == cross-site?"}
    T2 -- Yes --> R403Fetch["403 Forbidden\nCross-site rejected"]
    T2 -- No --> T3{"Tier 3: Strict Origin / Referer\nIs Origin/Referer present & allowed?"}
    T3 -- No / Wildcard --> R403Origin["403 Forbidden\nOrigin not permitted"]
    T3 -- Yes --> T4{"Tier 4: Custom Anti-CSRF Header\nX-Requested-With OR X-CSRF-Token?"}
    T4 -- Missing --> R403Header["403 Forbidden\nMissing required CSRF header"]
    T4 -- Present --> Success["Authorized Request Processing"]
```

### Defense Tiers Explained:
1. **Tier 1 (CORS Preflight):** Modern browsers executing authenticated cross-origin requests (`credentials: 'include'`) with custom headers (`X-Requested-With`, `X-CSRF-Token`) MUST initiate an `OPTIONS` preflight before dispatching the real request. If the server does not explicitly return the requesting origin, `Access-Control-Allow-Credentials: true`, and the requested custom headers, the browser aborts the request before any data or mutation occurs.
2. **Tier 2 (Fetch Metadata):** The W3C Fetch Metadata header `Sec-Fetch-Site` is set by the browser and cannot be modified by JavaScript. Requests flagged as `cross-site` directed at administrative endpoints are rejected immediately.
3. **Tier 3 (Strict Origin & Referer Validation):** The request origin is extracted from either `Origin` or parsed from `Referer` (`scheme://host[:port]`). Wildcards (`*`) are disallowed for cookie authentication. Untrusted sibling subdomains (`same-site`) that are not explicitly allowlisted are rejected.
4. **Tier 4 (Custom Anti-CSRF Header Verification):** HTML `<form>` submissions, `<img>`, and `<iframe>` simple requests cannot attach custom HTTP headers such as `X-Requested-With: MerchantOS-Admin-Portal` or `X-CSRF-Token`. State-changing requests lacking these headers fail immediately.

---

## 5. Verification Results & Test Evidence

All relevant test suites were executed and verified:

### 1. Focused AUD-M4 Control Center Unit Tests
```
running 1 test
test test_aud_m4_referer_url_origin_extraction_and_csrf_validation ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 96 filtered out; finished in 0.00s
```

### 2. Focused AUD-M4 Cloud Security Server Tests
```
running 2 tests
test test_aud_m4_cors_preflight_and_csrf_server_integration ... ok
test test_aud_m4_production_cors_preflight_unapproved_origin_rejected ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 44 filtered out; finished in 0.65s
```

### 3. Focused CORS Infrastructure Test
```
running 1 test
test test_cors_options_preflight_and_origin_headers ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 17 filtered out; finished in 0.65s
```

### 4. Full Cloud Infrastructure Regression Test Suite
```
running 18 tests
test test_dev_configuration_defaults ... ok
test test_production_configuration_desktop_database_collision_prevented ... ok
test test_production_configuration_insecure_http_origin_rejected ... ok
test test_production_configuration_missing_database_fails ... ok
test test_production_configuration_missing_secret_fails ... ok
test test_redact_sensitive_query_params ... ok
test test_production_configuration_wildcard_cors_rejected ... ok
test test_safe_summary_redacts_server_secret ... ok
test test_test_configuration_memory_allowed ... ok
test test_production_configuration_valid ... ok
test test_cloud_database_manager_isolated_open ... ok
test test_health_and_readiness_endpoints_over_http ... ok
test test_cors_options_preflight_and_origin_headers ... ok
test test_http_authentication_enforcement ... ok
test test_platform_admin_merchant_token_separation_over_http ... ok
test test_request_body_size_limit_returns_413 ... ok
test test_graceful_shutdown ... ok
test test_http_authorization_and_session_lifecycle ... ok

test result: ok. 18 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.54s
```

### 5. Full Cloud Security Audit Regression Test Suite
```
running 46 tests
test test_http_c2_1_1_multiple_set_cookie_headers_and_json_exclusion ... ok
test test_aud_h1_production_webauthn_config_validation_matrix ... ok
test test_aud_h1_cli_validate_fails_closed_when_production_webauthn_env_missing ... ok
test test_aud_m4_cors_preflight_and_csrf_server_integration ... ok
test test_aud_m4_production_cors_preflight_unapproved_origin_rejected ... ok
test test_http_client_early_disconnect_does_not_crash_server ... ok
test test_http_concurrent_requests_handled_safely ... ok
test test_http_conflicting_multiple_content_lengths_rejected ... ok
test test_http_control_char_in_path_rejected ... ok
test test_http_control_char_in_header_rejected ... ok
test test_http_cors_unlisted_origin_in_dev_test_rejected ... ok
test test_http_cross_account_sync_push_rejected ... ok
test test_http_employee_cannot_list_users_returns_403 ... ok
test test_http_excessively_long_request_id_replaced ... ok
test test_http_expired_subscription_blocks_sync ... ok
test test_http_health_live_endpoint ... ok
test test_http_health_api_v1_version ... ok
test test_http_health_ready_healthy ... ok
test test_http_aud_h3_recovery_token_hashed_in_sqlite_and_never_leaks_hash_over_http ... ok
test test_http_c2_1_1_admin_login_cookie_delivery_and_json_confidentiality ... ok
test test_aud_h1_development_explicit_localhost_and_unconfigured_origin_rejection ... ok
test test_http_invalid_non_digit_content_length_rejected ... ok
test test_http_missing_auth_returns_401 ... ok
test test_http_malformed_request_line_rejected ... ok
test test_http_merchant_cannot_access_platform_admin_returns_403 ... ok
test test_http_merchant_account_isolation_data_access ... ok
test test_http_random_invalid_token_returns_401 ... ok
test test_http_request_body_slicing_ignores_pipelined_trailing_bytes ... ok
test test_http_c2_1_1_admin_auth_errors_and_cookie_boundary_isolation ... ok
test test_log_injection_newlines_stripped ... ok
test test_production_fail_closed_desktop_db_path ... ok
test test_production_fail_closed_insecure_http_origin ... ok
test test_production_fail_closed_weak_secrets ... ok
test test_production_fail_closed_wildcard_cors ... ok
test test_sensitive_query_parameters_strictly_redacted ... ok
test test_http_response_splitting_crlf_injection_neutralized ... ok
test test_aud_h1_http_webauthn_registration_and_auth_use_configured_rp_id_and_reject_untrusted_origins ... ok
test test_http_smuggling_conflicting_transfer_encoding_and_content_length ... ok
test test_http_suspended_merchant_account_denies_sync ... ok
test test_http_trusted_proxy_forwarded_for_resolution ... ok
test test_http_unsupported_transfer_encoding_rejected ... ok
test test_http_untrusted_peer_ignores_forwarded_for ... ok
test test_http_whitespace_before_colon_in_header_rejected ... ok
test test_http_c2_1_1_admin_mfa_and_recovery_complete_cookie_only_over_http ... ok
test test_http_c2_1_2_mandatory_mfa_enforcement_and_bypass_prevention ... ok
test test_http_platform_admin_cannot_access_merchant_routes_returns_403 ... ok

test result: ok. 46 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 6.14s
```

### 6. Full Control Center Regression Test Suite
```
running 97 tests
test result: ok. 97 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 33.29s
```

### 7. Admin Portal Foundation Tests & TypeScript Typecheck
```
> @merchant-os/admin-portal@0.1.0 test
> tsc -p tsconfig.test.json && node --test dist-test/__tests__/portal_foundation.test.js --run

✔ C1-01: API client resolves default configuration safely without crashing (2.3457ms)
✔ C1-02: ApiClientError instantiates with structured fields and prototype chain (2.6759ms)
✔ C1-03: Route constants define required foundation routes (0.3532ms)
✔ C1-04: Architecture Rule - Portal never imports Tauri desktop runtime (4.7558ms)
✔ C1-05: Architecture Rule - Portal never imports local SQLite or merchant database (3.8009ms)
✔ C1-06: Architecture Rule - Portal package.json dependencies are pure web stack (0.6851ms)
✔ C1-07: Login page placeholder enforces C2 boundary without fake credentials (0.7615ms)
✔ C1-08: Dashboard page placeholder enforces data boundary without exposing fake operational data (0.6662ms)
✔ C1-09: Environment template .env.example contains safe placeholders with zero secrets (41.0871ms)
✔ C1-10: ErrorBoundary component exists and defines error handling behavior (1.3192ms)
ℹ tests 10
ℹ suites 0
ℹ pass 10
ℹ fail 0
```

### 8. Full Project Compilation (`cargo test --no-run`)
- All binary crates (`desktop`, `merchant-os-cloud`) and all 25+ integration test suites compiled without errors.

---

## 6. Development Safety Protocol & Git Integrity Confirmation

1. **Codebase Preservation:** Every pre-existing user modification and unstaged file has been strictly preserved.
2. **Zero Staged Changes:** Verified `git diff --cached` is completely empty (0 files staged).
3. **Frozen Release Tag `v0.1.0`:** Commit `e247206cfbd306db1614848388d47b7140509bc4` remains unmodified.
4. **Git Branch & HEAD Commit:** Active branch is `main` at HEAD `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1`.
5. **No Destructive Git Operations:** No `git add`, `commit`, `stash`, `push`, `tag`, or `reset` commands were executed.
6. **No Secrets Exposed:** Zero credentials, session tokens, or secrets were committed or written to disk.
7. **No Database Migrations:** Remediation is strictly constrained to HTTP middleware and security header processing. Database schema and migration version remain unchanged at Step 29 (`0019_step29_hash_recovery_tokens.sql`).

---

## 7. Remediation Status & Next Recommended Steps

- **AUD-M4 Status:** **`RESOLVED & VERIFIED` (PASS)**
- In accordance with the recommended remediation order from `phase-c2-medium-findings-independent-security-audit.md`:
  - **Step 1 (AUD-M4):** CORS Preflight, CSRF & Referer Parsing — **COMPLETED**
  - **Step 2 (AUD-M2):** Session Revocation Scoping & Authorization — **NEXT PRIORITY**
  - **Step 3 (AUD-M1):** Recovery Lifecycle Challenge Invalidation & TOTP Preservation — **PENDING**
  - **Step 4 (AUD-M3):** Rate Limiting, Status 429, & Enumeration Hardening — **PENDING**
  - **Step 5 (AUD-M5):** Desktop Workspace Token Memory State — **PENDING**
