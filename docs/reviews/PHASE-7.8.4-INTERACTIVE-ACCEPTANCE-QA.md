# Phase 7.8.4 · Interactive Acceptance Testing & Release Readiness

Status: **VERIFIED (Emulator + Windows Native Tauri; Physical Android Device Not Connected)** — Both **F16 (Android interactive acceptance QA)** and **F17 (Windows native Tauri interactive acceptance QA)** were executed live against isolated disposable SQLite databases using real authenticated Tauri IPC and real WebView rendering. Every financial metric reconciled to the exact paise against independent calculations across both platforms.

No application source code was modified in Phase 7.8.4, preserving the independently reviewed Phase 7.8.3 financial engine and verified APK checksum. No Git staging, commits, or pushes were performed. Neither `merchant_os.db` nor `dev_merchant_os.db` was modified.

## Environments Tested

| Platform | Runtime / Build | Isolation |
|---|---|---|
| **Android Emulator (F16)** | AVD `MerchantOS77_QA` (`emulator-5554`), API 37, `x86_64,arm64-v8a`, APK `com.merchantos.desktop` (debug universal) | `pm clear com.merchantos.desktop`, Wi-Fi & mobile data disabled during QA; restored after QA |
| **Windows Native Tauri (F17)** | `C:\Users\adity\.cargo_target\debug\desktop.exe` (built cleanly from current working tree in 1m 33s; `900×651` WebView2) | `MERCHANT_OS_DB_PATH` → `scratch\win_qa_merchant.db`, `WEBVIEW2_USER_DATA_FOLDER` → `scratch\win_qa_wv2`, CDP port `9223` |
| **Physical Android Device** | None connected via ADB | **NOT RUN / BLOCKED** |

### Verified APK Metadata (Unchanged from Phase 7.8.3)

- **Path:** `C:\Users\adity\Merchant OS\apps\desktop\src-tauri\gen\android\app\build\outputs\apk\universal\debug\app-universal-debug.apk`
- **Timestamp:** `2026-12-26T13:17:50.2093425+05:30`
- **Size:** `366,525,470` bytes
- **SHA-256:** `E6B19F3AF2E62A6987FF3E7B71AECB454E50B76C488E5EDF94F79F2524970E48`
- **Package ID:** `com.merchantos.desktop`

## Shared Interactive QA Scenario (Executed on Both Android & Windows)

Seeded via real authenticated Tauri IPC (`create_product_batch`, `create_supplier_for_purchase`, `create_customer_for_sale`, `prepare_purchase`/`confirm_purchase`, `prepare_sale`/`confirm_sale`, `prepare_customer_payment`/`confirm_customer_payment`, `prepare_supplier_payment`/`confirm_supplier_payment`, `prepare_expense`/`confirm_expense`, `prepare_customer_return`/`confirm_customer_return`, `create_employee`, `grant_permission`):

- Product: `QA Rice 1kg` (`PACKAGED`, `kg`, cost ₹100.00, sell ₹150.00, min stock `2 kg`)
- Purchase: `10 kg @ ₹100.00 = ₹1,000.00` (paid ₹600.00 Cash, credit ₹400.00)
- Sales: Cash `2 kg = ₹300.00`, UPI `2 kg = ₹300.00`, Credit `2 kg = ₹300.00`
- Payments: Customer payment `₹100.00 Cash`, Supplier payment `₹200.00 Cash`
- Expense: `₹50.00 UTILITIES` (`QA Electricity`, note `QA meter bill`, `14:00`)
- Linked Customer Return: `1 kg` from Cash sale = `₹150.00 Cash refund`
- Restricted Employee: `qa_clerk` (Android) / `qa_win_clerk` (Windows) with `REPORTS` permission only (no `EXPENSES`)

### Independent Calculation vs. Displayed UI (Android & Windows)

| Metric | Expected | Android Actual | Windows Actual | Status |
|---|---|---|---|---|
| Gross Sales (3 bills) | `₹900.00` | `₹900.00` | `₹900.00` | **PASS** |
| Paid at Sale / Credit Extended | `₹600.00 / ₹300.00` | `₹600.00 / ₹300.00` | `₹600.00 / ₹300.00` | **PASS** |
| Average Bill Value | `₹300.00` | `₹300.00` | `₹300.00` | **PASS** |
| Sold Quantities by Unit | `6 kg` | `6 kg` | `6 kg` | **PASS** |
| Customer Returns (1 linked) | `−₹150.00` (`₹0.00` debt / `₹150.00` cash) | `−₹150.00` (`₹0.00 / ₹150.00`) | `−₹150.00` (`₹0.00 / ₹150.00`) | **PASS** |
| Net Sales | `₹750.00` | `₹750.00` | `₹750.00` | **PASS** |
| Gross / Returned / Net COGS | `₹600.00 / −₹100.00 / ₹500.00` | `₹600.00 / −₹100.00 / ₹500.00` | `₹600.00 / −₹100.00 / ₹500.00` | **PASS** |
| Gross Profit (Margin / Markup) | `₹250.00` (`33.3% / 50.0%`) | `₹250.00` (`33.3% / 50.0%`) | `₹250.00` (`33.3% / 50.0%`) | **PASS** |
| Operating Expenses | `₹50.00` (1 voucher / 1 category) | `₹50.00` | `₹50.00` | **PASS** |
| Operating Profit | `₹200.00` | `₹200.00` | `₹200.00` | **PASS** |
| Confirmed Cash In / Out | `₹400.00 / ₹950.00` | `₹400.00 / ₹950.00` | `₹400.00 / ₹950.00` | **PASS** |
| Known Cash Movement (Cash Only) | `−₹550.00` (`Cash Incomplete`) | `−₹550.00` (`Cash Incomplete`) | `−₹550.00` (`Cash Incomplete`) | **PASS** |
| Non-Cash In / Out | `₹300.00 / ₹0.00` | `₹300.00 / ₹0.00` | `₹300.00 / ₹0.00` | **PASS** |
| Unclassified In / Out | `₹0.00 / ₹50.00` | `₹0.00 / ₹50.00` | `₹0.00 / ₹50.00` | **PASS** |
| Total Outflows | `−₹1,000.00` | `−₹1,000.00` | `−₹1,000.00` | **PASS** |
| Net Recorded Movement (All Channels) | `−₹300.00` (`In ₹700.00 • Out ₹1,000.00`) | `−₹300.00` | `−₹300.00` | **PASS** |
| Purchases (Status Paid/Partial/Credit) | `₹1,000.00` (`0 / 1 / 0`) | `₹1,000.00` (`0 / 1 / 0`) | `₹1,000.00` (`0 / 1 / 0`) | **PASS** |
| Supplier Dues Settled / Total Outflows | `₹200.00 / ₹800.00` | `₹200.00 / ₹800.00` | `₹200.00 / ₹800.00` | **PASS** |
| Live Receivables / Payables / Net | `₹200.00 / ₹200.00 / +₹0.00` | `₹200.00 / ₹200.00 / +₹0.00` | `₹200.00 / ₹200.00 / +₹0.00` | **PASS** |
| Expense Drill-Down Row | `QA Electricity`, `2026-12-26 14:00`, `₹50.00` | Matched (`qa_admin`) | Matched (`qa_win_admin`) | **PASS** |
| Top by Profit (`QA Rice 1kg`) | Stock `5 kg`, Sold `5 kg`, Rev `₹750.00`, GP `₹250.00`, `33.3%` | Matched | Matched | **PASS** |

## Complete Interactive Acceptance Matrix

| Check | Android Emulator (F16) | Windows Native Tauri (F17) |
|---|---|---|
| Fresh offline onboarding + Free Tier activation | **PASS** (after 1 relaunch — see note #1) | **PASS** |
| Empty Reports zero state | **PASS** | **PASS** |
| Presets (`today`, `yesterday`, `last7`, `last30`, `thisMonth`, `prevMonth`) | **PASS** | **PASS** |
| Comparison period toggle (`2026-12-25 – 2026-12-25`) | **PASS** | **PASS** |
| Invalid reversed date range (`2026-12-28` > `2026-12-20`) | **PASS** (error banner, Refresh disabled, no stale KPIs) | **PASS** (error banner, Refresh disabled, no stale KPIs) |
| `Reset` restores Today | **PASS** | **PASS** |
| `11 PM Daily Report` modal open/close | **PASS** | **PASS** |
| Live seeded scenario reconciliation (all cards + drill-down + Top by Profit) | **PASS** | **PASS** |
| Page-level horizontal overflow | **PASS** (`392dp`: `sw=392`, real `360dp`: `sw=360`, landscape `801×344`: `sw=801`) | **PASS** (`900×651`: `sw=900, cw=900`) |
| Logout clears Reports view & invalidates session IPC | **PASS** (`Unauthenticated: No active user session`) | **PASS** (`Unauthenticated: No active user session`) |
| Restricted employee RBAC (`REPORTS` only, no `EXPENSES`) | **PASS** (drill-down button hidden; IPC denied) | **PASS** (drill-down button hidden; IPC denied) |
| Cold restart persistence | **PASS** (`₹750.00 / ₹200.00 / ₹50.00 / −₹300.00`) | **PASS** (`₹750.00 / ₹200.00 / ₹50.00 / −₹300.00`) |
| Physical Android device verification | **BLOCKED / NOT RUN** (no device connected) | N/A |

## Minor Non-Blocking Findings (Deferred Polish)

1. **Android first-launch-after-clear stall (known from Phase 7.7):** Immediately after `pm clear com.merchantos.desktop`, Rust logs `Database initialized at: "/data/user/0/com.merchantos.desktop/dev_merchant_os.db"`, yet the WebView stayed on `"Initializing sovereign database..."` until one `force-stop` + relaunch. Subsequent cold restarts booted immediately.
2. **Singular/plural grammar:** `Daily Breakdown (1 days)` renders in `ReportsAnalyticsWorkspace.tsx` (line 984) instead of `(1 day)` when `dailyTrend.length === 1`.
3. **Refresh button icon spacing:** `↻Refresh` renders without whitespace between the glyph and label on both the Reports header button and the `11 PM Daily Report` modal button.
4. **Restricted employee background notification polling:** Logging in as a `REPORTS`-only user (`qa_clerk` / `qa_win_clerk`) logs two console errors from the background order notification poller: `Unauthorized: Viewing order notifications requires 'CUSTOMER_ORDERS' or 'DASHBOARD' permission`. Reports itself renders and enforces RBAC cleanly.
5. **Narrow portrait table scrolling (expected behavior):** At `392dp`/`360dp`, rightmost columns of `Expense Categories`, `Product Performance`, and `Daily Breakdown` scroll horizontally inside `.reports-table-wrap`, while page-level width stays locked to the viewport (`sw === cw`).

## Screenshot Evidence

All screenshots are stored under `C:\Users\adity\.gemini\antigravity\brain\bec1754c-e27d-4cab-9f1f-e10032dc1772\scratch\`:

- **Android Emulator:** `android_03_reports_empty.png`, `android_04_invalid_date.png`, `android_05_daily_modal.png`, `android_06_reports_kpis.png`, `android_07_reports_cash_profit.png`, `android_08_expense_drilldown.png`, `android_real_360dp.png`, `android_real_landscape.png` (note: `android_09_360dp.png` and `android_10_landscape.png` had CDP emulation compositor artifacts and were superseded by the real density/rotation captures).
- **Windows Native Tauri:** `win_01_reports_empty.png`, `win_02_reports_populated.png`, `win_03_daily_modal.png`, `win_04_expense_drilldown.png`.

## Database & Repository Safety

- `dev_merchant_os.db`: `4,096` bytes (`9/20/2026 1:36:18 PM`), WAL untouched (`12/7/2026 11:05:37 PM`).
- `merchant_os.db`: `794,624` bytes (`12/1/2026 8:12:48 PM`), WAL untouched (`12/15/2026 1:45:24 AM`).
- Phase 7.8.3 test baseline remains unmodified and current: `1,062/1,062` Rust (`22/22` analytics, `14/14` daily report), `36/36` frontend, `typecheck` exit 0.
- Background QA daemons (`desktop.exe` and Vite dev server) were terminated after QA.
- **Release readiness:** Phase 7.8 is **ready for publication/commit** pending user approval (`"Push codes and commit the changes to my repo"`), with physical Android device smoke testing remaining tracked outside emulator verification.
