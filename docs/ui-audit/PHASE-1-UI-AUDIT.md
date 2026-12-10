# Merchant OS — Phase 1: Application-Wide UI Discovery & Baseline Audit

**Audit Date:** 2026-12-07 / 2026-12-08  
**Phase Status:** Complete (Discovery & Baseline Audit Only — **Zero Production/UI Edits Made**)  
**Next Action Gate:** Stop after delivering this report + [`PHASE-1-COVERAGE.md`](./PHASE-1-COVERAGE.md) and await explicit user approval before beginning Phase 2 remediation.

---

## 1. Baseline Repository & Environment State

| Property | Verified Baseline Value |
| :--- | :--- |
| Branch | `main` |
| `HEAD` | `ecfdd8a76e4f0a280b187dd795b6f24ae0048ce1` |
| Frozen Release Tag (`v0.1.0`) | `e247206cfbd306db1614848388d47b7140509bc4` |
| Pre-existing Staged Changes | Empty (`0` staged files) |
| Pre-existing Working-Tree Entries | `106` entries (all preserved untouched) |
| Audit Output Location | `docs/ui-audit/PHASE-1-UI-AUDIT.md`, `docs/ui-audit/PHASE-1-COVERAGE.md` |
| Production Code / CSS / DB / Rust Edits | **None** |

### Live Browser Runtime Note
Launching the Vite dev server (`@merchant-os/desktop` on `http://localhost:1420/`) in a plain browser **without** Tauri runtime injection triggers `TypeError: Cannot read properties of undefined (reading 'invoke')` in `getAuthState()` and `getSubscriptionOverview()`, landing on the **`STEP 3 OF 3: SUBSCRIPTION MANDATORY`** error screen (`00_initial_1650x925.png`).

To inspect rendered layout, computed styles, viewport overflow, and modal geometry across the authenticated workspace without touching source code or real SQLite databases, Phase 1 executed a Chrome DevTools Protocol (CDP) pass that injected a **read-only, in-memory `window.__TAURI_INTERNALS__` mock** before `Page.navigate`. All findings below explicitly separate **Rendered Visual / DOM Measurements (Chrome + CDP Mock)** from **Source-Inspected Only** findings.

> [!NOTE]
> One mock-key mismatch occurred in our first CDP fixture run: the CDP mock provided `currentQuantity` on catalog rows while `Product Catalog` (`apps/desktop/src/App.tsx:6159-6168`) reads `currentStockMillie` (`shared/src/contracts/catalog.ts:104`), causing `NaN` in our `tab_01_products` screenshot only. That `NaN` was caused by the CDP mock fixture and is **not** counted as a codebase defect. All catalog findings cited in this report reflect verified source behavior and actual rendered layout/styling.

---

## 2. Application UI Architecture Inventory

### 2.1 Desktop Workspace (`apps/desktop/src/`)
- **Entry & Shell:** `main.tsx` mounts `App.tsx` (15,351 lines; 705,279 B) styled primarily by `index.css` (5,779 lines; 108,108 B).
- **Root Surface Branches (`App.tsx:4360-4825`):**
  1. Overlay Surfaces: `ControlCenterWorkspace.tsx` (`surfaceView === "control_center"`), `SyncDashboard.tsx` (`surfaceView === "sync_dashboard"`, including `ConflictCenter.tsx`).
  2. Auth & Onboarding Gates: `INITIALIZING`, `ERROR`, `FIRST_RUN_ADMIN_SETUP`, `UNAUTHENTICATED`, Business Onboarding, and Mandatory Subscription Gate.
  3. Primary Authenticated Shop Workspace (`activeTab`): **17 tabs** (`dashboard`, `products`, `sales`, `purchases`, `suppliers`, `expenses`, `history`, `credits`, `orders`, `returns`, `corrections`, `backups`, `ai`, `employees`, `permissions`, `devices`, `subscription`).
- **Component & Extracted Modals / Workspaces:**
  - `src/components/StockAdjustmentsAuditLog.tsx` (extracted, unit-aware via `stock-display.ts`)
  - `src/components/NotificationCenterModal.tsx`
  - `src/components/WhatsAppOrderingModal.tsx`
  - `src/workspaces/AiAssistantWorkspace.tsx` (plus a duplicate legacy `src/AiAssistantWorkspace.tsx` file at root)
  - `src/workspaces/SyncDashboard.tsx`
  - `src/workspaces/ConflictCenter.tsx`
  - `src/workspaces/ControlCenterWorkspace.tsx`
- **Modal / Dialog Surface Count:** **40 total overlays** (`38` inline modals inside `App.tsx` + `2` component modals: `NotificationCenterModal.tsx:93`, `WhatsAppOrderingModal.tsx:239`).
- **React Error Resilience:** **No React ErrorBoundary** wraps tabs or modals in `App.tsx`; an uncaught render error in any single workspace tab crashes the entire desktop UI.

### 2.2 Secondary Workspace (`apps/admin-portal/`)
- Exists as a separate web workspace (`App.tsx`, `Layout.tsx`, `ErrorBoundary.tsx`, `LoginPage.tsx`, `DashboardPage.tsx`, `NotFoundPage.tsx`, `router.tsx`) with compiled artifacts under `dist/` and `dist-test/`. Source-inspected router/entry confirms a minimal 3-route portal (`/`, `/dashboard`, `/login`, `*`) with its own `ErrorBoundary`. Not visually served during Phase 1 (desktop-focused audit).

---

## 3. Systemic Root Causes (Cross-Cutting Architectural Findings)

Before listing individual screens, **four architectural patterns** explain roughly 80% of all visual defects across the desktop application:

### Root Cause A — Partial Dark-to-Light Theme Migration (`.modal-card`, `.modal-container`, Undefined CSS Rules)
- `index.css` styles light-paper `#FFFFFF` modals ONLY on `.modal-dialog` (used by **8** refactored modals: Daily Summary, Sale Quote/Receipt, Expense Form/Review/Voucher, Stock Adjustment Auth/Applied).
- The remaining **32 modals** use `.modal-card` (**30**: 29 in `App.tsx` + `NotificationCenterModal.tsx`), `.modal-container` (**1**: `WhatsAppOrderingModal.tsx`), or `.modal-content` (**1**: `renderImportLicenseModal` in `App.tsx:4296`).
- In `index.css`, `.modal-card` and `.modal-content` exist **only** at line `5697` inside `@media (max-width: 600px)` (setting only `width`, `padding`, `max-height`, and `overflow-y` — with **no `background: #FFFFFF`, no border, no border-radius, and no box-shadow**). `.modal-container` has **no rules at all**.
- **Result:** At desktop widths, **every tested `.modal-card` and `.modal-container` modal renders with a completely transparent outer frame (`rgba(0, 0, 0, 0)`)**, leaving white/dark child elements floating detached over the dimmed background (`modal_add_products_1650.png`, `modal_pay_supplier_1650.png`, `modal_whatsapp_hub_1650.png`, `modal_notifications_1650.png`, etc.), while close buttons (`.modal-close`, `.modal-close-btn`) fall back to unstyled browser grey (`rgb(240, 240, 240)`).

### Root Cause B — Dead / Orphaned CSS Classes & Undefined CSS Variables
Multiple admin/management workspaces and search/table helpers reference classes or custom properties absent from `index.css`:
- **`.product-kpi-card`, `.product-kpi-label`, `.product-kpi-val`, `.product-kpi-sub`, `.product-table-section`, `.product-filter-bar`:** Zero definitions in `index.css`. `.product-kpi-bar` appears only inside responsive `@media` overrides (`index.css:5617, 5636`). Consequently, **Employees (`tab_13`), Devices (`tab_15`), and Subscription (`tab_16`)** render KPI cards and section headers as collapsed plain unstyled text lines (`tab_13_employees_1_1650.png`, `tab_15_devices_0_1650.png`, `tab_16_subscription_active_1650.png`).
- **`.input-search` and `.table-responsive`:** Zero definitions in `index.css` (only `.table-responsive-container` exists at `index.css:3139`), producing borderless/invisible search inputs on **Suppliers**, **History**, and **Customer Credits (Khata)** and lacking scroll-containment behavior on `.table-responsive`.
- **`var(--border-color)`:** Zero definition in `index.css` (`Select-String` confirms 0 matches), breaking borders on **Subscription** overview/admin cards (`App.tsx:9909, 9948`), **History** custom date pickers (`App.tsx:7597, 7614`), **`renderImportLicenseModal` (`App.tsx:4325`)**, and **`NotificationCenterModal`**.
- **`.purchase-workspace` Vertical Flex Compression (`index.css:299-307`):** Uses `display: flex; flex-direction: column; overflow: hidden;` with `.panel-card { min-height: 0; }`. When content exceeds viewport height on **Permissions (`tab_14`)**, child panels shrink vertically and clip headings (`Employee Capability Matrix` cut in half in `tab_14_permissions_18_1650.png`).

### Root Cause C — Incomplete Rollout of `apps/desktop/src/utils/stock-display.ts`
Previous targeted fixes updated `Physical Stock Adjustment` (`App.tsx` + `StockAdjustmentsAuditLog.tsx`) and `Sales / POS` (`App.tsx` + completed sale receipt) to use `stock-display.ts` (`shouldAppendUnitToStock`, `formatStockWithUnit`, etc.). However, **`170+` raw `.toFixed(...)` calls remain across `App.tsx`, `WhatsAppOrderingModal.tsx`, and `AiAssistantWorkspace.tsx`**, reintroducing raw numeric `unit` values (`"150"`, `"100"`, `"50"`) and superfluous `.00` / `.000` decimals on:
- **Dashboard (`App.tsx:5776-5792` via `formatUrgentStockValue`):** `Bisleri Packaged Drinking Water` (`unit: "50"`) formats packaged counts as `3.00`, `10.00`, `15.00` because `.toFixed(trimmedUnit === "pcs" ? 0 : 2)` treats numeric units as continuous decimals (`tab_00_dashboard_3_1650.png`).
- **Daily Sales Summary Modal (`App.tsx:15163-15173`):** Top 5 Selling Products table displays `24.000 150` and `₹15.00/150` (`modal_daily_summary_1650.png`).
- **Purchases Workspace Cards (`App.tsx:6740-6779`):** Displays `Cost: ₹12.00 / 150` and stock pill `140 150`, plus `3 50` (`tab_03_purchases_1650.png`).
- **History Transaction Detail Modal (`App.tsx:11870`, verified in `modal_history_detail_1650.png`):** Displays `Unit: 150`, `Unit: 100` beneath items; source inspection confirms purchase (`L11962`) and return (`L12083`) detail modals use `(it.quantity / 1000).toFixed(it.unit === "kg" || it.unit === "ltr" ? 3 : 0)`.
- **Purchase Quote/Receipt (`L10522, L10630`), Orders Detail/Form/Conversion (`L8311, L8332, L12195, L12473`), Customer & Supplier Returns (`L8612, L12613, L12803, L12917, L13062, L13101, L13252, L13371`), Product Catalog Raw Unit Column (`L6178`), AI Assistant Reorder (`AiAssistantWorkspace.tsx:345-359`), and WhatsApp Hub (`WhatsAppOrderingModal.tsx:352`).**

### Root Cause D — Dark-Theme Palette Leftovers & Development Build Copy in Light UI
- Dark slate gradients (`rgba(13, 20, 36, 0.85)`) with pastel dark-mode text (`#a5b4fc`, `#fbcfe8`, `#f472b6`) appear inside **Suppliers**, **Expenses**, and **History** KPI banners (`tab_04`, `tab_05`, `tab_06`), causing poor contrast (notably cream/pink pill labels in Expenses `tab_05_expenses_1650.png`).
- Dark-mode semi-transparent backgrounds `rgba(0, 0, 0, 0.25)` (`Permissions` banner `L9401`) and dark-mode neon greens/reds (`#34d399`, `#f87171`) sit directly on white panels (`Devices`, `Subscription`, `NotificationCenterModal`).
- Internal development milestone text (`"Build 04"` in `App.tsx:9951`, visible in `tab_16_subscription_active_1650.png`; `"BUILD 06D"` in `SyncDashboard.tsx`) is exposed in user-facing UI.

---

## 4. Prioritized Defect Register (P0 – P3)

### Priority Definitions
- **P0 (Critical):** Broken/unusable interactive surface, completely transparent modal framing, invisible/collapsed controls, or runtime crash hazard.
- **P1 (High):** Horizontal table/card overflow clipping content, severe responsive breakage at supported viewports (`480px–1650px`), malformed stock/unit math exposed to merchants (`24.000 150`), or broken CSS typography/clipping.
- **P2 (Medium):** Contrast regressions from dark-to-light theme leftovers, awkward wrapping, borderline input/search discoverability, redundant decimal precision (`3.00` pcs).
- **P3 (Low):** Grammar/polish issues (`1 entries`), internal milestone phrasing (`Build 04`), and duplicate legacy component files.

### Defect Table

| ID | Severity | Screen / Surface | Concrete Issue Observed | Evidence Type & Reference |
| :--- | :--- | :--- | :--- | :--- |
| **DEF-001** | **P0** | **32 Modals App-Wide (`.modal-card`, `.modal-container`, `.modal-content`)** | Outer modal containers have transparent background (`rgba(0, 0, 0, 0)`), missing padding/borders/shadow at `>600px` (and missing `#FFFFFF` background even at `<=600px`). Dialog controls/inputs float directly over blurred page behind them; 3 narrow modals collapse to `270–337px` width at `1650×925` (`Add Supplier`, `Pay Supplier`, `Add Employee`); close buttons render raw grey `rgb(240, 240, 240)`. | Visual + DOM (`modal_*_1650/600.png`); `index.css:5697`; 11 tested modals + 19 other `.modal-card` + 1 `.modal-content` in `App.tsx` + `WhatsAppOrderingModal.tsx:239` + `NotificationCenterModal.tsx:93` |
| **DEF-002** | **P0** | **Employees (`tab_13`), Devices (`tab_15`), Subscription (`tab_16`)** | Tabs rely on removed/non-existent `.product-kpi-bar`, `.product-kpi-card`, `.product-kpi-label`, `.product-kpi-val`, `.product-kpi-sub`, `.product-table-section`, `.product-filter-bar`. Top KPI strips & headers render as unstyled stacked text lines with zero card boxes, spacing, or visual hierarchy; Devices table also lacks `.table-container`/`.catalog-table` box padding. | Visual (`tab_13_employees_1_1650.png`, `tab_15_devices_0_1650.png`, `tab_16_subscription_active_1650.png`); `App.tsx:9177-9238, 9620+, 9838-9900`; `index.css` |
| **DEF-003** | **P0** | **Permissions (`tab_14`) — Employee Capability Matrix** | `.purchase-workspace` flex column with `overflow: hidden` + `.panel-card { min-height: 0 }` shrinks the header banner vertically, **clipping the `"Employee Capability Matrix"` heading horizontally in half**. Page cannot scroll freely when permission groups exceed viewport height. | Visual (`tab_14_permissions_18_1650.png`); `App.tsx:9360-9372`; `index.css:299-331` |
| **DEF-004** | **P0** | **Subscription (`tab_16`), History Custom Dates, License Import, Notification Center** | Inline styles depend on undefined CSS custom property `var(--border-color)`, removing intended card/input outlines. Subscription `Account Entitlement` text fallback (`"ACTIVE"`) mismatches color condition (`effectiveEntitlementState === "ACTIVE"`), painting `"ACTIVE"` bright **RED** when state is absent/defaulted. | Visual (`tab_16_subscription_active_1650.png`); `App.tsx:4325, 7597, 9909, 9940, 9948` |
| **DEF-005** | **P0** | **Global App Shell (`App.tsx`)** | Missing React `ErrorBoundary` around the 17 tabs and overlay modals; any unexpected DTO shape or render exception blanks the entire application. Similarly, `Devices` (`App.tsx:9650-9673`) calls `.split("T")[0]` without optional chaining if timestamp strings are null/empty. | Source (`App.tsx:5400-10000`, `App.tsx:9650-9673`) |
| **DEF-006** | **P1** | **Global Header Navigation Bar** | 17 workspace tabs overflow horizontally even at **Large Desktop (`1650×925`)** (`nav-tab-btn` right edge reaches `1921px`), forcing a persistent horizontal scrollbar underneath the main tab strip across **all 7 tested viewports** (`1650px` down to `480px`). | Visual + DOM (`tab_00..tab_16`, `BOOT_STATE.overflowingEls` right `1757..1921px`) |
| **DEF-007** | **P1** | **Dashboard KPIs & Quick Actions at Mobile (`480×800`)** | 4-column KPI grid does not collapse cleanly at `480px`: `₹1,854.00` clips as `₹1,85`, `"TODAY'S SALES"` collides with card icon, and `.quick-actions` bar overflows past the right edge of its container. | Visual (`tab_00_dashboard_3_480x800.png`) |
| **DEF-008** | **P1** | **Suppliers (`tab_04`) & Customer Credits (`tab_07`) Ledger Panels** | `.purchase-layout-grid` (`minmax(0, 1fr) minmax(300px, 380px)`) squeezes the right ledger panel so `items-table-container` overflows horizontally even on desktop (`scrollW: 504 > clientW: 328` at `1650×925`, `1366×768`; `504 > 288` at `1150×700`; `504 > 396` at `480×800`). Columns clip mid-header (`Set...`). | Visual + DOM (`tab_04_suppliers_1650.png`, step `2911`); `index.css:309-317` |
| **DEF-009** | **P1** | **Expenses (`tab_05`) Ledger Table on Narrow Screens** | `.table-container` overflows its container horizontally at `600×500` (`scrollW: 653 > clientW: 516`) and `480×800` (`scrollW: 653 > clientW: 396`). On desktop (`1650×925`), avatar + username inside `RECORDED BY` wraps mid-word (`aditya_a` / `dmin`). | Visual + DOM (`tab_05_expenses_1650.png`, step `2911`) |
| **DEF-010** | **P1** | **Daily Sales Summary Modal (`App.tsx:15163-15173`)** | Top 5 Selling Products table bypasses `stock-display.ts`, rendering packaged product numeric units as `24.000 150` and `₹15.00/150`. | Visual + Source (`modal_daily_summary_1650.png`, `App.tsx:15163-15173`) |
| **DEF-011** | **P1** | **Purchases Workspace Cards & Quotes/Receipts (`App.tsx:6740-6779, 10522, 10630`)** | Fast-shelf cards show raw numeric `unit` tokens (`Cost: ₹12.00 / 150`, `140 150`, `Cost: ₹7.00 / 50`, `3 50`); Confirm Purchase modal and Purchase Receipt modal format quantities with raw `.toFixed(it.unit === "pcs" ? 0 : 3) + " " + it.unit`. | Visual + Source (`tab_03_purchases_1650.png`, `App.tsx:6740-6779, 10522, 10630`) |
| **DEF-012** | **P1** | **History Detail, Orders, Returns, AI Assistant & WhatsApp Hub Formatting** | Remaining quantity/unit sites use raw `.toFixed(...)` + `{unit}` instead of `stock-display.ts`: History Sale/Purchase/Return modals (`Unit: 150`, `Unit: 100` visually confirmed), Order items/conversions (`L8311, L12195, L12473`), Customer/Supplier Return forms, quotes & receipts (`L8612, L12613, L12803, L12917, L13062, L13101, L13252, L13371`), AI reorder suggestions (`AiAssistantWorkspace.tsx:345-359`), WhatsApp selector (`WhatsAppOrderingModal.tsx:352`). | Visual (`modal_history_detail_1650.png`) + Source (`App.tsx`, `AiAssistantWorkspace.tsx`, `WhatsAppOrderingModal.tsx`) |
| **DEF-013** | **P1** | **Search Inputs Without Visible Input Box (`.input-search`)** | Search bars in **Suppliers (`tab_04`)**, **History (`tab_06`)**, and **Customer Credits (`tab_07`)** use undefined `.input-search` (or unbordered wrapper), rendering as plain text on a transparent/flat surface with no visible border or focus ring. | Visual (`tab_04_suppliers_1650.png`, `tab_06__history_1650.png`, `tab_07_customer_credits_khata_2_due_1650.png`) |
| **DEF-014** | **P2** | **Dashboard → Morning Stock Alert (`App.tsx:5776-5792`)** | `formatUrgentStockValue` uses `.toFixed(trimmedUnit === "pcs" ? 0 : 2)`, showing superfluous `.00` (`3.00`, `10.00`, `15.00`) for packaged items with non-`"pcs"` unit strings (`"50"`). Additionally, `estimatedDaysToStockout !== null` (`L5782`) lacks an `undefined` check, printing `undefinedd` if the property is missing. | Visual (`tab_00_dashboard_3_1650.png`) + Source (`stock-display.ts:32-39`, `App.tsx:5782`) |
| **DEF-015** | **P2** | **Product Catalog (`tab_01`) Toolbar, Icon Clipping & Unit Column** | Filter bar places a narrow search box awkwardly toward center with `TYPE` pills wrapped onto a separate line below; `Loose Products` card emoji `⚖️` clips against the right card border; table `Unit` column (`L6178`) displays bare numbers (`150`, `100`, `50`) without context. | Visual (`tab_01_products_5_1650.png`) + Source (`App.tsx:6178`) |
| **DEF-016** | **P2** | **Expenses (`tab_05`), Suppliers (`tab_04`), History (`tab_06`) & Permissions (`tab_14`) Theme Contrast** | Legacy dark slate banner gradients paired with pale cream/pink pills render near-illegible light-on-light text in Expenses (`1 Recorded Vouchers`, `0 Categories Available` on cream pill in `tab_05_expenses_1650.png`) and low-contrast blue headers on dark banners. | Visual (`tab_04`, `tab_05`, `tab_06`, `tab_14`) |
| **DEF-017** | **P2** | **POS Search Input Label Collision at `480×800`** | At `480px` width, POS search input placeholder (`"Scan barcode or type product..."`) visually collides with `"Add Item"` button edge (`tab_02_sales_pos_f2_480x800.png`). | Visual (`tab_02_sales_pos_f2_480x800.png`) |
| **DEF-018** | **P2** | **Subscription (`tab_16`) Layout & Timestamp Spacing** | `gridTemplateColumns: "1fr 1fr"` (`App.tsx:9907`) does not stack cleanly at mobile widths; `Started At` timestamp (`2026-01-01 00:00:00`) renders tightly compressed against card edges. | Visual (`tab_16_subscription_active_1650.png`) + Source (`App.tsx:9907, 9926`) |
| **DEF-019** | **P3** | **Copy, Grammar & Duplicate Workspace Cleanup** | Expenses footer reads `"Showing 1 entries"` (`App.tsx:7325`); Subscription copy exposes `"out-of-scope in Build 04"` (`App.tsx:9951`); Cloud Sync header exposes `"BUILD 06D"`; duplicate unused `apps/desktop/src/AiAssistantWorkspace.tsx` exists alongside `src/workspaces/AiAssistantWorkspace.tsx`. | Visual (`tab_05`, `tab_16`, `surface_sync_1650.png`) + File Inventory |
| **DEF-020** | **P2** | **Plain Browser Fallback UX (`00_initial_1650x925.png`)** | Opening Vite dev URL directly without Tauri runtime displays raw JS `TypeError: Cannot read properties of undefined (reading 'invoke')` trapped behind `"STEP 3 OF 3: SUBSCRIPTION MANDATORY"`. Needs a clear, friendly `"Tauri Desktop Runtime Required"` / offline preview fallback banner. | Visual (`00_initial_1650x925.png`) |

---

## 5. Responsive & Viewport Behavior Matrix (17 Tabs + 2 Surfaces + 13 Opened Modals)

Measured live via Chrome CDP across **7 viewport sizes** (`1650×925`, `1366×768`, `1150×700`, `900×650`, `768×600`, `600×500`, `480×800`) under the read-only CDP Tauri mock:

| Surface / Tab | `1650×925` | `1366×768` | `1150×700` | `900×650` | `768×600` | `600×500` | `480×800` | Primary Issue(s) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :--- |
| **Global Header Tabs** | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | Horizontal scrollbar at all widths (`right: 1921px`) |
| **Dashboard (`tab_00`)** | ⚠️ Data fmt | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ❌ KPI clip | `3.00` pcs + `480px` 4-col KPI clipping |
| **Products (`tab_01`)** | ⚠️ Toolbar/Unit | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Toolbar wrap | Center-squished search, clipped `⚖️`, raw unit col |
| **Sales / POS (`tab_02`)** | ✅ Clean | ✅ Clean | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Search btn | Cards fixed; `480px` input/button touch collision |
| **Purchases (`tab_03`)** | ❌ Unit tokens | ❌ Unit tokens | ❌ Unit tokens | ❌ Unit tokens | ❌ Unit tokens | ❌ Unit tokens | ❌ Unit tokens | Product cards show `Cost: ₹12.00 / 150`, `140 150` |
| **Suppliers (`tab_04`)** | ❌ `504>328` | ❌ `504>328` | ❌ `504>288` | ⚠️ Borderless search | ⚠️ Borderless search | ⚠️ Borderless search | ❌ `504>396` | Right ledger overflows container; borderless search |
| **Expenses (`tab_05`)** | ⚠️ Contrast/Wrap | ⚠️ Contrast | ⚠️ Contrast | ⚠️ Contrast | ❌ `653>516` | ❌ `653>516` | ❌ `653>396` | Cream-on-white pills; `aditya_a/dmin` wrap; `<=600px` table overflow |
| **History (`tab_06`)** | ⚠️ Contrast/Search | ⚠️ Contrast | ⚠️ Contrast | ⚠️ Contrast | ⚠️ Contrast | ⚠️ Contrast | ⚠️ Contrast | Dark banner vs paper theme; borderless `.input-search` |
| **Customer Credits (`tab_07`)** | ⚠️ Borderless search | ⚠️ Search | ⚠️ Search | ⚠️ Search | ⚠️ Search | ⚠️ Search | ⚠️ Search | Borderless search; shares `380px` right ledger layout |
| **Orders (`tab_08`)** | ✅ Master/Empty | ✅ Clean | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | Detail item formatting (`1.000`) visible when selected (source) |
| **Returns (`tab_09`)** | ✅ Master/Empty | ✅ Clean | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | Detail formatting issues when return selected (source) |
| **Stock Adjustments (`tab_10`)** | ✅ Clean | ✅ Clean | ✅ Clean | ✅ Clean | ✅ Clean | ✅ Clean | ✅ Clean | Previously fixed & unit-aware (`StockAdjustmentsAuditLog`) |
| **Backups & Sync (`tab_11`)** | ✅ Clean | ✅ Clean | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | Clean cards/table; modals broken |
| **AI Assistant (`tab_12`)** | ✅ Shell clean | ✅ Clean | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | ⚠️ Nav scroll | Prompt shell clean; reorder response formats `24.00 150` (source) |
| **Employees (`tab_13`)** | ❌ Unstyled KPI | ❌ Unstyled KPI | ❌ Unstyled KPI | ❌ Unstyled KPI | ❌ Unstyled KPI | ❌ Unstyled KPI | ❌ Unstyled KPI | Missing `.product-kpi-card` / `.product-filter-bar` CSS |
| **Permissions (`tab_14`)** | ❌ Clipped heading | ❌ Clipped heading | ❌ Clipped heading | ❌ Clipped heading | ❌ Clipped heading | ❌ Clipped heading | ❌ Clipped heading | `Employee Capability Matrix` vertically clipped by flex container |
| **Devices (`tab_15`)** | ❌ Unstyled KPI/Tbl | ❌ Unstyled | ❌ Unstyled | ❌ Unstyled | ❌ Unstyled | ❌ Unstyled | ❌ Unstyled | Unstyled text KPIs & borderless raw HTML table |
| **Subscription (`tab_16`)** | ❌ Unstyled/Red badge | ❌ Unstyled | ❌ Unstyled | ❌ Unstyled | ❌ Unstyled | ❌ Unstyled | ❌ Unstyled | Unstyled KPIs, `var(--border-color)`, red `"ACTIVE"` bug, `"Build 04"` copy |
| **Cloud Sync Overlay** | ⚠️ Copy | — | — | — | — | — | — | Dark theme coherent; `"BUILD 06D"` badge (only `1650×925` checked) |
| **Control Center Login** | ✅ Clean | — | — | — | — | — | — | Dark auth card renders cleanly (only `1650×925` checked) |
| **Daily Summary & Expense Modals** | ⚠️ Data (`24.000 150`) | — | — | — | — | `✅ 584px/520px` | — | Solid `#FFFFFF` `.modal-dialog`; Top 5 Products unit bug |
| **11 Opened `.modal-card` / `.modal-container` Modals** | ❌ Transparent + collapsed | — | — | — | — | ❌ Transparent | — | `rgba(0,0,0,0)` frame; `Add Supplier` `270px`, `Add Employee` `297px` collapse |

---

## 6. Verification Limitations & Boundary Statement

1. **Tauri Backend Not Active:** Live SQLite mutations, receipt PDF/print output, hardware barcode scanner input, and native OS window chrome were not exercised in browser mode. All CDP tests used a read-only in-memory `window.__TAURI_INTERNALS__` mock with zero database changes.
2. **Screen/State Coverage:** Of **40 total modals**, **13** were opened and visually inspected across `1650×925` and `600×500` (`2` `.modal-dialog` + `11` `.modal-card`/`.modal-container`); **27 modals** (including Purchase Review/Receipt, Khata Payment/Review/Voucher, Order Conversion, Return Confirm/Receipt, Product Detail/Edit, Employee Disable, Backup Validation/Restore, and pre-auth screens `INITIALIZING`, `FIRST_RUN_ADMIN_SETUP`, `UNAUTHENTICATED`, `Onboarding`, `POS Confirm Sale / Sale Complete`) are documented from **source inspection** in Phase 1 (Confirm Sale & Sale Complete were verified during an earlier task outside this snapshot, still marked strictly against Phase 1 evidence in [`PHASE-1-COVERAGE.md`](./PHASE-1-COVERAGE.md)).
3. **`apps/admin-portal`:** Inventoried at source level (`router.tsx`, `App.tsx`); not rendered live during this desktop-scoped Phase 1 pass.

---

## 7. Recommended Phase 2 Remediation Sequence (For User Approval Only)

If approved for Phase 2, fixes should be grouped safely by blast radius rather than one-off CSS patches:
1. **Milestone 2A — Modal Foundation Unification (`index.css` + `WhatsAppOrderingModal.tsx`):** Give `.modal-card`, `.modal-container`, and `.modal-content` proper desktop/mobile `#FFFFFF` card geometry, widths (`clamp`), header/footer borders, close buttons, and scrollable bodies (or migrate remaining 32 modals to `.modal-dialog`).
2. **Milestone 2B — Missing CSS Classes & Variable Repair (`index.css` + `App.tsx`):** Restore/map KPI, filter, `.input-search`, `.table-responsive`, and `--border-color` rules so **Employees**, **Permissions**, **Devices**, **Subscription**, **Suppliers**, **History**, and **Khata** render coherently without vertical clipping or overflow.
3. **Milestone 2C — Unit Formatting Convergence (`stock-display.ts` + remaining sites):** Extend `formatUrgentStockValue` packaged precision (`0` decimals when whole/packaged even with non-`"pcs"` numeric unit) and replace remaining raw `.toFixed(...) + unit` sites in **Daily Summary**, **Purchases**, **History Detail**, **Orders**, **Returns**, **WhatsApp Hub**, and **AI Assistant**, plus guard `estimatedDaysToStockout != null` and `Devices` date splitting.
4. **Milestone 2D — Responsive Grid & Theme Polish + Resilience:** Wrap `App.tsx` tabs in an `ErrorBoundary`, fix `@media (max-width: 600px)` Dashboard/Expenses/Subscription grids, remove legacy dark-on-light contrast clashing and `"Build 04"`/`"BUILD 06D"` text, and add a friendly browser fallback notice when `__TAURI_INTERNALS__` is absent.
