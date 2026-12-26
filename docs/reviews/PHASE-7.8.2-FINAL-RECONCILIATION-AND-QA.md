# Phase 7.8.2 · Final Financial Reconciliation & QA

Status: **PARTIALLY VERIFIED** — All three newly reproduced financial defects (**F20**, **F21**, **F22**) are resolved and verified across the full **1,058-test** Rust regression suite, frontend typecheck/tests, and a fresh Android ARM64 debug APK build. Interactive post-login Android emulator/physical-device and Windows Tauri GUI walkthroughs (**F16**, **F17**) remain pending.

No Git staging, commits, or pushes were performed. Neither `merchant_os.db` nor `dev_merchant_os.db` was modified.

## Root Causes & Corrections (F20–F22)

| ID | Defect & Independent Reproduction | Root Cause | Correction | Before → After | Regression Tests |
|---|---|---|---|---|---|
| **F20** | Moving `p_s2` (₹100 UPI) to `2026-10-06T11:00:00Z` produced Oct 5 movement `17500` (trend `7500`) and Oct 6 movement `0`. | `reports.rs` selected `CUSTOMER_SALE`, `PURCHASE_PAYMENT`, and `CUSTOMER_RETURN_REFUND` payments by invoice ID in range rather than payment event date (`payments.created_at`). | Changed all three payment loops to filter strictly by `timestamp_to_local_date(p.created_at, tz_offset_minutes)` in `[start_date, end_date]`. Legacy fallback compares `paid_amount_cents` against **all-time** recorded payments so cross-date payments are never double-counted. | Oct 5: `17500 → 7500`<br>Oct 6: `0 → 10000`<br>Oct 5..6: `17500` (trend sum matches) | `test_14_f20_cross_date_payment_reconciliation`<br>`test_18_f20_purchase_and_refund_cross_date_no_double_fallback` |
| **F21** | Updating `ret_c1.total_amount_cents = 30000` (items sum `15000`) still returned `has_reliable_cost = true`, `operating_profit_cents = Some(2500)`. | Customer return completeness check verified `item_count == 0` only, omitting `line_sum != header_total`. | Added `return_item_total_by_ret` tracking with checked addition; any mismatch between `returns.total_amount_cents` and summed `return_items.total_cents` sets `has_reliable_cost = false`, increments `incomplete_records_count`, adds a clear reason, and returns `None` for derived profitability. | `hasReliableCost: true → false`<br>`operatingProfit: Some(2500) → None` | `test_15_f21_return_header_item_mismatch_invalidates_profitability` |
| **F22** | Splitting `ret_c1` (`prod_a`, qty `1000`) into `ri_c1` (`250`) + `ri_c2` (`750`) overcounted returned COGS as `15000` instead of `10000`. | `return_cumulative_qty` was keyed by `(ret_id, prod_id)`, causing the second line to overwrite the first line's `(before, after)` range and double-apply `(250, 1000)`. | Keyed `return_cumulative_qty_by_item` by unique `return_items.id` (`ri.id`) ordered deterministically by `(r.created_at, r.id, ri.id)`. | Returned COGS: `15000 → 10000`<br>Net COGS: `50000`<br>Op Profit: `17500` | `test_16_f22_split_return_lines_same_product_no_overcounting`<br>`test_17_f22_three_split_lines_rounding_101_paise_full_reversal` |

## Verification Summary

| Check | Result |
|---|---|
| `cargo test --test reports_analytics_test` | **18 passed, 0 failed** (1,000-tx: 74 ms, 10,000-tx w/ comparison: 474 ms) |
| `cargo test --test daily_report_test` | **14 passed, 0 failed** |
| Full Rust suite (`cargo test --no-fail-fast`) | **1,058 passed, 0 failed, 0 ignored** (exit 0) |
| `npm.cmd --workspace=@merchant-os/desktop run typecheck` | Exit 0 |
| `npm.cmd test` | **36 passed, 0 failed** (10 admin-portal + 26 `@merchant-os/tests`) |
| `git diff --check` | Exit 0 (0 whitespace issues) |
| Android ARM64 debug APK build | Exit 0 |

## Final Android Debug APK

- **Path:** `C:\Users\adity\Merchant OS\apps\desktop\src-tauri\gen\android\app\build\outputs\apk\universal\debug\app-universal-debug.apk`
- **Timestamp:** `2026-12-26T12:44:49.2006757+05:30`
- **Size:** `366,403,430` bytes
- **SHA-256:** `EE205A329C68DE2A9051E6601994F167E877054FD8B759F93959F6CFCD2223C4`
- **Package ID:** `com.merchantos.desktop`

## Database Safety

- `dev_merchant_os.db`: 4,096 bytes (`9/20/2026 1:36:18 PM`), WAL untouched (`12/7/2026`).
- `merchant_os.db`: 794,624 bytes (`12/1/2026 8:12:48 PM`), WAL untouched (`12/15/2026`).

## Remaining Limitations

- **F16 (Android interactive QA):** Post-login interactive walkthrough on emulator/physical Android device remains pending.
- **F17 (Windows desktop interactive QA):** Post-login interactive Tauri Windows walkthrough with isolated `MERCHANT_OS_DB_PATH` remains pending.
- **Physical Android device:** Not connected; pending hardware verification.
- **Existing linker warning:** Windows MinGW emits the pre-existing `.rsrc merge failure: multiple non-default manifests` warning on desktop test/bin targets.
