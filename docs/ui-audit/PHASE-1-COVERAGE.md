# Merchant OS — Phase 1 UI Coverage & Evidence Ledger

This ledger documents the exact inspection depth achieved in **Phase 1** for every gate, tab workspace, overlay surface, modal dialog (`40` total), extracted workspace/component, and sibling app (`apps/admin-portal`).

**Evidence Status Legend:**
- **Rendered + Screenshot Inspected (Chrome + CDP Mock):** Live DOM mounted via `@merchant-os/desktop` (`http://localhost:1420`) with read-only in-memory `window.__TAURI_INTERNALS__`, DOM overflow measured, and PNG screenshot viewed visually.
- **Rendered Plain Browser (No Tauri):** Observed live at `http://localhost:1420` without mock injection.
- **Source-Inspected Only:** Verified in `App.tsx`, `index.css`, or component `.tsx` files; NOT triggered/rendered in the Phase 1 browser session.

---

## 1. Pre-Auth, Gate & Overlay Surfaces

| Surface / Gate | Source Location | Verification Status | Viewports Checked | Key Finding |
| :--- | :--- | :--- | :--- | :--- |
| Mandatory Subscription Gate (No-Tauri Boot Error) | `App.tsx:4705-4825` | **Rendered Plain Browser** (`00_initial_1650x925.png`) | `1650×925` | Exposes raw `TypeError: Cannot read properties of undefined (reading 'invoke')` |
| `INITIALIZING` Splash | `App.tsx:4360-4410` | **Source-Inspected Only** | — | Not captured in mock session |
| `ERROR` Auth Recovery | `App.tsx:4410-4450` | **Source-Inspected Only** | — | Not captured in mock session |
| `FIRST_RUN_ADMIN_SETUP` | `App.tsx:4450-4550` | **Source-Inspected Only** | — | Not captured in mock session |
| `UNAUTHENTICATED` Sign-In | `App.tsx:4550-4705` | **Source-Inspected Only** | — | Not captured in mock session |
| Business Setup Onboarding (`showBusinessOnboarding`) | `App.tsx:4705-4760` | **Source-Inspected Only** | — | Not captured in mock session |
| Cloud Sync Dashboard (`surfaceView === "sync_dashboard"`) | `workspaces/SyncDashboard.tsx` + `ConflictCenter.tsx` | **Rendered + Screenshot Inspected** (`surface_sync_1650.png`) | `1650×925` | Dark theme coherent; exposes `"BUILD 06D"` badge (`ConflictCenter` tab source-only) |
| Platform Control Center (`surfaceView === "control_center"`) | `workspaces/ControlCenterWorkspace.tsx` | **Rendered + Screenshot Inspected** (`surface_control_center_1650.png`) | `1650×925` | Login card clean dark theme; post-login CC views source-only |

---

## 2. Primary Workspace Shell & All 17 Application Tabs

All 17 tabs were rendered live under the Chrome CDP read-only Tauri mock and measured across **all 7 viewports** (`1650×925`, `1366×768`, `1150×700`, `900×650`, `768×600`, `600×500`, `480×800`). Screenshots at `1650×925` were visually inspected for every tab (`tab_00`..`tab_16`), plus key mobile `480×800` frames (`tab_00`, `tab_02`).

| # | Tab Label (`activeTab`) | `App.tsx` Area | Verification Status | Observed State |
| :- | :--- | :--- | :--- | :--- |
| Shell | Top Header & 17-Tab Nav Bar | `L5325-5460` | **Rendered + Screenshot Inspected (All 7 widths)** | Horizontal overflow & scrollbar even at `1650×925` (`nav-tab-btn` right edge `1921px`) |
| 0 | **Dashboard** (`dashboard`) | `L5460-5850` | **Rendered + Screenshot Inspected** (`tab_00_*_1650.png`, `480x800.png`) | `3.00` pcs decimal bug (`formatUrgentStockValue`); `undefinedd` if days missing; `480px` 4-col KPI clipping + quick-action overflow |
| 1 | **Products** (`products`) | `L5850-6210` | **Rendered + Screenshot Inspected** (`tab_01_*_1650.png`) | Awkward centered toolbar/wrapping, `⚖️` icon clips right card edge, raw numeric `Unit` col (`150`); note `NaN` in screenshot was CDP fixture missing `currentStockMillie` |
| 2 | **Sales / POS** (`sales`) | `L6210-6600` | **Rendered + Screenshot Inspected** (`480x800.png` + DOM all 7 widths) | Quick cards clean (`Stock: 140`, `₹15.00 / piece`); `480px` search placeholder collides with `Add Item` button |
| 3 | **Purchases** (`purchases`) | `L6600-6935` | **Rendered + Screenshot Inspected** (`tab_03_*_1650.png`) | Cards show `Cost: ₹12.00 / 150` + stock pill `140 150`, `3 50` |
| 4 | **Suppliers** (`suppliers`) | `L6938-7200` | **Rendered + Screenshot Inspected** (`tab_04_*_1650.png`) | Right ledger overflows `items-table-container` (`504>328` desktop, `504>288` `1150px`, `504>396` `480px`); dark gradient vs light UI; borderless search input |
| 5 | **Expenses** (`expenses`) | `L7200-7430` | **Rendered + Screenshot Inspected** (`tab_05_*_1650.png`) | Low-contrast cream pills on dark banner; `aditya_admin` wraps mid-word; `"Showing 1 entries"`; `<=600px` `table-container` overflow (`653>516`, `653>396`) |
| 6 | **History** (`history`) | `L7435-7809` | **Rendered + Screenshot Inspected** (`tab_06_*_1650.png`) | Dark gradient KPI bar vs paper theme; borderless `.input-search`; unstyled `.table-responsive`; `View` opened broken transparent modal |
| 7 | **Customer Credits (Khata)** (`credits`) | `L7813-8150` | **Rendered + Screenshot Inspected** (`tab_07_*_1650.png`) | Borderless search input; shares `380px` `.purchase-layout-grid` right column layout (ledger detail inspected by source) |
| 8 | **Orders** (`orders`) | `L8150-8450` | **Rendered + Screenshot Inspected** (`tab_08_*_1650.png`) | Left list & empty right state clean; selected order detail formatting inspected in source (`L8311-8344`) |
| 9 | **Returns & Stock Reversal** (`returns`) | `L8450-8700` | **Rendered + Screenshot Inspected** (`tab_09_*_1650.png`) | Left list & empty right state clean; selected return detail formatting inspected in source (`L8612-8654`) |
| 10 | **Stock Adjustments** (`corrections`) | `L8700-8900` + `StockAdjustmentsAuditLog.tsx` | **Rendered + Screenshot Inspected** (`tab_10_*_1650.png`) | Clean across all 7 widths (previously remediated) |
| 11 | **Backups & Sync** (`backups`) | `L8900-9170` | **Rendered + Screenshot Inspected** (`tab_11_*_1650.png`) | Cards and catalog table clean across desktop/mobile |
| 12 | **AI Assistant** (`ai`) | `workspaces/AiAssistantWorkspace.tsx` | **Rendered + Screenshot Inspected** (`tab_12_*_1650.png`) | Prompt launcher clean; live reorder card output (`(rec.recommendedReorderMillie / 1000).toFixed(2) {rec.unit}`) source-inspected (`L345-359`) |
| 13 | **Employees** (`employees`) | `L9174-9350` | **Rendered + Screenshot Inspected** (`tab_13_*_1650.png`) | Top KPIs & section header collapsed to raw text due to missing `.product-kpi-card` / `.product-filter-bar` CSS |
| 14 | **Permissions** (`permissions`) | `L9354-9615` | **Rendered + Screenshot Inspected** (`tab_14_*_1650.png`) | `Employee Capability Matrix` heading clipped vertically by `.purchase-workspace` flex shrinking; dark `rgba(0,0,0,0.25)` inner banner (`L9401`) |
| 15 | **Devices** (`devices`) | `L9615-9705` | **Rendered + Screenshot Inspected** (`tab_15_*_1650.png`) | KPI cards & table completely unstyled plain text/raw table; unguarded `.split("T")[0]` (`L9650-9673`) in source |
| 16 | **Subscription** (`subscription`) | `L9835-10150` | **Rendered + Screenshot Inspected** (`tab_16_*_1650.png`) | KPI strip unstyled text; `var(--border-color)` undefined; `"ACTIVE"` entitlement colored red (`L9940`); hardcoded `1fr 1fr` grid; `"Build 04"` text |

---

## 3. Complete Modal & Dialog Inventory (40 Total Overlays)

### A. Styled `.modal-dialog` Group (8 Modals)
| # | Modal Name | Source Location | CSS Class | Verification Status | Observed Geometry / Findings |
| :- | :--- | :--- | :--- | :--- | :--- |
| 1 | Daily Sales Summary | `App.tsx:14789` | `.modal-dialog.daily-summary-modal` | **Rendered + Screenshot Inspected** (`modal_daily_summary_1650.png`, `600.png`) | Solid `#FFFFFF` (`980px` / `584px`); Top 5 Products displays `24.000 150`, `₹15.00/150` |
| 2 | Record Operating Expense | `App.tsx:11421` | `.modal-dialog.expense-modal-dialog` | **Rendered + Screenshot Inspected** (`modal_record_expense_1650.png`, `600.png`) | Solid `#FFFFFF` (`520px`); clean layout |
| 3 | Review Business Expense | `App.tsx:11570` | `.modal-dialog.expense-modal-dialog` | **Source-Inspected Only** | Uses same `.modal-dialog.expense-modal-dialog` |
| 4 | Expense Recorded Voucher | `App.tsx:11659` | `.modal-dialog.expense-modal-dialog` | **Source-Inspected Only** | Uses same `.modal-dialog.expense-modal-dialog` |
| 5 | Confirm Sale & Generate Invoice | `App.tsx:10163` | `.modal-dialog.sale-quote-modal-dialog` | **Source-Inspected Only** (in Phase 1) | Uses `.modal-dialog`; receipt unit helpers present |
| 6 | Sale Complete & Committed Receipt | `App.tsx:10289` | `.modal-dialog.sale-receipt-modal-dialog` | **Source-Inspected Only** (in Phase 1) | Uses `.modal-dialog`; uses `formatStockWithUnit` (`L10358`) |
| 7 | Authorize Stock Adjustment | `App.tsx:13429` | `.modal-dialog.stock-correction-modal-dialog` | **Source-Inspected Only** (in Phase 1) | Uses `.modal-dialog` |
| 8 | Stock Adjustment Applied Receipt | `App.tsx:13552` | `.modal-dialog.stock-correction-modal-dialog` | **Source-Inspected Only** (in Phase 1) | Uses `.modal-dialog` |

### B. Unstyled / Transparent Modal Group — `.modal-card` (30), `.modal-container` (1), `.modal-content` (1) = **32 Modals**
All **11** opened in Chrome (`1650×925` & `600×500`) confirmed `background: rgba(0, 0, 0, 0)` and broken transparent/unstyled close buttons; **21** remaining un-triggered modals share the identical unstyled CSS class (`modal-card` or `modal-content`) verified in source.

| # | Modal Name | Source Location | CSS Class | Verification Status | Observed Geometry / Issues |
| :- | :--- | :--- | :--- | :--- | :--- |
| 9 | Add Products (Multi-Row Draft Creator) | `App.tsx:14094` | `.modal-card.draft-batch-modal` | **Rendered + Screenshot Inspected** (`1650` & `600`) | Transparent header/outer card (`1100px`), floating table/footer |
| 10 | Create New Supplier | `App.tsx:10679` | `.modal-card` | **Rendered + Screenshot Inspected** (`1650` & `600`) | Transparent + collapsed width (`270px` at `1650px`) |
| 11 | Record Supplier Payment | `App.tsx:11076` | `.modal-card` | **Rendered + Screenshot Inspected** (`1650` & `600`) | Transparent + collapsed width (`337px` at `1650px`), raw `modal-close` |
| 12 | Transaction History Detail | `App.tsx:11766` | `.modal-card` | **Rendered + Screenshot Inspected** (`1650` & `600`) | Transparent card (`592px`); displays `Unit: 150`, `Unit: 100` |
| 13 | WhatsApp Ordering Hub | `WhatsAppOrderingModal.tsx:239` | `.modal-container` | **Rendered + Screenshot Inspected** (`1650` & `600`) | Completely transparent (`760px` / `547px`), raw `modal-close-btn`, raw `.toFixed` catalog stock (`L352`) |
| 14 | Create / Edit Customer Order | `App.tsx:12141` | `.modal-card` | **Rendered + Screenshot Inspected** (`1650` & `600`) | Transparent (`640px`), raw `({p.unit}) \| Stock` format (`L12195`) |
| 15 | New Customer Return | `App.tsx:12532` | `.modal-card` | **Rendered + Screenshot Inspected** (`1650` & `600`) | Transparent (`508px`), raw `({p.unit})` option format (`L12613`) |
| 16 | Create Manual Backup Snapshot | `App.tsx:13689` | `.modal-card` | **Rendered + Screenshot Inspected** (`1650` & `600`) | Transparent (`500px`), raw `modal-close` |
| 17 | Register Employee Account | `App.tsx:14613` | `.modal-card` | **Rendered + Screenshot Inspected** (`1650` & `600`) | Transparent + collapsed width (`297px` at `1650px`) |
| 18 | Pair New Device | `App.tsx:9705` | `.modal-card` | **Rendered + Screenshot Inspected** (`1650` & `600`) | Transparent (`560px`), raw `modal-close-btn` |
| 19 | Order Notifications | `NotificationCenterModal.tsx:93` | `.modal-card` | **Rendered + Screenshot Inspected** (`1650` & `600`) | Transparent (`680px`), uses undefined `var(--border-color)`, dark `#f87171` text |
| 20 | Register Customer (Inline) | `App.tsx:10414` | `.modal-card` | **Source-Inspected Only** (did not trigger via button match) | Shares broken `.modal-card` + `.modal-close` |
| 21 | Record Khata Payment | `App.tsx:10744` | `.modal-card` | **Source-Inspected Only** (requires clicking into customer row first) | Shares broken `.modal-card` + `.modal-close` |
| 22 | Review & Confirm Inbound Purchase | `App.tsx:10479` | `.modal-card` | **Source-Inspected Only** | Broken `.modal-card`; raw `.toFixed(0/3) {it.unit}` (`L10522`) |
| 23 | Purchase Completed Receipt | `App.tsx:10577` | `.modal-card` | **Source-Inspected Only** | Broken `.modal-card`; raw `.toFixed(0/3) {it.unit}` (`L10630`) |
| 24 | Confirm Khata Settlement | `App.tsx:10873` | `.modal-card` | **Source-Inspected Only** | Broken `.modal-card` |
| 25 | Khata Payment Receipt Voucher | `App.tsx:10976` | `.modal-card` | **Source-Inspected Only** | Broken `.modal-card` |
| 26 | Review Supplier Payment | `App.tsx:11229` | `.modal-card` | **Source-Inspected Only** | Broken `.modal-card` |
| 27 | Supplier Payment Receipt Voucher | `App.tsx:11323` | `.modal-card` | **Source-Inspected Only** | Broken `.modal-card` |
| 28 | Convert Order to Sale | `App.tsx:12326` | `.modal-card` | **Source-Inspected Only** | Broken `.modal-card` |
| 29 | Confirm Order Conversion | `App.tsx:12430` | `.modal-card` | **Source-Inspected Only** | Broken `.modal-card`; raw `.toFixed(0/3) {it.unit}` (`L12473`) |
| 30 | Confirm Customer Return | `App.tsx:12764` | `.modal-card` | **Source-Inspected Only** | Broken `.modal-card`; raw `.toFixed(0/3) {it.unit}` (`L12803`) |
| 31 | Customer Return Receipt | `App.tsx:12865` | `.modal-card` | **Source-Inspected Only** | Broken `.modal-card`; raw `.toFixed(0/3) {it.unit}` (`L12917`) |
| 32 | New Supplier Return | `App.tsx:12975` | `.modal-card` | **Source-Inspected Only** | Broken `.modal-card`; raw `Stock: ... {p.unit}` (`L13062, L13101`) |
| 33 | Confirm Supplier Return & Stock Reversal | `App.tsx:13213` | `.modal-card` | **Source-Inspected Only** | Broken `.modal-card`; raw `.toFixed(0/3) {it.unit}` (`L13252`) |
| 34 | Supplier Return Receipt | `App.tsx:13315` | `.modal-card` | **Source-Inspected Only** | Broken `.modal-card`; raw `.toFixed(0/3) {it.unit}` (`L13371`) |
| 35 | Backup Integrity Inspection | `App.tsx:13748` | `.modal-card` | **Source-Inspected Only** | Broken `.modal-card` |
| 36 | Authoritative Database Restore | `App.tsx:13847` | `.modal-card` | **Source-Inspected Only** | Broken `.modal-card` |
| 37 | Edit Business Profile | `App.tsx:14007` | `.modal-card` | **Source-Inspected Only** | Broken `.modal-card` |
| 38 | Product Detail / Edit Reference | `App.tsx:14350` | `.modal-card.product-detail-modal` | **Source-Inspected Only** | Broken `.modal-card`; stock uses `formatCatalogStockValue` (`L14521, L14545`) |
| 39 | Suspend Employee Access Confirmation | `App.tsx:14699` | `.modal-card` | **Source-Inspected Only** | Broken `.modal-card` |
| 40 | Import Cryptographic License | `App.tsx:4295` | `.modal-content` | **Source-Inspected Only** | Unstyled card at desktop width; uses `var(--border-color)` (`L4325`) |
| Total Modals Reconciled | `40` overlays (`38` inline in `App.tsx` + `2` components) | `8` `.modal-dialog` + `30` `.modal-card` + `1` `.modal-container` + `1` `.modal-content` | Reconciled `100%` | Every `modal-backdrop` occurrence in `apps/desktop/src/` accounted for |

---

## 4. Sibling Workspace (`apps/admin-portal`)

| Scope | Files Checked | Verification Status | Notes |
| :--- | :--- | :--- | :--- |
| Router & Shell | `apps/admin-portal/src/App.tsx`, `src/routes/router.tsx` | **Source-Inspected Only** | Standalone React app with `ErrorBoundary`, `Layout`, `LoginPage`, `DashboardPage`, `NotFoundPage`. Not visually executed in Phase 1 (desktop app audit scope). |
