# Merchant OS — Maintenance Report: `hardening_stress_test`, `customer_orders_ipc_test`, and `release_review_e2e_test` Test-Only Corrections

**Document ID:** `MAINT-HARDENING-STRESS-TEST-02`  
**Task Scope:** Complete the remaining test-only corrections identified during the `hardening_stress_test` investigation across [`hardening_stress_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/hardening_stress_test.rs), [`customer_orders_ipc_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/customer_orders_ipc_test.rs), and [`release_review_e2e_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/release_review_e2e_test.rs)  
**Active Git Branch / Baseline:** `main` | Frozen Release Tag `v0.1.0` (`e247206cfbd306db1614848388d47b7140509bc4`)  
**Status:** All three test-only issues resolved; `cargo test --no-run`, `cargo check --bins`, and all targeted and regression Rust test suites passed with zero errors or failures.

---

## 1. Issues Investigated

### Issue 1 — Database Table-Count Expectation in `hardening_stress_test.rs`
- **Location:** [`test_category_n_sqlite_integrity_and_foreign_keys`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/hardening_stress_test.rs#L1039-L1069)
- **Failure Observed Previously:** Passed SQLite `PRAGMA integrity_check` (`"ok"`) and `PRAGMA foreign_key_check` (`0` violations), then panicked asserting `all_tables.len() == 26` while finding `27`.
- **Schema & Migration Verification:**
  - [`run_migrations`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/db/migration.rs#L418-L455) executes the baseline desktop migration sequence deterministically:
    1. Creates `schema_migrations` (+1 table).
    2. Applies `0000_ordinary_skaar` ([`0000_ordinary_skaar.sql`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0000_ordinary_skaar.sql)): creates 25 domain tables matching [`BASELINE_TABLES`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/db/migration.rs#L119-L145) (`system_metadata` through `audit_logs`), bringing the count to **26**.
    3. Applies `0001_build05_products_inventory` ([`0001_build05_products_inventory.sql`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0001_build05_products_inventory.sql)): `ALTER TABLE products` + index only (+0 tables).
    4. Applies `0014_step24_whatsapp_ordering` ([`0014_step24_whatsapp_ordering.sql`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0014_step24_whatsapp_ordering.sql)): `ALTER TABLE customer_orders` + indexes only (+0 tables).
    5. Applies `0015_step25_order_notifications` ([`0015_step25_order_notifications.sql`](file:///c:/Users/adity/Merchant%20OS/database/migrations/0015_step25_order_notifications.sql)): `CREATE TABLE IF NOT EXISTS notifications (...)` (+1 table), matching [`database/src/schema/notifications.ts`](file:///c:/Users/adity/Merchant%20OS/database/src/schema/notifications.ts) exported from [`database/src/schema/index.ts`](file:///c:/Users/adity/Merchant%20OS/database/src/schema/index.ts#L20).
  - [`get_all_tables`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/db/migration.rs#L605-L615) queries `sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'`, returning **27** tables (26 original V1 foundational tables + `notifications`).
- **Conclusion:** No migration or schema defect; `27` is the correct deterministic table count for the current desktop baseline.

### Issue 2 — `CreateCustomerOrderIpcInput` Test Initializers in `customer_orders_ipc_test.rs`
- **Location:** [`apps/desktop/src-tauri/tests/customer_orders_ipc_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/customer_orders_ipc_test.rs) (23 struct literal initializers across `test_01`, `test_02`, `test_04`–`test_23`)
- **Failure Observed Previously:** 23 compiler errors (`error[E0063]: missing fields 'source' and 'whatsapp_message_id' in initializer of 'CreateCustomerOrderIpcInput'`).
- **Contract Verification:**
  - [`CreateCustomerOrderIpcInput`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/commands.rs#L1179-L1189) added optional fields `source: Option<String>` and `whatsapp_message_id: Option<String>` (both `#[serde(default)]`) in Stage 2.4 (`0014_step24_whatsapp_ordering`).
  - [`create_customer_order_inner`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/commands.rs#L4688-L4706) defaults `source` via `input.source.as_deref().unwrap_or("WALK_IN")` and stores nullable `whatsapp_message_id`.
  - Supplying `source: None` and `whatsapp_message_id: None` in Rust struct literals matches newer test suites (`whatsapp_ordering_test.rs`, `order_notification_test.rs`) and preserves every test's original intent and default walk-in channel semantics.

### Issue 3 — `CreateCustomerOrderIpcInput` Test Initializer in `release_review_e2e_test.rs`
- **Location:** [`test_final_release_review_end_to_end_lifecycle`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/release_review_e2e_test.rs#L466-L483) (Part 8 — Customer Order)
- **Failure Observed Previously:** 1 compiler error (`error[E0063]: missing fields 'source' and 'whatsapp_message_id' in initializer of 'CreateCustomerOrderIpcInput'`).
- **Conclusion:** Same Stage 2.4 struct evolution; adding `source: None` and `whatsapp_message_id: None` restores compilation while preserving the entire 19-part E2E lifecycle and all assertions.

---

## 2. Exact Files Changed

Only the three in-scope Rust test files and this maintenance report were modified during this task:

1. [`apps/desktop/src-tauri/tests/hardening_stress_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/hardening_stress_test.rs)
2. [`apps/desktop/src-tauri/tests/customer_orders_ipc_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/customer_orders_ipc_test.rs)
3. [`apps/desktop/src-tauri/tests/release_review_e2e_test.rs`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/release_review_e2e_test.rs)
4. [`docs/architecture/maintenance-hardening-stress-test-report.md`](file:///c:/Users/adity/Merchant%20OS/docs/architecture/maintenance-hardening-stress-test-report.md) *(this report)*

**No production Rust code, frontend code, TypeScript contracts, database schemas, or database migrations were modified.**

---

## 3. Exact Corrections Applied

### 3.1 `apps/desktop/src-tauri/tests/hardening_stress_test.rs`
- *(From prior compilation-fix task, line 640–641)* Added `source: None` and `whatsapp_message_id: None` to the [`CreateCustomerOrderIpcInput`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/commands.rs#L1181-L1189) initializer in [`test_category_f_customer_orders_lifecycle_and_conversion`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/hardening_stress_test.rs#L615-L696).
- *(This task, lines 1060–1063)* Updated [`test_category_n_sqlite_integrity_and_foreign_keys`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/hardening_stress_test.rs#L1039-L1069) table-count expectation from `26` to `27` and added an explicit assertion that `"notifications"` is present, while keeping `PRAGMA integrity_check` and `PRAGMA foreign_key_check` completely intact:

```diff
-        // 3. Exactly 26 foundational tables exist
+        // 3. Exactly 27 baseline desktop tables exist (26 V1 foundational tables + Stage 2.5 `notifications` table)
         let all_tables = desktop_lib::db::migration::get_all_tables(conn)?;
-        assert_eq!(all_tables.len(), 26, "Expected exactly 26 V1 foundational tables, found {}", all_tables.len());
+        assert_eq!(all_tables.len(), 27, "Expected exactly 27 baseline tables (26 V1 foundational + notifications), found {}", all_tables.len());
+        assert!(all_tables.iter().any(|t| t == "notifications"), "Expected Stage 2.5 notifications table to exist");
```

### 3.2 `apps/desktop/src-tauri/tests/customer_orders_ipc_test.rs`
- Added `source: None,` and `whatsapp_message_id: None,` (`+46` lines, `-0` lines) to all 23 [`CreateCustomerOrderIpcInput`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/commands.rs#L1181-L1189) struct literals across `test_01`, `test_02`, and `test_04` through `test_23` (including both `input_a` and `input_b` in `test_11`). No test assertions or scenarios were altered or weakened.

### 3.3 `apps/desktop/src-tauri/tests/release_review_e2e_test.rs`
- Added `source: None,` and `whatsapp_message_id: None,` (`+2` lines, `-0` lines) to `order_input` in [`test_final_release_review_end_to_end_lifecycle`](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/tests/release_review_e2e_test.rs#L466-L483). All 19 lifecycle parts and assertions remain intact.

---

## 4. Verification Results

*(Compilation results are strictly separated from executed test results.)*

### 4.1 Compilation & Check Results

| Command | Exit Code | Observed Result |
|---|---:|---|
| `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --no-run` | `0` | **Passed.** Every Rust library, binary, and integration test target in `apps/desktop/src-tauri` compiled cleanly (only pre-existing MinGW `.rsrc` linker warnings and pre-existing unused-variable warnings in untouched test files). |
| `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --bins` | `0` | **Passed.** Binary targets (`desktop`, `merchant-os-cloud`) checked cleanly with zero errors. |

### 4.2 Individual Test Execution Results

| Command | Test Target | Passed | Failed | Ignored | Duration |
|---|---|---:|---:|---:|---:|
| `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test hardening_stress_test` | `hardening_stress_test` | 13 | 0 | 0 | 16.68s |
| `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test customer_orders_ipc_test` | `customer_orders_ipc_test` | 23 | 0 | 0 | 12.98s |
| `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test release_review_e2e_test` | `release_review_e2e_test` | 1 | 0 | 0 | 5.62s |
| `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test whatsapp_ordering_test --test order_notification_test` | `order_notification_test` | 14 | 0 | 0 | 12.55s |
| *(same invocation)* | `whatsapp_ordering_test` | 19 | 0 | 0 | 8.88s |

**Total executed in this verification pass:** **70 passed, 0 failed, 0 ignored** across 5 executed integration test suites.

---

## 5. Remaining Compilation or Test Failures

- **Rust compilation (`cargo test --no-run` and `cargo check --bins`):** **0 remaining compilation errors.**
- **Executed test targets above:** **0 remaining failures.**
- **Scope note:** Other Rust integration test suites outside the 5 executed suites above were compiled (`--no-run`) but not executed in this maintenance task, so no runtime pass claims are made for unexecuted suites.

---

## 6. Final Git Status, Diff Summary, and Safety Confirmations

- **Active Branch:** `main`
- **Staged Changes (`git diff --cached --name-only`):** None (nothing staged, committed, pushed, or tagged)
- **Diff Summary for Task-Modified Tracked Test Files:**
  - `apps/desktop/src-tauri/tests/customer_orders_ipc_test.rs`: `+46 / -0`
  - `apps/desktop/src-tauri/tests/hardening_stress_test.rs`: `+7 / -2` *(includes `+2` from prior compilation fix and `+3 / -2` from Issue 1)*
  - `apps/desktop/src-tauri/tests/release_review_e2e_test.rs`: `+2 / -0`
- **Production Code & Migrations Confirmation:** Zero modifications to production Rust backend, frontend code, shared contracts, database schemas, or database migrations; all prior user modifications and untracked files preserved intact.
- **Frozen `v0.1.0` Confirmation:** `git rev-parse v0.1.0` remains unchanged at `e247206cfbd306db1614848388d47b7140509bc4`.
