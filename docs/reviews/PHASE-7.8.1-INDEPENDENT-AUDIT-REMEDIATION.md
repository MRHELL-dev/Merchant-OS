# Phase 7.8.1 · Independent Audit Remediation

Status: **IMPLEMENTED — CORRECTIVE VERIFICATION PENDING** (pending interactive post-login Android emulator & Windows GUI walkthroughs and physical-device verification; Phase 7.9 remains pending).

Reviewed against published baseline `f342763` (`main` branch). No Git commits, staging, or pushes were performed. Neither `merchant_os.db` nor `dev_merchant_os.db` was modified.

## Findings Closure Matrix (F01–F19)

| ID | Original Defect | Root Cause | Modified Files & Functions | Correction & Verification | Status |
|---|---|---|---|---|---|
| F01 | Historical cost fallback corrupted profit (₹175 → ₹275 after catalog cost edit) | `reports.rs` fell back to `products.cost_price_cents` for standalone/unmatched returns and used `LIMIT 1` | `apps/desktop/src-tauri/src/reports.rs` (`compute_period_analytics`, `SaleProductCostPool`) | Removed catalog cost fallback; batch-loads all `sale_items` and prior `return_items`; marks conflicting/missing/standalone/invalid-ref returns unreliable (`None` profit, `hasReliableCost: false`). Verified by `test_07_f01_standalone_return_no_catalog_cost_mutation`. | **Closed** |
| F02 | Daily vs range COGS divergence (40050 vs 40051 paise) | `commands.rs::get_daily_report_with_tz_inner` truncated `(qty * cost) / 1000` | `commands.rs`, `reports.rs` | Unified both onto `db::math::calculate_line_total` round-half-up; added cumulative rounding for partial returns (`c_after - c_before`) to eliminate drift. Verified by `test_08_f02_daily_and_range_rounding_parity_500milli_x_101paise`. | **Closed** |
| F03 | Missing `sale_items` still claimed `hasReliableCost = true` | Only returned item rows were validated; `INNER JOIN products` could drop rows; `.unwrap_or(0)` hid snapshot errors | `reports.rs`, `commands.rs` | Switched to `LEFT JOIN products`; validates every sale/return header has item rows and matching totals; propagates explicit `unreliabilityReasons` and `incompleteRecordsCount`; replaced `.unwrap_or(0)` with `?`. Verified by `test_09_f03_missing_sale_items_invalidates_profitability`. | **Closed** |
| F04 | Unknown-method expenses subtracted from cash-only movement (₹275 vs ₹350) | `cash_only_outflows_cents` assumed Phase 7.7 expenses were paid in cash | `reports.rs`, `shared/src/contracts/dashboard.ts`, `ReportsAnalyticsWorkspace.tsx` | Separated `confirmedCashInflowsCents`, `confirmedCashOutflowsCents`, `confirmedNonCashInflowsCents`, `confirmedNonCashOutflowsCents`, `unclassifiedInflowsCents`, `unclassifiedOutflowsCents`, and `isCashClassificationComplete`. Expenses are classified as Unclassified Outflows. Verified by updated `test_02` (known cash ₹350, unclassified ₹75). | **Closed** |
| F05 | Stale report data shown during errors, loading, or invalid date filters | `fetchReportsAnalytics` retained prior data on error/reload; date handlers didn't clear on invalid range | `apps/desktop/src/App.tsx`, `ReportsAnalyticsWorkspace.tsx` | Clears `reportsAnalyticsData` on reload, error, or invalid filter; disables Refresh when invalid; shows explicit validation banner; invalidates `dailyReportRequestRef` on modal close. | **Closed (automated typecheck/build; interactive UI pending)** |
| F06 | Permission revocation & logout data isolation | `clearReportsSession` only watched `currentUser`, not `currentUserPermissions` | `apps/desktop/src/App.tsx` | Added `currentUserPermissions` dependency to `clearReportsSession`, cleared expense drill-down state & refs on logout/session change, and preserved backend RBAC. | **Closed (automated; interactive pending)** |
| F07 | Mixed measurement units aggregated into one number (`total_items_sold_millie`) | Single scalar sum across incompatible units | `reports.rs`, `commands.rs`, `dashboard.ts`, `ReportsAnalyticsWorkspace.tsx`, `App.tsx` | Added `normalize_report_unit` and `soldQuantitiesByUnit: UnitQuantitySummaryDto[]` to both Daily and Range DTOs and rendered unit-grouped totals in UI. | **Closed** |
| F08 | Missing `Top by Gross Profit` product ranking | Only qty/revenue/low-velocity existed | `reports.rs`, `dashboard.ts`, `ReportsAnalyticsWorkspace.tsx` | Added `topByGrossProfit` (excluding unreliable-cost products) and `unreliableCostProductsCount` plus `Top by Profit` tab. | **Closed** |
| F09 | Comparison period dates not shown clearly | Comparison banner lacked explicit date ranges | `ReportsAnalyticsWorkspace.tsx` | Added explicit `Current period` / `Compared to (equal-length preceding period)` banner and guarded `null` profitability deltas. | **Closed** |
| F10 | Supplier return debt reduction vs refund classification | Missing `supplier_ledger` `RETURN_DEBIT` lookup | `reports.rs`, `dashboard.ts`, `ReportsAnalyticsWorkspace.tsx` | Added `supplierReturnPayableReductionCents` (from `supplier_ledger RETURN_DEBIT`) and `supplierRefundsReceivedCents` (`0`, never fabricated). | **Closed** |
| F11 | Missing purchase payment status breakdown | Only aggregate purchase counts existed | `reports.rs`, `dashboard.ts`, `ReportsAnalyticsWorkspace.tsx` | Added `fullyPaidPurchasesCount`, `partiallyPaidPurchasesCount`, and `creditPurchasesCount`. | **Closed** |
| F12 | Missing authorized expense drill-down | Only category summary existed | `reports.rs`, `commands.rs`, `lib.rs`, `reports.service.ts`, `ReportsAnalyticsWorkspace.tsx` | Added `get_report_expense_details` enforcing **both** `REPORTS` and `EXPENSES` permissions, bounded to 200 rows. Verified by `test_11_f08_f12_profit_ranking_and_expense_drilldown_rbac`. | **Closed** |
| F13 | N+1 historical cost lookups & unchecked arithmetic | Per-row SQLite query inside return loop; unchecked `+=`/`-=` | `reports.rs` | Replaced N+1 loop with batched `IN (...)` lookups; wrapped read queries in `TransactionBehavior::Deferred` snapshot; used `checked_add_i64`/`checked_sub_i64` throughout. | **Closed** |
| F14 | Missing 10,000-transaction benchmark | Only 1,000-tx test existed | `reports_analytics_test.rs` | Added `test_13_f14_performance_10000_transactions` (10,000 sales + items + payments across >25 SQLite chunks with comparison enabled): completed in **392 ms** (1,000-tx: **33 ms**). | **Closed** |
| F15 | Read-only check relied only on `PRAGMA data_version` | Same-connection `data_version` does not catch self-writes | `reports_analytics_test.rs` | Added `test_12_f15_strict_readonly_pragma_query_only` executing both `get_daily_report_with_tz_inner` and `get_reports_analytics_with_tz_inner` under `PRAGMA query_only = ON`. | **Closed** |
| F16 | Android interactive Reports walkthrough | Previous check verified launch/Sign In only | — | Rebuilt final Android debug APK cleanly; full post-login interactive Reports walkthrough on emulator/physical device remains **Pending**. | **Pending** |
| F17 | Windows interactive Tauri Reports walkthrough | Previous check verified compile/tests only | — | Windows `cargo check` and all 1,053 Rust tests passed; live GUI walkthrough with `MERCHANT_OS_DB_PATH` remains **Pending**. | **Pending** |
| F18 | Prior full Rust suite had 1 failure (`mobile_otp_auth_test`) | Parallel CPU contention during emulator run | — | Re-ran complete `cargo test --no-fail-fast`: **1,053 passed, 0 failed, 0 ignored** (exit code 0). | **Closed** |
| F19 | Phase 7.8 documentation overstated verification status | Status marked `Complete` before interactive audit | `README.md`, `ROADMAP.md`, `FEATURES.md`, `PHASE-7.8-REPORTS-ANALYTICS-VERIFICATION.md`, `PHASE-7.8.1-INDEPENDENT-AUDIT-REMEDIATION.md` | Corrected status to **IMPLEMENTED — CORRECTIVE VERIFICATION PENDING** and recorded exact evidence and limitations. | **Closed** |

## Mandatory Financial Reconciliation Fixtures

| Fixture | Key Assertions | Result |
|---|---|---|
| Day A (`test_02`) | Gross ₹900, Returns ₹150, Net Sales ₹750, Gross COGS ₹600, Returned COGS ₹100, Op Profit ₹175, Total In ₹750, Total Out ₹575, Net Movement ₹175, **Known Cash ₹350**, **Unclassified Expense ₹75** | **Pass** |
| Controlled ₹10,000 (`test_10` #1) | Net Sales ₹9,000, Net COGS ₹5,400, Gross Profit ₹3,600 (40.0% margin, ~66.67% markup), Op Result ₹3,100, Inflows ₹7,800, Outflows ₹4,700, Net Movement ₹3,100 | **Pass** |
| Controlled ₹10,000 w/ ₹4,000 purchase paid (`test_10` #2) | Gross Profit ₹3,600, Op Result ₹3,100, Net Movement ₹1,600 | **Pass** |
| Standalone return w/ catalog cost mutation (`test_07`) | Cost ₹100→₹200, Price ₹150→₹300: `hasReliableCost = false`, `operatingProfit = None`, Net Sales unchanged | **Pass** |
| Fractional 500 milli × 101 paise + 2×250 milli returns (`test_08`) | Daily COGS == Range COGS == **51 paise**, Returned COGS == **51 paise**, Net COGS == **0**, zero drift | **Pass** |
| Missing `sale_items` header (`test_09`) | `hasReliableCost = false`, `grossProfit = None`, `operatingProfit = None`, `incompleteRecordsCount = 1`, revenue ₹500 preserved | **Pass** |

## Automated Build & Test Summary

| Command | Result |
|---|---|
| `npm.cmd run build --workspace=@merchant-os/shared` | Exit 0 |
| `npm.cmd --workspace=@merchant-os/desktop run typecheck` | Exit 0 |
| `npm.cmd run typecheck` (all 5 workspaces) | Exit 0 |
| `npm.cmd run build` (all 5 workspaces) | Exit 0 |
| `npm.cmd test` | 36 passed, 0 failed (10 admin-portal + 26 `@merchant-os/tests`) |
| `cargo test --test reports_analytics_test` | 13 passed, 0 failed (1k: 33 ms, 10k w/ comparison: 392 ms) |
| `cargo test --test daily_report_test` | 14 passed, 0 failed |
| `cargo test --test dashboard_test` | 13 passed, 0 failed |
| `cargo test --test expenses_test` | 17 passed, 0 failed |
| `cargo test --test returns_ipc_test` | 29 passed, 0 failed |
| `cargo test --test unified_history_test` | 16 passed, 0 failed |
| `cargo test --no-fail-fast` (full suite) | **1,053 passed, 0 failed, 0 ignored** (exit 0) |
| Windows `cargo check` & Android ARM64 `cargo check --lib --target aarch64-linux-android` | Exit 0 |
| `npm.cmd --workspace=@merchant-os/desktop run tauri -- android build --debug --target aarch64 --apk --ci` | Exit 0 |

## Final Android Debug APK

- Path: `C:\Users\adity\Merchant OS\apps\desktop\src-tauri\gen\android\app\build\outputs\apk\universal\debug\app-universal-debug.apk`
- Timestamp: `2026-12-25T22:16:46.7968571+05:30`
- Size: `366,597,118` bytes
- SHA-256: `EE8251DB0FA68A1402973D1CCD911F1FCD0731D3C2D5BE388846FF032285495C`
