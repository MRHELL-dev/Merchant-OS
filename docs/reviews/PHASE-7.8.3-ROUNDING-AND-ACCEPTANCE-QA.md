# Phase 7.8.3 · Final Rounding Correction & Acceptance QA

Status: **PARTIALLY VERIFIED** — **F23** (fractional multi-sale-line COGS rounding discrepancy) is reproduced, fixed, and verified across the complete **1,062-test** Rust regression suite (`0 failed, 0 ignored`), frontend checks (`36/36`), and a fresh Android ARM64 debug APK build. Interactive post-login Android (**F16**) and Windows Tauri (**F17**) GUI walkthroughs remain pending.

No Git staging, commits, or pushes were performed. Neither `merchant_os.db` nor `dev_merchant_os.db` was modified.

## F23 — Fractional Cost Rounding Discrepancy

- **Root cause:** `SaleProductCostPool::Uniform` aggregated `total_qty_millie` across multiple original sale lines and recalculated returned COGS with `calculate_line_total(cum_qty, unit_cost_cents)` rather than preserving the sum of individually rounded original sale-line costs (`51 + 51 = 102` vs `calculate_line_total(1000, 101) = 101`).
- **Failing reproduction before fix:** `test_19_f23_fractional_multi_sale_line_cost_reconciliation` failed with:
  `assertion left == right failed: left: Some(101), right: Some(102)`.
- **Fix ([reports.rs](file:///c:/Users/adity/Merchant%20OS/apps/desktop/src-tauri/src/reports.rs)):**
  - Added `total_recognized_cost_cents` to `SaleProductCostPool::Uniform`, summing each original sale line's `calculate_line_total(qty, cost)` individually with checked integer arithmetic.
  - Added `allocate_cumulative_cost(cum_qty_millie, total_qty_millie, total_recognized_cost_cents)` using pure `i128` round-half-up integer arithmetic (zero floats) so telescoping partial returns sum identically to `total_recognized_cost_cents`.
  - Conflicting historical unit costs across original lines remain `SaleProductCostPool::AmbiguousOrMissing`.
- **Passing after fix:** `gross_cogs_cents = Some(102)`, `returned_cogs_cents = Some(102)`, `net_cogs_cents = Some(0)`, `has_reliable_cost = true`.

## Regression Test Evidence

| Test | Purpose | Result |
|---|---|---|
| `test_19_f23_fractional_multi_sale_line_cost_reconciliation` | Exact F23 repro (`2 × 500 @ 101`, return `250 + 750`) | **Pass** (`102 / 102 / 0`) |
| `test_20_f23_three_orig_lines_and_cross_date_partial_returns` | `3 × 500 @ 101 = 153`, returned across Oct 5/6/7 | **Pass** (`153 / 153 / 0`) |
| `test_21_f23_single_full_return_on_two_orig_lines` | `2 × 500 @ 101`, single `1000` return line | **Pass** (`102 / 102 / 0`) |
| `test_22_f23_conflicting_unit_costs_remain_ambiguous` | Original lines with `100` vs `101` cost | **Pass** (`hasReliableCost = false`, `None`) |

## Build & Test Summary

| Check | Result |
|---|---|
| `cargo test --test reports_analytics_test` | **22 passed, 0 failed** (1,000-tx: `78 ms`, 10,000-tx w/ comparison: `583 ms`) |
| `cargo test --test daily_report_test` | **14 passed, 0 failed** |
| Full Rust suite (`cargo test --no-fail-fast`) | **1,062 passed, 0 failed, 0 ignored** (exit 0) |
| `npm.cmd --workspace=@merchant-os/desktop run typecheck` | Exit 0 |
| `npm.cmd test` | **36 passed, 0 failed** (10 admin-portal + 26 `@merchant-os/tests`) |
| `git diff --check` | Exit 0 |
| Android ARM64 debug APK build | Exit 0 |

## Final Android Debug APK

- **Path:** `C:\Users\adity\Merchant OS\apps\desktop\src-tauri\gen\android\app\build\outputs\apk\universal\debug\app-universal-debug.apk`
- **Timestamp:** `2026-12-26T13:17:50.2093425+05:30`
- **Size:** `366,525,470` bytes
- **SHA-256:** `E6B19F3AF2E62A6987FF3E7B71AECB454E50B76C488E5EDF94F79F2524970E48`
- **Package ID:** `com.merchantos.desktop`

## Database Safety

- `dev_merchant_os.db`: 4,096 bytes (`9/20/2026 1:36:18 PM`), WAL untouched (`12/7/2026`).
- `merchant_os.db`: 794,624 bytes (`12/1/2026 8:12:48 PM`), WAL untouched (`12/15/2026`).

## Remaining Limitations

- **F16 (Android interactive QA):** Post-login interactive walkthrough on emulator/physical Android device remains pending.
- **F17 (Windows desktop interactive QA):** Post-login interactive Tauri Windows walkthrough with isolated `MERCHANT_OS_DB_PATH` remains pending.
- **Physical Android device:** Not connected; pending hardware verification.
- **Pre-existing linker warning:** Windows MinGW emits `.rsrc merge failure: multiple non-default manifests` on desktop test/bin targets.
