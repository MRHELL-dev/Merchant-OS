# Merchant OS — Final Stability Review (Post UI Audit | Waves 1–5)

**Review Date:** 2026-12-09
**Review Mode:** Read-Only Architecture, Security, Data-Safety, Workflow & Build Verification Review
**Repository:** `C:\Users\adity\Merchant OS`
**Git Branch / HEAD:** `main` @ `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1`

---

## 1. Executive Stability Verdict

**Overall Verdict: CONDITIONAL / WARNING — Do NOT package or ship a production release before resolving 3 High-severity authorization/path-safety defects and 5 failing Rust test targets.**

Merchant OS's **core transaction engine** (POS sales, purchases, stock corrections, customer credits/Khata, supplier payments, returns, expenses, offline local storage, checked 64-bit integer paise/milli-unit arithmetic, and Waves 1–5 UI formatting/layout) is **architecturally sound** and passes **100% of domain IPC integration suites** (`sales_ipc_test`, `purchase_ipc_test`, `stock_corrections_ipc_test`, `customer_credits_ipc_test`, `supplier_payments_test`, `returns_ipc_test`, `expenses_test`, `product_catalog_test`, `products_inventory_test`, `customer_orders_ipc_test`, `unified_history_test`, `release_review_e2e_test`).

However, **four blockers** prevent an unconditional production green-light:
1. **[High] Unprivileged/Unauthenticated Backup & Path-Traversal Exposure** (`apps/desktop/src-tauri/src/commands.rs:7246-7298`).
2. **[High] Empty-Token Admin Auto-Elevation Fallback in Subscription & License Commands** (`apps/desktop/src-tauri/src/subscription/commands.rs:73-110`, `apps/desktop/src-tauri/src/license/commands.rs:28-62`).
3. **[Medium] Stale Test Rot Causing Full `cargo test` & Desktop Unit Test Exit Code 1** (`9` failing Rust assertions across `5` targets from hardcoded V1 26-table assertions and an expired `2026-12-04T00:00:00Z` license fixture, plus `1` stale regex in `apps/desktop/tests/stock-display.test.ts:479`).
4. **[Medium] Monolithic Frontend Architecture (`App.tsx` = 15,418 lines) & Minor Race/CSS Token Gaps** (37 undefined `var(--text-tertiary)`/`var(--bg-tertiary)` references, uncancelled notification timer, ledger selection race conditions, and `ErrorBoundary` excluded from top-level overlay modals).

---

## 2. Git & Change Integrity Review

| ID | Severity | Status | Affected File / Module | Evidence | Impact | Recommended Action |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **STAB-GIT-01** | Medium | **WARNING** | Git Working Tree (`main` @ `ecfdd8a`) | `git status --short` reports `107` entries (`23` modified tracked files, `2` deleted docs `core/README.md` & `domains/README.md`, `82` untracked files/directories across `apps/desktop`, `database`, `apps/admin-portal`, `docs`, and Docker configs) stacked uncommitted atop `ecfdd8a`. | Large blast radius if a partial checkout or failed rebase occurs; hard to isolate Waves 1–5 UI changes from backend feature additions in git history. | Commit/tag clean logical boundaries (schema migrations, backend IPC, Waves 1–5 UI remediation) only after user review. |
| **STAB-GIT-02** | Low | **PASS** | `apps/desktop/src/utils/*.ts` (`stock-display`, `currency-display`, `timestamps`, `text-display`, `conflict-display`, `dashboard-display`, `pos-search`, `purchase-search`, `header-status`) | Usage search in `apps/desktop/src/`: `formatCurrencyInr` (`138`), `formatStockWithUnit` (`48`), `formatHistoryDateTime` (`16`), `resolveHistoryTimestamp` (`13`), `toLocalDateKey` (`12`), `formatCountLabel` (`8`), `formatSubscriptionTimestamp` (`7`), `formatDeviceDate` (`4`), `formatDashboardSubRupeeAmount` (`4`), `formatConflictCreditBalance` (`4`). | Confirms Wave 1–5 formatting utilities are actively wired into UI rendering rather than duplicated or abandoned. | Keep shared helpers centralized in `apps/desktop/src/utils/`. |
| **STAB-GIT-03** | Low | **WARNING** | `apps/desktop/src/AiAssistantWorkspace.tsx` (legacy root file) vs `apps/desktop/src/workspaces/AiAssistantWorkspace.tsx` | `App.tsx` imports `./workspaces/AiAssistantWorkspace`; orphaned root file `apps/desktop/src/AiAssistantWorkspace.tsx` remains on disk still using `.toFixed(2)` at `L184`, `L227`, `L346`, `L354`, `L360`. | Dead duplicate source file risks developer confusion or accidental import regression. | Archive or remove `apps/desktop/src/AiAssistantWorkspace.tsx` in a future cleanup PR. |
| **STAB-GIT-04** | Low | **WARNING** | `apps/desktop/src/utils/purchase-search.ts:64-71` | `calculatePurchaseSubtotalCents` is defined (`L64`) and unit-tested (`apps/desktop/tests/purchase-search.test.ts:9,121`), with zero production UI callers (`App.tsx` calculates inline). | Minor maintenance divergence if purchase subtotal logic changes in only one place. | Wire `App.tsx` Purchase subtotal calculation to `calculatePurchaseSubtotalCents` or remove unused export in a cleanup PR. |
| **STAB-GIT-05** | Low | **PASS** | `database/src/schema/index.ts`, `database/src/schema/orders.ts`, `database/migrations/0002`..`0020` | `git diff` on `schema/index.ts` and `orders.ts` shows additive exports and WhatsApp `source` / `whatsapp_message_id` fields/indexes aligned with added migrations. | Preserves existing V1 schema contracts while adding multi-build entities. | Ensure Drizzle TS schema stays synchronized if new Rust migrations are added. |

---

## 3. Frontend Architecture Review

| ID | Severity | Status | Affected File / Module | Evidence | Impact | Recommended Action |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **STAB-FE-01** | Medium | **WARNING** | `apps/desktop/src/App.tsx` (15,418 lines) | Single component holds ~17 workspaces, >35 overlay modals, auth/device/subscription state, and inline IPC calls; `vite build` produces `dist/assets/index-COS_JF0Q.js` (`722.49 kB` > 500 kB warning). | High cognitive load, tight state coupling, risk of merge/save conflicts, and larger initial JS parse bundle. | Incrementally split tabs and modal groups into workspace modules matching `ControlCenterWorkspace`, `SyncDashboard`, and `workspaces/AiAssistantWorkspace`. |
| **STAB-FE-02** | Low | **WARNING** | `apps/desktop/src/App.tsx:4386-4406, 5528-10206, 10209-15418`, `apps/desktop/src/components/ErrorBoundary.tsx` | `ErrorBoundary` isolates `ControlCenterWorkspace` (`L4386`), `SyncDashboard` (`L4399`), and `Store Workspace` (`L5528-10206`), but overlay modals (`L10209-15418`) render outside any `ErrorBoundary`. | An unhandled render exception inside an open modal could unmount the root shell instead of showing a modal recovery banner. | Wrap modal portals/sections or top-level overlay container in an `ErrorBoundary` in a future refactor. |
| **STAB-FE-03** | Low | **WARNING** | `apps/desktop/src/App.tsx`, `apps/desktop/src/components/WhatsAppOrderingModal.tsx`, `apps/desktop/src/index.css` | `App.tsx` has `37` matches for undefined `var(--text-tertiary)` / `var(--bg-tertiary)`; `WhatsAppOrderingModal.tsx` has `5` matches for undefined `var(--accent-green)` / `var(--accent-red)` / `var(--bg-app)`. None are defined in `index.css`. | Affected inline styles silently drop color/background properties or inherit unintended defaults. | Map those inline tokens to existing Paper light-theme tokens (`var(--text-muted)`, `var(--bg-secondary)`, `var(--accent-emerald)`, `var(--accent-rose)`, `var(--bg-primary)`). |
| **STAB-FE-04** | Medium | **WARNING** | `apps/desktop/src/App.tsx:508-513` (`showNotification`) | `setTimeout(() => setNotification(null), 4500)` runs on every toast without storing/canceling a prior timer ID (`clearTimeout`). | Rapid successive actions cause an earlier timer to dismiss a newer confirmation/error toast prematurely. | Track timeout ref and invoke `clearTimeout` before scheduling a new 4.5s timer. |
| **STAB-FE-05** | Medium | **WARNING** | `apps/desktop/src/App.tsx:2843-2875` (`loadCustomerHistory`), `apps/desktop/src/App.tsx:3032-3060` (`loadSupplierLedger`) | Unlike `purchaseSearchSeqRef`, `loadCustomerHistory` and `loadSupplierLedger` have no async request sequence guard. | Switching rapidly between two customers or suppliers while IPC is slow can overwrite the visible ledger with the slower prior response. | Add request sequence token refs (`ref.current`) to both ledger fetchers. |
| **STAB-FE-06** | Low | **PASS** | `apps/desktop/src/App.tsx:1449-1452, 1591-1594, 2483-2484`, `apps/desktop/src/workspaces/SyncDashboard.tsx:70-71` | Effect hooks clean up timers and global `keydown` listeners cleanly on unmount (`clearInterval`, `removeEventListener`). | Prevents listener/timer accumulation when switching views. | No change needed. |

---

## 4. Backend & Database Architecture Review

| ID | Severity | Status | Affected File / Module | Evidence | Impact | Recommended Action |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **STAB-BE-01** | High | **FAIL** | `apps/desktop/src-tauri/src/commands.rs:7246-7286` (`create_manual_backup`, `trigger_auto_backup`, `validate_backup`) | `create_manual_backup` (`L7246`) and `trigger_auto_backup` (`L7264`) only call `session.get_identity()?` without `is_admin()` or `AuthorizationService::authorize` (unlike `toggle_auto_backup` `L7237` and `BackupService::restore_backup_file` `backup/mod.rs:598`). `validate_backup` (`L7277`) ignores `_session`. | Any authenticated low-privilege Employee can trigger an unencrypted JSON/base64 export of the entire SQLite database (including user password hashes, merchant financials, customer PII), and unauthenticated callers can probe `validate_backup`. | Enforce `Role::Admin` (or explicit backup permission) on `create_manual_backup`, `trigger_auto_backup`, and `validate_backup`. |
| **STAB-BE-02** | High | **FAIL** | `apps/desktop/src-tauri/src/commands.rs:7277-7305` (`validate_backup`, `restore_backup`) | `let target_file = backup_dir.join(&input.file_name);` (`L7283`, `L7296`) passes raw user-controlled `file_name` directly to `.join()` without stripping directories or verifying `canonicalize().starts_with(&backup_dir)`. | `../` segments or rooted paths bypass `backup_dir` containment during backup validation or restore attempts. | Validate `file_name` is a single normal path component (`Components` / no separators) and verify canonical path containment inside `backup_dir`. |
| **STAB-BE-03** | High | **FAIL** | `apps/desktop/src-tauri/src/subscription/commands.rs:73-110`, `apps/desktop/src-tauri/src/license/commands.rs:28-62` (`require_owner_or_admin_session`) | When `session_token.trim().is_empty()`, `require_owner_or_admin_session` only blocks if an `ACTIVE` `EMPLOYEE` session row exists in `auth_sessions`; otherwise it auto-elevates to active `merchant_account_id` + first `ADMIN` user. | An unauthenticated/pre-session caller (or an Employee if legacy in-memory login is used without populating `auth_sessions`) passing `""` can execute `subscription_activate_inner`, `subscription_cancel_inner`, `license_import_inner`, or `license_activate_device_inner` as Admin. | Require a valid `ADMIN` or `OWNER` `auth_sessions` token explicitly (matching `device_auth/service.rs`), rejecting empty tokens. |
| **STAB-BE-04** | Medium | **WARNING** | `apps/desktop/src-tauri/src/commands.rs:6856-6895` (`get_stock_corrections_form_data_inner`, `get_stock_corrections_summary_inner`) | Both read endpoints verify only `session.get_identity()?` without `Role::Admin` or `PermissionKey`, whereas stock-correction writes (`L6949`, `L7049`) require `Role::Admin`. | Ordinary employees can inspect cost prices, audit logs, and correction notes via IPC. | Align read endpoints with `Role::Admin` or dedicated `STOCK_CORRECTIONS` permission check. |
| **STAB-BE-05** | Low | **PASS** | `apps/desktop/src-tauri/src/device_auth/service.rs:231-257, 541-564, 619-645`, `device_auth/commands.rs:81-104` | `approve_pairing_request`, `revoke_device`, and `replace_device` strictly validate `admin_session_token` via `auth_service.validate_session` and require `OWNER` or `ADMIN`. Note `device_create_pairing_request_inner` accepts no `session_token`, which is bounded by single-use PIN/admin approval before entitlement consumption. | Prevents employees from revoking or replacing authorized POS terminals. | Maintain strict session checks across all pairing/device admin endpoints. |
| **STAB-BE-06** | Medium | **WARNING** | `apps/desktop/src-tauri/src/db/mod.rs:94,100,108,116` | `DatabaseManager` uses `self.conn.lock().unwrap()` across helper methods. | Any panic while holding the SQLite connection mutex poisons the lock and cascades panics to all subsequent IPC calls until restart. | Handle mutex poison recovery or `.map_err(...)` cleanly instead of `.unwrap()`. |
| **STAB-BE-07** | Low | **PASS** | `apps/desktop/src-tauri/src/db/mod.rs:81-87` & `engine/transaction.rs:73-97, 381-395, 764-788, 992-1002` | Every connection enforces `foreign_keys = ON`, `journal_mode = WAL`, `synchronous = NORMAL`, `busy_timeout = 5000`; core mutations execute inside `conn.transaction()?` with atomic conditional SQL guards (`current_quantity >= ?1`, `current_credit_cents >= ?1`, `status = 'DRAFT'`). | Prevents overselling, negative inventory, credit over-settlement, and double-conversion under concurrency. | Keep conditional SQLite predicates on all financial/inventory state transitions. |
| **STAB-BE-08** | Low | **PASS** | `apps/desktop/src-tauri/src/commands.rs:1883-1890, 2674-2681, 7053-7058` | Prepared quotes for Sales, Purchases, and Stock Corrections consume a single-use `(user_id, preparation_token)` cache entry via `.remove()` before database commit. | Eliminates double-click duplicate sale/purchase/correction replays and cross-session token reuse. | Extend/audit token consumption pattern whenever adding new transactional confirm IPC commands. |

---

## 5. Critical Merchant Workflows Verification

> **Important Scope Distinction:** All **backend Rust IPC + SQLite integration tests** for Workflows 1–9 executed on **2026-12-09** against isolated in-memory/temp databases and **PASSED**. **Live Tauri desktop executable (`Merchant OS v0.1.0.exe` / `dev:desktop`) interactive mouse/keyboard E2E mutations** were **NOT executed** during this review-only session (`NOT VERIFIED` interactively at runtime); Chromium visual checks were completed prior to this review during Waves 1–5 (`docs/ui-audit/PHASE-2-FULL-UI-AUDIT.md`).

| Workflow | Rust IPC + SQLite Suite | UI Visual Audit State (Waves 1–5) | Overall Workflow Status | Notes / Observed Evidence |
| :--- | :--- | :--- | :--- | :--- |
| **1. Product Management** | **PASS** (`product_catalog_test` `25/25`, `products_inventory_test` `11/11`) | Verified in Wave 4 (`D-18` unit/cost/selling presentation) & Wave 2.1 (modals) | **PASS** (Backend & Static/Visual UI); Interactive Tauri **NOT VERIFIED** | Validation rejects invalid prices/units; unit immutability preserved; historical prices unaffected by product edits (`test_11`). |
| **2. POS & Sales** | **PASS** (`sales_ipc_test` `13/13`, `pos_search_test` `6/6`, `pos_customer_sync_test` `10/10`, `release_review_e2e_test` `1/1`) | Verified in Waves 2.1, 3 (`D-09`), 4 (`D-20`) | **PASS** (Backend & Visual UI); Interactive Tauri **NOT VERIFIED** | Atomic stock deduction, duplicate cart line cumulative checks, subscription enforcement in `confirm_sale`, and single-use token anti-replay verified. |
| **3. Purchases** | **PASS** (`purchase_ipc_test` `13/13`) | Verified in Wave 4 (`D-10`, `D-20`) & Wave 5 | **PASS** (Backend); Live PO receipt modal **NOT VERIFIED** | Zero-stock restock, supplier ledger balance updates, cost snapshots, and concurrent confirmation race protection verified. |
| **4. Stock Management** | **PASS** (`stock_corrections_ipc_test` `19/19`) | Verified in Stock Adjustment Audit + Wave 4 (`D-08`) | **PASS** (Backend writes); **WARNING** on read RBAC (`STAB-BE-04`) | Fractional/negative adjustments atomic; `test_10`/`test_11` confirm negative & audit integrity. Read IPC lacks Admin/permission check (`commands.rs:6856-6895`). |
| **5. Customer Credits (Khata)** | **PASS** (`customer_credits_ipc_test` `24/24`) | Verified in Wave 2 (`D-04`), Wave 4 (`D-20`), Wave 5 (`D-19`) | **PASS** (Backend); Async selection race risk (`STAB-FE-05`) | Atomic `current_credit_cents >= ?1` guards prevent over-settlement; `loadCustomerHistory` needs sequence token against fast switching. |
| **6. Supplier Payments** | **PASS** (`supplier_payments_test` `16/16`) | Verified in Wave 2 (`D-03`), Wave 3 (`D-16`), Wave 4 (`D-20`), Wave 5 (`D-19`) | **PASS** (Backend); Async selection race risk (`STAB-FE-05`) | Partial & full settlements preserve original purchase records and pass concurrency tests (`test_15`). `loadSupplierLedger` lacks sequence guard. |
| **7. Returns & Reversals** | **PASS** (`returns_ipc_test` `26/26`) | Verified in Wave 2 (`D-12`) & Wave 4 (`D-12`, `D-20`) | **PASS** (Backend); Live return creation modal **NOT VERIFIED** | Customer return, supplier return, cumulative return caps, and rollback verified. |
| **8. Expenses** | **PASS** (`expenses_test` `14/14`) | Verified in Wave 2 (`D-20`), Wave 3 (`D-16`), Wave 4 (`D-20`), Wave 5 (`D-22`) | **PASS** | Expense creation, cashflow math, RBAC, and `en-IN` rupee grouping verified. |
| **9. Backup & Restore** | **PARTIAL / WARNING** (`backup_restore_test` `9/10`; `test_02` failed legacy 26-table assert, `test_09` rollback passed) | Verified in Wave 2.1 (`D-01`/modal surface) | **FAIL** (Security controls `STAB-BE-01`, `STAB-BE-02`) | Atomic rollback & integrity checks (`backup/mod.rs:470-690`, `db/mod.rs:210-296`) work cleanly, but IPC wrappers omit admin authorization on export, omit auth on validate, and skip path-traversal sanitization. |
| **Extra: Orders & WhatsApp** | **PASS** (`customer_orders_ipc_test` `23/23`, `whatsapp_ordering_test` `19/19`) | Verified in Wave 2 (`D-11`), Wave 4 (`D-11`, `D-13`) | **PASS** | Draft-to-sale single conversion guard (`status = 'DRAFT'`) prevents duplicate sale conversion. |

---

## 6. Offline-First & Sync Reliability Review

| ID | Severity | Status | Affected File / Module | Evidence | Impact | Recommended Action |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **STAB-OFF-01** | Low | **PASS** | `apps/desktop/src-tauri/src/` (all offline commerce workflows) & `first_run_offline_startup_test` (`5/5` pass) | Search across `apps/desktop/src-tauri/src` shows **0** `reqwest` / external network calls in core merchant workflows; `TcpStream` appears only in `cloud/server.rs` with bounded timeouts; `SyncWorker` enters `OFFLINE_PAUSED` without blocking POS/Inventory/Ledger operations. | Merchant shop operations remain 100% functional offline. | Maintain strict local-first boundary. |
| **STAB-OFF-02** | Low | **PASS** | `sync_foundation_test` (`13/13`), `sync_worker_test` (`12/12`), `cloud_*` suites (`189/189` across 7 crates) | Device mismatch, cross-account isolation, revoked-device rejection, monotonic cursors, retry backoff, and conflict preservation all pass automated suites cleanly. | Offline outbox catches up deterministically once connectivity returns without overwriting local sales. | Live multi-device cloud transport remains **NOT VERIFIED** against a deployed server instance (`STAB-UNV-03`). |

---

## 7. Data Integrity, Math Precision & Timestamp Formatting Review

| ID | Severity | Status | Affected File / Module | Evidence | Impact | Recommended Action |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **STAB-MATH-01** | Low | **PASS** | `apps/desktop/src-tauri/src/db/math.rs:36-62`, `apps/desktop/src/utils/currency-display.ts`, `apps/desktop/src/utils/stock-display.ts` | Backend uses checked `i64` arithmetic with round-half-up `(qty_millie * price_cents + 500) / 1000`. Frontend uses `Intl.NumberFormat("en-IN")` (`currency-display.ts`) and millie-unit trimming (`stock-display.ts`) without mutating stored data or displaying numeric pack-size tokens as units. | Zero floating-point drift on core totals; consistent display formatting across screens. | Keep UI formatters strictly read-only at presentation boundaries. |
| **STAB-TIME-01** | Medium | **WARNING** | `apps/desktop/src-tauri/src/engine/transaction.rs:353, 476, 1087, 1139, 1237, 1344, 1451` & `backup/mod.rs:611` vs `apps/desktop/src/utils/timestamps.ts:83-100` | `execute_customer_payment`, `execute_supplier_payment`, `execute_payment`, `execute_create_product`, `execute_update_product`, and `backup` persist `format!("{:?}", SystemTime::now())` debug strings (`intervals:` / `tv_sec:`) instead of `now_utc_iso()`. Frontend `timestamps.ts` currently compensates via an `intervals:` FILETIME parser. | Mixed ISO-8601 and Rust `Debug` timestamps inside SQLite tables complicate direct SQL reporting, cloud sync comparisons, and chronological SQLite `ORDER BY created_at` string sorting across mixed formats. | Standardize remaining backend writers to `now_utc_iso()` in a future backend cleanup (preserving parser backward-compatibility for existing rows). |

---

## 8. Security & Access Control Summary

| ID | Severity | Status | Summary Reference |
| :--- | :--- | :--- | :--- |
| **STAB-SEC-01** | High | **FAIL** | Missing Admin/permission check on `create_manual_backup` & `trigger_auto_backup`; unused `_session` on `validate_backup` (`STAB-BE-01`, `commands.rs:7246-7286`). |
| **STAB-SEC-02** | High | **FAIL** | Unsanitized `backup_dir.join(&input.file_name)` path traversal risk on `validate_backup` & `restore_backup` (`STAB-BE-02`, `commands.rs:7283, 7296`). |
| **STAB-SEC-03** | High | **FAIL** | Empty `session_token` falls back to Admin in `subscription/commands.rs:73-110` & `license/commands.rs:28-62` unless an `ACTIVE` `EMPLOYEE` row exists (`STAB-BE-03`). |
| **STAB-SEC-04** | Medium | **WARNING** | Stock corrections read endpoints (`commands.rs:6856-6895`) allow any logged-in employee to view cost prices & audit notes (`STAB-BE-04`). |
| **STAB-SEC-05** | Low | **PASS** | Password & security-answer hashing uses `Argon2id` + `OsRng` salt (`auth/password.rs:1-65`), redacted logs, hybrid lockout (`hybrid_operator_auth_test` `31/31` pass), and strict admin enforcement on `device_auth` (`device_auth_test` `35/35` pass). |

---

## 9. UI Stability & Responsive State Post Waves 1–5

| ID | Severity | Status | Evidence & Audit Status | Remaining Gaps |
| :--- | :--- | :--- | :--- | :--- |
| **STAB-UI-01** | Low | **PASS** (with notes) | Phase 2 audit (`docs/ui-audit/PHASE-2-FULL-UI-AUDIT.md`) records `22 / 22` UI defects (`D-01`–`D-22`) marked `FIXED` across Waves 1–5 (ErrorBoundary, header overflow, missing KPI/filter CSS, ledger/order/return/conflict table overflows, Dashboard KPI/INR grouping, POS barcode & cart summary, unit & currency formatting, `.input-search` border, Subscription responsive grid, Devices dates, pluralization & build-label cleanup). | Minor styling/async hygiene remains: `37` + `5` undefined CSS vars (`STAB-FE-03`), notification timer overlap (`STAB-FE-04`), ledger race (`STAB-FE-05`), and stale CSS regex test in `stock-display.test.ts:479` (`STAB-TEST-02`). |

---

## 10. Test, Typecheck & Build Verification Results (Executed 2026-12-09)

All automated checks below were executed cleanly against source/in-memory/isolated targets **without touching the production SQLite DB**.

| Check / Command | Outcome | Exact Metrics / Details | Status |
| :--- | :--- | :--- | :--- |
| `npm.cmd run dev:desktop:check` | **PASSED** (`exit 0`) | Verified toolchain (`Node v24.19.0`, `cargo 1.98.1`), dev URL `localhost:1420`, prod DB protection. | **PASS** |
| `npm.cmd run typecheck --workspaces` | **PASSED** (`exit 0`) | All 5 workspaces clean (`@merchant-os/shared`, `@merchant-os/database`, `@merchant-os/desktop`, `@merchant-os/admin-portal`, `@merchant-os/tests`). | **PASS** |
| `npm.cmd test --workspace=@merchant-os/tests` | **PASSED** (`exit 0`) | **`24 / 24`** contract tests passed, `0` failed (`10229.192ms`). | **PASS** |
| `npm.cmd run build --workspace=@merchant-os/desktop` | **PASSED** (`exit 0`) | `tsc && vite build`, `99` modules transformed in `4.29s`. Output: `dist/index.html` (`0.72 kB`), `dist/assets/index-BcbnjpOq.css` (`97.02 kB`), `dist/assets/index-COS_JF0Q.js` (`722.49 kB` — chunk size >500 kB warning). | **PASS** |
| `node --experimental-strip-types --test apps/desktop/tests/*.test.ts` | **FAILED** (`exit 1`) | **`45 / 46`** passed, **`1` failed**: `apps/desktop/tests/stock-display.test.ts:479` asserts `/\.modal-dialog\s*\{[^}]*background:\s*#FFFFFF/s`, while Phase 2.1 unified `.modal-dialog, .modal-card, .modal-container, .modal-content { background: #FFFFFF; ... }` at `apps/desktop/src/index.css:1247-1255` (test regex stale; CSS styling valid). | **WARNING** (Pre-existing stale regex test) |
| `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --no-fail-fast` | **FAILED** (`exit 1`) | **`1,018` passed, `9` failed, `0` ignored** across **57 test runs** (`52` passing targets including all workflow IPC crates + `Doc-tests desktop_lib` `0/0`; **`5` failing targets** detailed below). | **FAIL** (Test rot / date expiry) |

### Failing Rust Test Targets Breakdown (`STAB-TEST-01`)

| Target | Pass / Fail | Failing Test(s) & Exact Line | Root Cause |
| :--- | :--- | :--- | :--- |
| `lib` (`desktop_lib`) | `29` pass / `2` fail | `db::tests::test_sqlite_v1_migration_execution_all_tables` (`src/db/mod.rs:323`), `db::tests::test_sqlite_migration_idempotency` (`src/db/mod.rs:367`) | Legacy tests hardcode `assert_eq!(tables.len(), 26)` from V1 schema, whereas Builds 02–06D added tables (`auth_sessions`, `merchant_accounts`, `devices`, `subscriptions`, `licenses`, `sync_*`, `notifications`, etc.). Note idempotency (`tables_first == tables_second`) passed before the count assert failed. |
| `backup_restore_test` | `9` pass / `1` fail | `test_02_manual_backup_creation_and_integrity` (`tests/backup_restore_test.rs:201`) | Hardcodes `assert_eq!(backup_meta.table_counts.len(), 26)` despite multi-build schema tables (`test_09` rollback and 8 others passed). |
| `business_schema_test` | `13` pass / `1` fail | `test_all_26_tables_exist` (`tests/business_schema_test.rs:96`) | Hardcodes `assert_eq!(tables.len(), 26)` (`13` schema/transaction tests passed). |
| `migration_compatibility_test` | `3` pass / `4` fail | `test_migration_fresh_empty_database` (`L22`), `test_migration_run_twice_idempotency` (`L59`), `test_migration_existing_compatible_prototype_reconciliation` (`L115`), `test_reopening_migrated_database_live` (`L272`) | Legacy V1 expectations asserting `26` tables and V1-only `schema_migrations` count without accounting for post-V1 migrations `0002`–`0020`. |
| `reseller_protection_test` | `20` pass / `1` fail | `test_10_minor_backward_clock_adjustment_cannot_extend_expiration` (`tests/reseller_protection_test.rs:559`) | Panics with `LicenseExpired` because test fixture hardcodes `Some("2026-12-04T00:00:00Z")` (`L544`), which is in the past relative to wall clock `2026-12-09`. |

---

## 11. Database & Production Safety Confirmation

- **Production SQLite DB:** `C:\Users\adity\AppData\Roaming\com.merchantos.desktop\merchant_os.db` — verified intact (`794,624` bytes, `LastWriteTime: 2026-12-01 20:12:48`), **never touched or modified** during this review or any Waves 1–5 verification. (`C:\Users\merchant\AppData\Roaming\merchant_os.db` references in `cloud_infrastructure_test.rs:125` and `cloud_security_audit_test.rs:636` were inspected and confirmed to be pure string literals in config-collision unit tests.)
- **Development SQLite DB:** `C:\Users\adity\AppData\Roaming\com.merchantos.desktop\dev_merchant_os.db` — verified untouched (`4,096` bytes, `LastWriteTime: 2026-09-20 13:36:18`).
- **Port `1420` & Background Processes:** Confirmed clear (`0` active listeners on TCP `1420`; zero orphan Vite/Chrome daemons running).
- **Source Code Preservation:** Zero edits were made to any `.ts`, `.tsx`, `.css`, `.rs`, SQL migration, or configuration file during this review.

---

## 12. Confirmed Defects Summary (Actionable Register)

1. **`STAB-BE-01` [High | FAIL]** — Missing admin/permission enforcement on `create_manual_backup` & `trigger_auto_backup`; unauthenticated `validate_backup` (`apps/desktop/src-tauri/src/commands.rs:7246-7286`).
2. **`STAB-BE-02` [High | FAIL]** — Path traversal exposure via unvalidated `backup_dir.join(&input.file_name)` in `validate_backup` & `restore_backup` (`apps/desktop/src-tauri/src/commands.rs:7283, 7296`).
3. **`STAB-BE-03` [High | FAIL]** — Empty-token Admin auto-elevation fallback in `subscription/commands.rs:73-110` & `license/commands.rs:28-62`.
4. **`STAB-TEST-01` [Medium | FAIL]** — `9` failing Rust tests across `5` targets due to stale V1 26-table assertions (`db::tests`, `backup_restore_test`, `business_schema_test`, `migration_compatibility_test`) and date-rotted expiration fixture (`reseller_protection_test:544`).
5. **`STAB-BE-04` [Medium | WARNING]** — Stock corrections read IPC endpoints lack role/permission check (`apps/desktop/src-tauri/src/commands.rs:6856-6895`).
6. **`STAB-FE-04` [Medium | WARNING]** — `showNotification` (`apps/desktop/src/App.tsx:508-513`) does not clear previous `4500ms` timeout.
7. **`STAB-FE-05` [Medium | WARNING]** — `loadCustomerHistory` (`App.tsx:2843-2875`) and `loadSupplierLedger` (`App.tsx:3032-3060`) lack request sequence guards on rapid selection changes.
8. **`STAB-TIME-01` [Medium | WARNING]** — Mixed `SystemTime` debug strings persisted alongside ISO-8601 UTC strings in `engine/transaction.rs` & `backup/mod.rs`.
9. **`STAB-BE-06` [Medium | WARNING]** — `DatabaseManager` uses `Mutex::lock().unwrap()` (`src/db/mod.rs:94,100,108,116`), risking poison cascades on panic.
10. **`STAB-TEST-02` [Low | WARNING]** — Pre-existing stale regex failure at `apps/desktop/tests/stock-display.test.ts:479` (expects ungrouped `.modal-dialog { ... background: #FFFFFF }`).

---

## 13. Explicitly Unverified Surfaces (`NOT VERIFIED`)

| ID | Area | Reason Not Verified | Impact |
| :--- | :--- | :--- | :--- |
| **STAB-UNV-01** | **Live Interactive Tauri Desktop Window (`dev_merchant_os.db`) & Packaged `.exe` End-to-End Flow** | Review-only mandate prohibited mutating desktop builds or interactive DB testing without an isolated disposable runtime session; Waves 1–5 UI checks ran in Vite/Chromium with mocked/IPC-shaped state rather than compiled Tauri IPC end-to-end. | Frontend-to-Rust IPC serialization field-name alignment at runtime for every secondary button/form cannot be claimed 100% E2E verified until exercised inside a running Tauri dev session. |
| **STAB-UNV-02** | **`window.print()` Native Spooler Output on Windows Hardware** | Headless/scripted test environments do not validate physical receipt/thermal/A4 print pagination drivers. | Print-only `@media print` margin/page-break tuning remains unverified on a physical printer or PDF spooler. |
| **STAB-UNV-03** | **Live Multi-Device Cloud Sync / Admin Portal / Docker Stack (`apps/admin-portal`, `Dockerfile.cloud`, `cloud_server.rs`)** | Typecheck (`admin-portal`) and in-memory sync tests passed, but no live PostgreSQL/Docker cloud instance was spun up or queried. | Production network latency, TLS proxy behavior, and cloud container deployment scripts remain unverified live. |

---

## 14. Recommended Priorities Before Release

1. **P0 — Fix Security & Access Control Gaps (`STAB-BE-01`, `STAB-BE-02`, `STAB-BE-03`, `STAB-BE-04`):**
   - Require Admin session + permission authorization on all backup/export/validate commands and enforce strict filename/canonical-path confinement to `backup_dir`.
   - Remove the empty-token Admin auto-elevation fallback in `subscription/commands.rs` and `license/commands.rs`.
   - Enforce Admin / stock-correction permission checks on `get_stock_corrections_*_inner`.
2. **P1 — Restore Clean Green Automated Suites (`STAB-TEST-01`, `STAB-TEST-02`):**
   - Update legacy V1 schema count assertions in `src/db/mod.rs`, `backup_restore_test.rs`, `business_schema_test.rs`, and `migration_compatibility_test.rs` to assert all required V1+tables/current migration count explicitly.
   - Replace hardcoded `2026-12-04T00:00:00Z` in `reseller_protection_test.rs:544` with a dynamic future relative timestamp.
   - Update `apps/desktop/tests/stock-display.test.ts:479` regex to match the Phase 2.1 grouped `.modal-dialog` selector.
3. **P1 — Isolated Tauri Dev E2E Smoke Verification (`STAB-UNV-01`, `STAB-UNV-02`):**
   - Run `npm.cmd run dev:desktop` against `dev_merchant_os.db` and step through one live create/edit/POS-sale/purchase/credit/supplier-payment/return/stock-correction/backup/restore/print-preview cycle before cutting any updated release executable.
4. **P2 — Technical Hygiene & Stability Polish:**
   - Fix `showNotification` timer cancellation (`STAB-FE-04`), ledger sequence guards (`STAB-FE-05`), remaining `SystemTime` debug timestamps (`STAB-TIME-01`), undefined CSS vars (`STAB-FE-03`), `Mutex` unwrap handling (`STAB-BE-06`), and incremental modularization of `App.tsx` (`STAB-FE-01`).


---

## 15. Wave 6 Security Remediation Update (2026-12-09)

> All historical findings above remain preserved verbatim. Wave 6 remediated the three High-severity findings below without modifying schemas or production data; full evidence is documented in `docs/reviews/WAVE-6-SECURITY-REMEDIATION.md`.

| Finding ID | Historical Severity | Wave 6 Status | Remediation Summary & Verification |
| :--- | :--- | :--- | :--- |
| **STAB-BE-01** | High (`FAIL`) | **FIXED AND VERIFIED** | Enforced `PermissionKey::BackupRestore` / `is_admin()` checks consistently in `commands.rs` (`get_backup_status_inner`, `toggle_auto_backup_inner`, `create_manual_backup_inner`, `trigger_auto_backup_inner`, `validate_backup_inner`, `restore_backup_inner`) and `BackupService::create_backup` / `trigger_auto_backup`, with explicit non-IPC `BackupService::run_scheduled_auto_backup`. Verified by `wave6_security_test::stab_be_01_backup_rbac_and_trusted_scheduler_enforced` (`ok`). |
| **STAB-BE-02** | High (`FAIL`) | **FIXED AND VERIFIED** | Added `BackupService::resolve_backup_path` (strict single-basename check, separator/drive/UNC/traversal rejection, symlink rejection via `symlink_metadata`, and canonical containment verification inside `backup_dir`) plus error-path sanitization. Verified by `wave6_security_test::stab_be_02_backup_path_traversal_and_containment_enforced` (`ok`). |
| **STAB-BE-03** | High (`FAIL`) | **FIXED AND VERIFIED** | Eliminated empty-token admin auto-elevation in `subscription/commands.rs` and `license/commands.rs` (`require_owner_or_admin_session`), sanitized token reflection on invalid sessions, updated `App.tsx` handlers to forward stored session tokens, and separated DB-verified desktop `AuthSession` onboarding wrappers. Verified by `wave6_security_test::stab_be_03_strict_session_validation_rejects_empty_and_invalid_tokens`, `subscription_test` (`53/53`), `license_test` (`36/36`), and `first_run_offline_startup_test` (`5/5`). |

- **Post-Wave-6 Full Rust Suite (`cargo test --no-fail-fast`):** `1,021 passed` (+3 new Wave 6 tests), `9 failed` (same 5 pre-existing legacy V1 26-table / `reseller_protection_test` date-expiry targets only), `0` newly introduced failures.
- **Post-Wave-6 JS/TS Verification:** `dev:desktop:check`, `typecheck --workspaces`, `@merchant-os/tests` (`24/24`), and `vite build` (`99` modules) all **PASSED**.

---

## 16. Wave 6.2 Security Gap Closure Update (2026-12-10)

> Follow-up security verification/closure for findings raised in `docs/reviews/WAVE-6.1-SECURITY-VERIFICATION.md`. Full evidence is documented in `docs/reviews/WAVE-6.2-SECURITY-GAP-CLOSURE.md`.

| Gap Addressed | Related Finding | Wave 6.2 Status | Closure Summary & Verification |
| :--- | :--- | :--- | :--- |
| **Backup Restoration TOCTOU / Double-Read** | `STAB-BE-02` | **FIXED AND VERIFIED** | Consolidated `BackupService::restore_backup_file` into a single verified handle open (`FILE_FLAG_OPEN_REPARSE_POINT` on Windows) and single `read_to_string` via `open_and_read_backup_once` + `validate_and_extract_backup_content`, restoring exclusively from the already-validated `raw_bytes` without a second disk open. Verified via `wave6_security_test::stab_be_02_backup_restore_single_read_prevents_toctou_and_rejects_corruption` and `hardening_stress_test` (`13/13`). |
| **Auth Error Token Reflection / Empty Evaluate Token** | `STAB-BE-03` | **FIXED AND VERIFIED** | Sanitized `SessionNotFound` across `auth_session/service.rs`, `auth_session/error.rs`, `subscription/error.rs`, and `device_auth/error.rs`, and enforced non-empty token rejection in `subscription_evaluate_access_inner`. Verified via `wave6_security_test::stab_be_03_auth_error_sanitization_prevents_token_leakage`, `auth_session_test` (`21/21`), `device_auth_test` (`35/35`), and `subscription_test` (`53/53`). |
| **Windows Symlink Runtime Execution** | `STAB-BE-02` | **PARTIALLY VERIFIED** | Added runtime unprivileged NTFS directory junction containment test (`mklink /J` -> `[VERIFIED_WINDOWS_REPARSE_JUNCTION]`) and explicit OS privilege telemetry (`[NOT_VERIFIED_OS_PRIVILEGE_1314]` when `SeCreateSymbolicLinkPrivilege` / Developer Mode is absent). Unprivileged NTFS junctions are verified blocked; Windows file-level `symlink_file` execution remains `NOT VERIFIED` in unprivileged hosts without Developer Mode. |

- **Post-Wave-6.2 Full Rust Suite (`cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --no-fail-fast`):** **`1,023 passed`, `9 failed`, `0 ignored`** (`0` new failures; same 5 pre-existing legacy V1 26-table / `reseller_protection_test` clock-date targets fail). **Wave 6.2 Overall Outcome: CONDITIONAL PASS.**
