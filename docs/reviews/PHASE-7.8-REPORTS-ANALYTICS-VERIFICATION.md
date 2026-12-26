# Phase 7.8 · Reports & Analytics

Reviewed against `f342763` on Windows (`main` branch). The Android target was the dedicated `MerchantOS77_QA` API 37 emulator (`emulator-5554`). All tests used in-memory or disposable temporary SQLite databases. No production migration or merchant database (`merchant_os.db` / `dev_merchant_os.db`) was modified.

## Findings and fixes

| Priority | Finding | Change and verification |
|---|---|---|
| High | `get_daily_report_with_tz_inner` validated day bounds with `1..=31`, accepting impossible dates like `2026-02-29` and `2026-04-31`. | Added shared `parse_and_validate_ymd` in `apps/desktop/src-tauri/src/db/time.rs` with strict Gregorian leap-year and per-month validation, enforced in both `get_daily_report_with_tz_inner` and `get_reports_analytics_with_tz_inner`. |
| High | `days_to_ymd` in `src/db/time.rs` used incorrect civil-from-days constants (`1024` / `142401`), panicking with subtraction overflow on leap day `2024-02-29`. | Corrected `days_to_ymd` to `yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365`; verified via `2024-02-29` leap-year test. |
| High | Reporting only supported a single-day modal (`DailyReportDto`) with no date-range workspace, no operating expenses (Phase 7.7), no purchases/supplier settlements/supplier returns, no period comparison, and no cash-movement reconciliation. | Implemented `apps/desktop/src-tauri/src/reports.rs` (`get_reports_analytics` IPC command), shared contracts in `shared/src/contracts/dashboard.ts`, `reportsService.getReportsAnalytics`, and `ReportsAnalyticsWorkspace.tsx` (`Reports` tab in `App.tsx`) with presets, custom date ranges, period comparison, and daily trend breakdown. |
| Medium | `fetchDailyReport` lacked a stale-request guard, and `handleLogout` / user changes did not clear cached daily/range report state. | Added `dailyReportRequestRef` and `reportsRequestRef` request counters plus `clearReportsSession` wired into `useEffect(..., [currentUser])` and `handleLogout`. |
| Medium | `get_daily_report` truncated line COGS `(quantity * cost) / 1000` instead of round-half-up, and `expenses.expense_date` local strings (`YYYY-MM-DD HH:MM`) needed local-date preservation. | `reports.rs` uses `calculate_line_total` round-half-up for COGS and `resolve_expense_local_date` to preserve local merchant expense dates without shifting UTC offsets. |

## Financial & transaction integrity

- **Read-Only & RBAC:** `get_reports_analytics_with_tz_inner` enforces `AuthSession::get_identity()` and `AuthorizationService::authorize(..., PermissionKey::Reports)` and executes strictly read-only SQLite queries (verified via `PRAGMA data_version` invariance).
- **Integer Precision & Missing Cost Honesty:** All monetary totals use `i64` paise and quantities use `i64` milli-units (`1 unit = 1000`). When any sold or returned line item lacks historical cost (`cost_price_cents <= 0`), `hasReliableCost` is `false` and `grossProfitCents` / `operatingProfitCents` return `null` (`Unavailable` in UI) rather than guessing.
- **Cash Movement vs. Operating Profit:** Operating Profit (`Net Sales - Net COGS - Operating Expenses`) and Recorded Cash Movement (`Sale Payments + Khata Settlements - Purchase Payments - Supplier Settlements - Customer Cash Refunds - Expenses`) are reconciled independently and verified on both balanced and divergent-cashflow fixtures.

## Verification

| Check | Result |
|---|---|
| `@merchant-os/shared` build, desktop `typecheck`, workspace `npm run build` | Passed |
| Workspace JS tests (`npm test`) | 36 passed, 0 failed (10 admin-portal + 26 `@merchant-os/tests`) |
| `reports_analytics_test` (Rust integration + 2 reconciliation fixtures + 1k-txn benchmark) | 6 passed, 0 failed (1,000-tx report computed in 25 ms) |
| `daily_report_test` | 14 passed, 0 failed |
| Full Rust suite (`cargo test --no-fail-fast`) | 1,045 passed, 1 failed (`mobile_otp_auth_test` during parallel run; `mobile_otp_auth_test` passed 17/17 when re-run in isolation) |
| Windows `cargo check` & Android ARM64 `cargo check --lib --target aarch64-linux-android` | Passed |
| Android ARM64 debug APK build & offline emulator launch (`MerchantOS77_QA`, Wi-Fi/data disabled) | Built, installed, launched offline; initialized `/data/user/0/com.merchantos.desktop/dev_merchant_os.db` |
| Physical Android device | Pending |

## Debug artifact

- Local path: `apps/desktop/src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk`
- Size: `364,896,382` bytes
- SHA-256: `6188DDA8249E2C578A04CC32478C344CB65E09A405C18F4A1B6663C740B10347`

The APK is excluded from Git. Phase 7.9 covers Backup & Restore.
