import React, { useState } from "react";
import type {
  ReportExpenseDetailsResponseDto,
  ReportsAnalyticsDto,
  ReportProductPerformanceDto,
} from "@merchant-os/shared";
import { formatCurrencyInr, formatSignedCurrencyInr } from "../utils/currency-display";
import { formatStockQuantity, formatStockWithUnit } from "../utils/stock-display";
import { formatHistoryDateTime } from "../utils/timestamps";

export type ReportPresetKey =
  | "today"
  | "yesterday"
  | "last7"
  | "last30"
  | "thisMonth"
  | "prevMonth"
  | "custom";

interface ReportsAnalyticsWorkspaceProps {
  report: ReportsAnalyticsDto | null;
  loading: boolean;
  error: string | null;
  filterValidationError: string | null;
  startDate: string;
  endDate: string;
  activePreset: ReportPresetKey;
  comparePrevious: boolean;
  canViewExpenseDetails: boolean;
  expenseDetails: ReportExpenseDetailsResponseDto | null;
  loadingExpenseDetails: boolean;
  expenseDetailsError: string | null;
  onSelectPreset: (preset: Exclude<ReportPresetKey, "custom">) => void;
  onChangeStartDate: (date: string) => void;
  onChangeEndDate: (date: string) => void;
  onToggleCompare: (next: boolean) => void;
  onRefresh: () => void;
  onReset: () => void;
  onOpenDailyReport: () => void;
  onLoadExpenseDetails: (category: string | null) => void;
  onClearExpenseDetails: () => void;
}

const EXPENSE_CATEGORY_LABELS: Record<string, string> = {
  UTILITIES: "Utilities",
  RENT: "Rent",
  TRANSPORT: "Transport",
  TEA_SNACKS: "Tea & Snacks",
  PACKAGING: "Packaging",
  MAINTENANCE: "Maintenance",
  OTHER: "Other",
};

function formatDeltaPct(pct: number | null | undefined): string {
  if (pct == null || !Number.isFinite(pct)) return "—";
  const sign = pct >= 0 ? "+" : "";
  return `${sign}${pct.toFixed(1)}%`;
}

function formatSoldByUnit(
  units: Array<{ unit: string; quantityMillie: number }> | undefined
): string {
  if (!units || units.length === 0) return "0";
  return units.map((u) => `${formatStockQuantity(u.quantityMillie)} ${u.unit}`).join(" • ");
}

export const ReportsAnalyticsWorkspace: React.FC<ReportsAnalyticsWorkspaceProps> = ({
  report,
  loading,
  error,
  filterValidationError,
  startDate,
  endDate,
  activePreset,
  comparePrevious,
  canViewExpenseDetails,
  expenseDetails,
  loadingExpenseDetails,
  expenseDetailsError,
  onSelectPreset,
  onChangeStartDate,
  onChangeEndDate,
  onToggleCompare,
  onRefresh,
  onReset,
  onOpenDailyReport,
  onLoadExpenseDetails,
  onClearExpenseDetails,
}) => {
  const [productTab, setProductTab] = useState<"qty" | "rev" | "profit" | "low">("qty");

  const activeProducts: ReportProductPerformanceDto[] = report
    ? productTab === "qty"
      ? report.productPerformance.topByQuantity
      : productTab === "rev"
        ? report.productPerformance.topByRevenue
        : productTab === "profit"
          ? report.productPerformance.topByGrossProfit
          : report.productPerformance.lowVelocityProducts
    : [];

  const isZeroActivity =
    report != null &&
    report.sales.completedSalesCount === 0 &&
    report.sales.customerReturnsCount === 0 &&
    report.purchasesAndPayables.purchasesCount === 0 &&
    report.purchasesAndPayables.supplierReturnsCount === 0 &&
    report.expenses.expensesCount === 0 &&
    report.collections.creditSettlementsCount === 0 &&
    report.purchasesAndPayables.supplierSettlementsCount === 0;

  const isFilterInvalid = Boolean(filterValidationError);
  const displayReport = !isFilterInvalid && !error ? report : null;

  return (
    <main className="reports-workspace" id="reports-analytics-workspace">
      {/* Header Bar */}
      <div className="reports-header-bar">
        <div>
          <h1 className="reports-title">Reports &amp; Analytics</h1>
          <p className="reports-subtitle">
            Reconciled Local SQLite Financials • Integer Paise Precision • Read-Only
          </p>
        </div>
        <div className="reports-header-actions">
          <button
            id="reports-open-daily-btn"
            type="button"
            className="btn btn-secondary"
            onClick={onOpenDailyReport}
          >
            📊 11 PM Daily Report
          </button>
          <button
            id="reports-refresh-btn"
            type="button"
            className="btn btn-primary"
            disabled={loading || isFilterInvalid}
            onClick={onRefresh}
          >
            <span className={loading ? "spinner-inline" : ""}>↻</span>{" "}
            {loading ? "Loading..." : "Refresh"}
          </button>
        </div>
      </div>

      {/* Filter & Date-Range Toolbar */}
      <section className="reports-toolbar-card" aria-label="Report period filters">
        <div className="reports-preset-row">
          {(
            [
              ["today", "Today"],
              ["yesterday", "Yesterday"],
              ["last7", "Last 7 Days"],
              ["last30", "Last 30 Days"],
              ["thisMonth", "This Month"],
              ["prevMonth", "Previous Month"],
            ] as const
          ).map(([key, label]) => (
            <button
              key={key}
              id={`reports-preset-${key}`}
              type="button"
              className={`btn btn-secondary reports-preset-btn${activePreset === key ? " is-active" : ""}`}
              disabled={loading}
              onClick={() => onSelectPreset(key)}
            >
              {label}
            </button>
          ))}
        </div>

        <div className="reports-controls-row">
          <div className="reports-date-pair">
            <label className="reports-date-field" htmlFor="reports-start-date">
              <span>From</span>
              <input
                id="reports-start-date"
                type="date"
                className="reports-date-input"
                value={startDate}
                max={endDate || undefined}
                onChange={(e) => onChangeStartDate(e.target.value)}
              />
            </label>
            <label className="reports-date-field" htmlFor="reports-end-date">
              <span>To</span>
              <input
                id="reports-end-date"
                type="date"
                className="reports-date-input"
                value={endDate}
                min={startDate || undefined}
                onChange={(e) => onChangeEndDate(e.target.value)}
              />
            </label>
          </div>

          <div className="reports-toolbar-right">
            <label className="reports-compare-toggle" htmlFor="reports-compare-checkbox">
              <input
                id="reports-compare-checkbox"
                type="checkbox"
                checked={comparePrevious}
                onChange={(e) => onToggleCompare(e.target.checked)}
              />
              <span>Compare previous equal-length period</span>
            </label>
            <button
              id="reports-reset-btn"
              type="button"
              className="btn btn-secondary reports-preset-btn"
              disabled={loading}
              onClick={onReset}
            >
              Reset
            </button>
          </div>
        </div>
      </section>

      {/* Filter Validation Error (F05) */}
      {filterValidationError && (
        <div className="onboarding-error-alert reports-error-banner" id="reports-filter-error">
          <div>
            <strong>Invalid date filter:</strong> {filterValidationError}
          </div>
          <button type="button" className="btn btn-secondary" onClick={onReset}>
            Reset to Today
          </button>
        </div>
      )}

      {/* Backend / Auth Error State (never shown alongside stale numbers!) */}
      {error && !filterValidationError && (
        <div className="onboarding-error-alert reports-error-banner" id="reports-error-banner">
          <div>
            <strong>Unable to load report:</strong> {error}
          </div>
          <button type="button" className="btn btn-secondary" onClick={onRefresh}>
            Retry
          </button>
        </div>
      )}

      {/* Loading State */}
      {loading && !displayReport && !error && !filterValidationError && (
        <div className="reports-loading-card" id="reports-loading-state">
          <div
            className="spinner-inline"
            style={{ width: "26px", height: "26px", margin: "0 auto 0.75rem" }}
          />
          <div>Compiling financial reconciliation from local SQLite...</div>
        </div>
      )}

      {/* Report Content */}
      {displayReport && (
        <>
          {/* F09: Explicit Period & Comparison Dates Banner */}
          <div className="reports-period-banner" id="reports-period-banner">
            <span>
              <strong>Current period:</strong> {displayReport.startDate} – {displayReport.endDate} (
              {displayReport.dayCount} {displayReport.dayCount === 1 ? "day" : "days"})
            </span>
            {displayReport.comparison && (
              <span>
                <strong>Compared to:</strong> {displayReport.comparison.prevStartDate} –{" "}
                {displayReport.comparison.prevEndDate} (equal-length preceding period)
              </span>
            )}
          </div>

          {isZeroActivity && (
            <div className="reports-empty-banner" id="reports-empty-banner">
              <span>
                No sales, purchases, returns, settlements, or expenses recorded between{" "}
                <strong>{displayReport.startDate}</strong> and{" "}
                <strong>{displayReport.endDate}</strong> ({displayReport.dayCount}{" "}
                {displayReport.dayCount === 1 ? "day" : "days"}).
              </span>
              <span className="reports-muted-note">
                All period totals below reflect verified zero activity.
              </span>
            </div>
          )}

          {/* Top KPI Grid */}
          <section className="reports-kpi-grid" aria-label="Key period metrics">
            <div className="reports-kpi-card is-emerald" id="reports-kpi-net-sales">
              <div className="reports-kpi-label">NET SALES</div>
              <div className="reports-kpi-value is-emerald">
                {formatCurrencyInr(displayReport.sales.netSalesCents)}
              </div>
              <div className="reports-kpi-meta">
                Gross {formatCurrencyInr(displayReport.sales.grossSalesCents)} •{" "}
                {displayReport.sales.completedSalesCount} sale
                {displayReport.sales.completedSalesCount === 1 ? "" : "s"}
              </div>
              {displayReport.comparison && (
                <div className="reports-kpi-delta">
                  vs {displayReport.comparison.prevStartDate}–{displayReport.comparison.prevEndDate}:{" "}
                  {formatSignedCurrencyInr(displayReport.comparison.netSalesDeltaCents)} (
                  {formatDeltaPct(displayReport.comparison.netSalesDeltaPct)})
                </div>
              )}
            </div>

            <div className="reports-kpi-card is-blue" id="reports-kpi-operating-profit">
              <div className="reports-kpi-label">OPERATING PROFIT</div>
              <div className="reports-kpi-value is-blue">
                {displayReport.profitability.hasReliableCost &&
                displayReport.profitability.operatingProfitCents != null
                  ? formatCurrencyInr(displayReport.profitability.operatingProfitCents)
                  : "Unavailable"}
              </div>
              <div className="reports-kpi-meta">
                {displayReport.profitability.hasReliableCost &&
                displayReport.profitability.grossProfitCents != null
                  ? `Gross Profit ${formatCurrencyInr(displayReport.profitability.grossProfitCents)} − Expenses ${formatCurrencyInr(displayReport.expenses.totalExpensesCents)}`
                  : `Missing/incomplete cost (${displayReport.profitability.missingCostItemsCount} item(s), ${displayReport.profitability.incompleteRecordsCount} record(s))`}
              </div>
              {displayReport.comparison && (
                <div className="reports-kpi-delta">
                  {displayReport.comparison.operatingProfitDeltaCents != null
                    ? `vs prev: ${formatSignedCurrencyInr(displayReport.comparison.operatingProfitDeltaCents)}`
                    : "vs prev: Unavailable"}
                </div>
              )}
            </div>

            <div className="reports-kpi-card is-amber" id="reports-kpi-expenses">
              <div className="reports-kpi-label">OPERATING EXPENSES</div>
              <div className="reports-kpi-value is-amber">
                {formatCurrencyInr(displayReport.expenses.totalExpensesCents)}
              </div>
              <div className="reports-kpi-meta">
                {displayReport.expenses.expensesCount} voucher
                {displayReport.expenses.expensesCount === 1 ? "" : "s"} across{" "}
                {displayReport.expenses.categoryBreakdown.length} categor
                {displayReport.expenses.categoryBreakdown.length === 1 ? "y" : "ies"}
              </div>
              {displayReport.comparison && (
                <div className="reports-kpi-delta">
                  vs prev: {formatSignedCurrencyInr(displayReport.comparison.expensesDeltaCents)} (
                  {formatDeltaPct(displayReport.comparison.expensesDeltaPct)})
                </div>
              )}
            </div>

            <div className="reports-kpi-card is-slate" id="reports-kpi-cash-movement">
              <div className="reports-kpi-label">NET RECORDED MOVEMENT</div>
              <div
                className={`reports-kpi-value ${
                  displayReport.cashMovement.netCashMovementCents >= 0 ? "is-emerald" : "is-rose"
                }`}
              >
                {formatSignedCurrencyInr(displayReport.cashMovement.netCashMovementCents)}
              </div>
              <div className="reports-kpi-meta">
                In {formatCurrencyInr(displayReport.cashMovement.totalInflowsCents)} • Out{" "}
                {formatCurrencyInr(displayReport.cashMovement.totalOutflowsCents)}
              </div>
              {displayReport.comparison && (
                <div className="reports-kpi-delta">
                  vs prev:{" "}
                  {formatSignedCurrencyInr(displayReport.comparison.netCashMovementDeltaCents)}
                </div>
              )}
            </div>
          </section>

          {/* Two-Column Reconciliation Grid */}
          <section className="reports-two-col">
            {/* 1. Sales & Returns */}
            <div className="reports-card" id="reports-sales-card">
              <div className="reports-card-header">
                <h3>Sales &amp; Customer Returns</h3>
                <span
                  className={`reports-badge ${
                    displayReport.sales.salesSplitBalanced ? "is-ok" : "is-warn"
                  }`}
                >
                  {displayReport.sales.salesSplitBalanced ? "Balanced" : "Split Mismatch"}
                </span>
              </div>
              <div className="reports-kv-list">
                <div className="reports-kv-row">
                  <span>Gross Sales ({displayReport.sales.completedSalesCount} bills)</span>
                  <strong>{formatCurrencyInr(displayReport.sales.grossSalesCents)}</strong>
                </div>
                <div className="reports-kv-row">
                  <span>Paid at Sale</span>
                  <strong>{formatCurrencyInr(displayReport.sales.paidAtSaleCents)}</strong>
                </div>
                <div className="reports-kv-row">
                  <span>Credit Extended ({displayReport.sales.creditSalesCount} Khata bills)</span>
                  <strong className="is-amber">
                    {formatCurrencyInr(displayReport.sales.creditExtendedCents)}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>Average Bill Value</span>
                  <strong>{formatCurrencyInr(displayReport.sales.averageBillValueCents)}</strong>
                </div>
                <div className="reports-kv-row">
                  <span>Sold Quantities by Unit</span>
                  <strong>{formatSoldByUnit(displayReport.sales.soldQuantitiesByUnit)}</strong>
                </div>
                <div className="reports-kv-row">
                  <span>
                    Customer Returns ({displayReport.sales.customerReturnsCount}:{" "}
                    {displayReport.sales.linkedCustomerReturnsCount} linked,{" "}
                    {displayReport.sales.standaloneCustomerReturnsCount} standalone)
                  </span>
                  <strong className="is-rose">
                    −{formatCurrencyInr(displayReport.sales.customerReturnsCents)}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>Return Debt Reduced / Cash Refunded</span>
                  <strong>
                    {formatCurrencyInr(displayReport.sales.customerReturnDebtReductionCents)} /{" "}
                    {formatCurrencyInr(displayReport.sales.customerReturnRefundsCents)}
                  </strong>
                </div>
                <div className="reports-kv-row is-total">
                  <span>Net Sales (Gross − Customer Returns)</span>
                  <strong className="is-emerald">
                    {formatCurrencyInr(displayReport.sales.netSalesCents)}
                  </strong>
                </div>
              </div>
            </div>

            {/* 2. Collections & Payment Methods */}
            <div className="reports-card" id="reports-collections-card">
              <div className="reports-card-header">
                <h3>Collections &amp; Payment Methods</h3>
                <span className="reports-badge is-info">
                  Inflows {formatCurrencyInr(displayReport.collections.totalInflowsCents)}
                </span>
              </div>
              <div className="reports-kv-list">
                <div className="reports-kv-row">
                  <span>POS Cash</span>
                  <strong>
                    {formatCurrencyInr(displayReport.collections.salePaymentsCashCents)}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>POS UPI</span>
                  <strong>
                    {formatCurrencyInr(displayReport.collections.salePaymentsUpiCents)}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>POS Card / Bank</span>
                  <strong>
                    {formatCurrencyInr(displayReport.collections.salePaymentsCardBankCents)}
                  </strong>
                </div>
                {displayReport.collections.salePaymentsOtherCents > 0 && (
                  <div className="reports-kv-row">
                    <span>POS Unclassified / Other</span>
                    <strong>
                      {formatCurrencyInr(displayReport.collections.salePaymentsOtherCents)}
                    </strong>
                  </div>
                )}
                <div className="reports-kv-row">
                  <span>
                    Khata Recoveries ({displayReport.collections.creditSettlementsCount}{" "}
                    settlements)
                  </span>
                  <strong className="is-emerald">
                    {formatCurrencyInr(displayReport.collections.totalCreditSettlementsCents)}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>Recoveries Split (Cash / UPI / Bank)</span>
                  <strong>
                    {formatCurrencyInr(displayReport.collections.creditSettlementsCashCents)} /{" "}
                    {formatCurrencyInr(displayReport.collections.creditSettlementsUpiCents)} /{" "}
                    {formatCurrencyInr(displayReport.collections.creditSettlementsCardBankCents)}
                  </strong>
                </div>
                <div className="reports-kv-row is-total">
                  <span>Confirmed Cash Inflows</span>
                  <strong>{formatCurrencyInr(displayReport.collections.cashInflowsCents)}</strong>
                </div>
              </div>
            </div>

            {/* 3. Purchases, Supplier Returns & Payables (F10 & F11) */}
            <div className="reports-card" id="reports-purchases-card">
              <div className="reports-card-header">
                <h3>Purchases &amp; Supplier Payables</h3>
                <span
                  className={`reports-badge ${
                    displayReport.purchasesAndPayables.purchasesSplitBalanced ? "is-ok" : "is-warn"
                  }`}
                >
                  {displayReport.purchasesAndPayables.purchasesSplitBalanced
                    ? "Balanced"
                    : "Split Mismatch"}
                </span>
              </div>
              <div className="reports-kv-list">
                <div className="reports-kv-row">
                  <span>
                    Total Purchases ({displayReport.purchasesAndPayables.purchasesCount})
                  </span>
                  <strong>
                    {formatCurrencyInr(displayReport.purchasesAndPayables.totalPurchasesCents)}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>Status Breakdown (Paid / Partial / Credit)</span>
                  <strong>
                    {displayReport.purchasesAndPayables.fullyPaidPurchasesCount} /{" "}
                    {displayReport.purchasesAndPayables.partiallyPaidPurchasesCount} /{" "}
                    {displayReport.purchasesAndPayables.creditPurchasesCount}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>Paid at Purchase / Credit at Purchase</span>
                  <strong>
                    {formatCurrencyInr(displayReport.purchasesAndPayables.paidAtPurchaseCents)} /{" "}
                    {formatCurrencyInr(displayReport.purchasesAndPayables.creditAtPurchaseCents)}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>
                    Supplier Returns ({displayReport.purchasesAndPayables.supplierReturnsCount}:{" "}
                    {displayReport.purchasesAndPayables.linkedSupplierReturnsCount} linked,{" "}
                    {displayReport.purchasesAndPayables.standaloneSupplierReturnsCount} standalone)
                  </span>
                  <strong>
                    −{formatCurrencyInr(displayReport.purchasesAndPayables.supplierReturnsCents)}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>Payable Reduced (Ledger Debit) / Cash Refunded</span>
                  <strong>
                    {formatCurrencyInr(
                      displayReport.purchasesAndPayables.supplierReturnPayableReductionCents
                    )}{" "}
                    /{" "}
                    {formatCurrencyInr(
                      displayReport.purchasesAndPayables.supplierRefundsReceivedCents
                    )}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>Net Purchases</span>
                  <strong>
                    {formatCurrencyInr(displayReport.purchasesAndPayables.netPurchasesCents)}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>
                    Supplier Dues Settled (
                    {displayReport.purchasesAndPayables.supplierSettlementsCount})
                  </span>
                  <strong>
                    {formatCurrencyInr(displayReport.purchasesAndPayables.supplierSettlementsCents)}
                  </strong>
                </div>
                <div className="reports-kv-row is-total">
                  <span>Total Purchase &amp; Supplier Outflows</span>
                  <strong className="is-rose">
                    {formatCurrencyInr(
                      displayReport.purchasesAndPayables.totalPurchaseOutflowsCents
                    )}
                  </strong>
                </div>
              </div>
            </div>

            {/* 4. Profitability & COGS (F01, F03) */}
            <div className="reports-card" id="reports-profitability-card">
              <div className="reports-card-header">
                <h3>Profitability &amp; Historical COGS</h3>
                <span
                  className={`reports-badge ${
                    displayReport.profitability.hasReliableCost ? "is-ok" : "is-warn"
                  }`}
                >
                  {displayReport.profitability.hasReliableCost
                    ? "Cost Verified"
                    : "Cost Incomplete"}
                </span>
              </div>
              <div className="reports-kv-list">
                <div className="reports-kv-row">
                  <span>Gross COGS (Sale Items)</span>
                  <strong>
                    {displayReport.profitability.grossCogsCents != null
                      ? formatCurrencyInr(displayReport.profitability.grossCogsCents)
                      : "Unavailable"}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>Returned COGS Reversal</span>
                  <strong>
                    {displayReport.profitability.returnedCogsCents != null
                      ? `−${formatCurrencyInr(displayReport.profitability.returnedCogsCents)}`
                      : "Unavailable"}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>Net COGS</span>
                  <strong>
                    {displayReport.profitability.netCogsCents != null
                      ? formatCurrencyInr(displayReport.profitability.netCogsCents)
                      : "Unavailable"}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>Gross Profit / Margin % / Markup %</span>
                  <strong>
                    {displayReport.profitability.grossProfitCents != null
                      ? `${formatCurrencyInr(displayReport.profitability.grossProfitCents)} (${
                          displayReport.profitability.grossMarginPercentage != null
                            ? `${displayReport.profitability.grossMarginPercentage.toFixed(1)}%`
                            : "—"
                        } / ${
                          displayReport.profitability.markupPercentage != null
                            ? `${displayReport.profitability.markupPercentage.toFixed(1)}%`
                            : "—"
                        })`
                      : "Unavailable"}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>Less Operating Expenses</span>
                  <strong className="is-rose">
                    −{formatCurrencyInr(displayReport.expenses.totalExpensesCents)}
                  </strong>
                </div>
                <div className="reports-kv-row is-total">
                  <span>Operating Profit (Gross Profit − Expenses)</span>
                  <strong className="is-blue">
                    {displayReport.profitability.operatingProfitCents != null
                      ? formatCurrencyInr(displayReport.profitability.operatingProfitCents)
                      : "Unavailable"}
                  </strong>
                </div>
              </div>
              {displayReport.profitability.unreliabilityReasons.length > 0 && (
                <div className="reports-warning-box" id="reports-cost-warning-box">
                  <strong>Why profit is unavailable:</strong>
                  <ul>
                    {displayReport.profitability.unreliabilityReasons.map((r, i) => (
                      <li key={i}>{r}</li>
                    ))}
                  </ul>
                </div>
              )}
            </div>

            {/* 5. Honest Cash Movement Reconciliation (F04) */}
            <div className="reports-card" id="reports-cash-movement-card">
              <div className="reports-card-header">
                <h3>Recorded Money &amp; Cash Movement</h3>
                <span
                  className={`reports-badge ${
                    displayReport.cashMovement.isCashClassificationComplete ? "is-ok" : "is-warn"
                  }`}
                >
                  {displayReport.cashMovement.isCashClassificationComplete
                    ? "Cash Classified"
                    : "Cash Incomplete"}
                </span>
              </div>
              <div className="reports-kv-list">
                <div className="reports-kv-row">
                  <span>Confirmed Cash Inflows / Outflows</span>
                  <strong>
                    {formatCurrencyInr(displayReport.cashMovement.confirmedCashInflowsCents)} /{" "}
                    {formatCurrencyInr(displayReport.cashMovement.confirmedCashOutflowsCents)}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>Known Cash Movement (Cash Only)</span>
                  <strong
                    className={
                      displayReport.cashMovement.cashOnlyNetMovementCents >= 0
                        ? "is-emerald"
                        : "is-rose"
                    }
                  >
                    {formatSignedCurrencyInr(displayReport.cashMovement.cashOnlyNetMovementCents)}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>Confirmed Non-Cash Inflows / Outflows (UPI/Card/Bank)</span>
                  <strong>
                    {formatCurrencyInr(displayReport.cashMovement.confirmedNonCashInflowsCents)} /{" "}
                    {formatCurrencyInr(displayReport.cashMovement.confirmedNonCashOutflowsCents)}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>Unclassified Inflows / Outflows (incl. Expenses)</span>
                  <strong className="is-amber">
                    {formatCurrencyInr(displayReport.cashMovement.unclassifiedInflowsCents)} /{" "}
                    {formatCurrencyInr(displayReport.cashMovement.unclassifiedOutflowsCents)}
                  </strong>
                </div>
                <div className="reports-kv-row">
                  <span>Total Outflows (Pur + Supp + Ref + Exp)</span>
                  <strong className="is-rose">
                    −{formatCurrencyInr(displayReport.cashMovement.totalOutflowsCents)}
                  </strong>
                </div>
                <div className="reports-kv-row is-total">
                  <span>Net Recorded Money Movement (All Channels)</span>
                  <strong
                    className={
                      displayReport.cashMovement.netCashMovementCents >= 0
                        ? "is-emerald"
                        : "is-rose"
                    }
                  >
                    {formatSignedCurrencyInr(displayReport.cashMovement.netCashMovementCents)}
                  </strong>
                </div>
              </div>
              {!displayReport.cashMovement.isCashClassificationComplete && (
                <div className="reports-muted-note">
                  Operating expenses do not store a payment channel in Phase 7.7, so they are
                  reported under Unclassified Outflows and excluded from Known Cash Movement.
                </div>
              )}
            </div>

            {/* 6. Operating Expenses Breakdown & Drill-Down (F12) */}
            <div className="reports-card" id="reports-expenses-snapshot-card">
              <div className="reports-card-header">
                <h3>Expense Categories &amp; Live Balances</h3>
                {canViewExpenseDetails && displayReport.expenses.expensesCount > 0 && (
                  <button
                    id="reports-view-all-expenses-btn"
                    type="button"
                    className="btn btn-secondary reports-preset-btn"
                    disabled={loadingExpenseDetails}
                    onClick={() => onLoadExpenseDetails(null)}
                  >
                    {loadingExpenseDetails ? "Loading..." : "View All Details"}
                  </button>
                )}
              </div>

              {displayReport.expenses.categoryBreakdown.length === 0 ? (
                <div className="reports-muted-box">No operating expenses recorded in this period.</div>
              ) : (
                <div className="reports-table-wrap">
                  <table className="items-table reports-table" id="reports-expense-categories-table">
                    <thead>
                      <tr>
                        <th>Category</th>
                        <th className="num">Count</th>
                        <th className="num">Amount</th>
                        <th className="num">Share</th>
                        {canViewExpenseDetails && <th className="num">Details</th>}
                      </tr>
                    </thead>
                    <tbody>
                      {displayReport.expenses.categoryBreakdown.map((cat) => (
                        <tr key={cat.category}>
                          <td>{EXPENSE_CATEGORY_LABELS[cat.category] || cat.category}</td>
                          <td className="num">{cat.count}</td>
                          <td className="num">{formatCurrencyInr(cat.totalCents)}</td>
                          <td className="num">{cat.sharePercentage.toFixed(1)}%</td>
                          {canViewExpenseDetails && (
                            <td className="num">
                              <button
                                type="button"
                                className="btn btn-secondary reports-drill-btn"
                                disabled={loadingExpenseDetails}
                                onClick={() => onLoadExpenseDetails(cat.category)}
                              >
                                View
                              </button>
                            </td>
                          )}
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}

              {expenseDetailsError && (
                <div className="onboarding-error-alert" style={{ margin: 0 }}>
                  {expenseDetailsError}
                </div>
              )}

              {expenseDetails && (
                <div className="reports-drilldown-box" id="reports-expense-drilldown">
                  <div className="reports-card-header">
                    <strong>
                      Expense Vouchers ({expenseDetails.category || "All Categories"} •{" "}
                      {expenseDetails.totalCount} •{" "}
                      {formatCurrencyInr(expenseDetails.totalAmountCents)})
                    </strong>
                    <button
                      type="button"
                      className="btn btn-secondary reports-drill-btn"
                      onClick={onClearExpenseDetails}
                    >
                      Close
                    </button>
                  </div>
                  <div className="reports-table-wrap">
                    <table className="items-table reports-table">
                      <thead>
                        <tr>
                          <th>Title</th>
                          <th>Date / Time</th>
                          <th>Actor</th>
                          <th className="num">Amount</th>
                        </tr>
                      </thead>
                      <tbody>
                        {expenseDetails.items.map((e) => (
                          <tr key={e.id}>
                            <td>
                              <div>{e.expenseName}</div>
                              {e.notes && <div className="reports-muted-note">{e.notes}</div>}
                            </td>
                            <td style={{ whiteSpace: "nowrap" }}>
                              {e.expenseDate}
                              {e.expenseTime ? ` ${e.expenseTime}` : ""}
                            </td>
                            <td>{e.userName || e.userId}</td>
                            <td className="num">{formatCurrencyInr(e.amountCents)}</td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                  {expenseDetails.truncated && (
                    <div className="reports-muted-note">
                      Showing first {expenseDetails.items.length} of {expenseDetails.totalCount}{" "}
                      matching vouchers.
                    </div>
                  )}
                </div>
              )}

              <div className="reports-snapshot-strip">
                <div>
                  <span className="reports-snapshot-label">Live Customer Receivables</span>
                  <strong className="is-amber">
                    {formatCurrencyInr(displayReport.outstandingSnapshot.customerReceivablesCents)}
                  </strong>
                </div>
                <div>
                  <span className="reports-snapshot-label">Live Supplier Payables</span>
                  <strong className="is-rose">
                    {formatCurrencyInr(displayReport.outstandingSnapshot.supplierPayablesCents)}
                  </strong>
                </div>
                <div>
                  <span className="reports-snapshot-label">Net Working Receivable</span>
                  <strong>
                    {formatSignedCurrencyInr(
                      displayReport.outstandingSnapshot.netWorkingReceivableCents
                    )}
                  </strong>
                </div>
              </div>
            </div>
          </section>

          {/* Product Performance Section (F07, F08) */}
          <section className="reports-card" id="reports-product-performance-card">
            <div className="reports-card-header">
              <div>
                <h3>Product Performance</h3>
                <p className="reports-card-sub">
                  Net of customer returns in selected period
                  {productTab === "profit" &&
                    displayReport.productPerformance.unreliableCostProductsCount > 0 &&
                    ` • ${displayReport.productPerformance.unreliableCostProductsCount} product(s) excluded due to unavailable historical cost`}
                </p>
              </div>
              <div className="reports-segment-group" role="tablist" aria-label="Product ranking mode">
                <button
                  type="button"
                  role="tab"
                  aria-selected={productTab === "qty"}
                  className={`reports-segment-btn${productTab === "qty" ? " is-active" : ""}`}
                  onClick={() => setProductTab("qty")}
                >
                  Top by Qty
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={productTab === "rev"}
                  className={`reports-segment-btn${productTab === "rev" ? " is-active" : ""}`}
                  onClick={() => setProductTab("rev")}
                >
                  Top by Revenue
                </button>
                <button
                  id="reports-tab-top-profit"
                  type="button"
                  role="tab"
                  aria-selected={productTab === "profit"}
                  className={`reports-segment-btn${productTab === "profit" ? " is-active" : ""}`}
                  onClick={() => setProductTab("profit")}
                >
                  Top by Profit
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={productTab === "low"}
                  className={`reports-segment-btn${productTab === "low" ? " is-active" : ""}`}
                  onClick={() => setProductTab("low")}
                >
                  Low Velocity
                </button>
              </div>
            </div>

            {productTab === "qty" && (
              <div className="reports-muted-note">
                Note: Each row shows its own measurement unit; quantities across incompatible units
                (e.g. kg vs packets) are not directly comparable.
              </div>
            )}

            {activeProducts.length === 0 ? (
              <div className="reports-muted-box">
                {productTab === "profit"
                  ? "No products with verified historical cost in this period."
                  : "No product activity in this period."}
              </div>
            ) : (
              <div className="reports-table-wrap">
                <table className="items-table reports-table" id="reports-product-performance-table">
                  <thead>
                    <tr>
                      <th>Product</th>
                      <th className="num">Stock</th>
                      <th className="num">Net Sold</th>
                      <th className="num">Net Revenue</th>
                      <th className="num">Gross Profit</th>
                      <th className="num">Margin %</th>
                    </tr>
                  </thead>
                  <tbody>
                    {activeProducts.map((p) => (
                      <tr key={p.productId}>
                        <td className="product-name">{p.productName}</td>
                        <td className="num">{formatStockWithUnit(p.currentStockMillie, p.unit)}</td>
                        <td className="num">
                          {formatStockWithUnit(p.netQuantitySoldMillie, p.unit)}
                        </td>
                        <td className="num">{formatCurrencyInr(p.netRevenueCents)}</td>
                        <td className="num">
                          {p.hasReliableCost && p.grossProfitCents != null
                            ? formatCurrencyInr(p.grossProfitCents)
                            : "Unavailable"}
                        </td>
                        <td className="num">
                          {p.hasReliableCost && p.marginPercentage != null
                            ? `${p.marginPercentage.toFixed(1)}%`
                            : "—"}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </section>

          {/* Daily Trend & Credit Sales */}
          <section className="reports-two-col">
            <div className="reports-card" id="reports-daily-trend-card">
              <div className="reports-card-header">
                <h3>Daily Breakdown ({displayReport.dailyTrend.length} days)</h3>
              </div>
              <div className="reports-table-wrap">
                <table className="items-table reports-table" id="reports-daily-trend-table">
                  <thead>
                    <tr>
                      <th>Date</th>
                      <th className="num">Gross Sales</th>
                      <th className="num">Net Sales</th>
                      <th className="num">Expenses</th>
                      <th className="num">Net Movement</th>
                    </tr>
                  </thead>
                  <tbody>
                    {displayReport.dailyTrend.map((d) => (
                      <tr key={d.date}>
                        <td style={{ fontFamily: "var(--font-mono)", whiteSpace: "nowrap" }}>
                          {d.date}
                        </td>
                        <td className="num">{formatCurrencyInr(d.grossSalesCents)}</td>
                        <td className="num">{formatCurrencyInr(d.netSalesCents)}</td>
                        <td className="num">{formatCurrencyInr(d.expensesCents)}</td>
                        <td className="num">
                          {formatSignedCurrencyInr(d.netCashMovementCents)}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>

            <div className="reports-card" id="reports-credit-sales-card">
              <div className="reports-card-header">
                <h3>Credit Sales in Period ({displayReport.creditSalesDetails.length})</h3>
              </div>
              {displayReport.creditSalesDetails.length === 0 ? (
                <div className="reports-muted-box">No credit sales recorded in this period.</div>
              ) : (
                <div className="reports-table-wrap">
                  <table className="items-table reports-table" id="reports-credit-sales-table">
                    <thead>
                      <tr>
                        <th>Sale #</th>
                        <th>Customer</th>
                        <th>Date</th>
                        <th className="num">Credit</th>
                        <th className="num">Total</th>
                      </tr>
                    </thead>
                    <tbody>
                      {displayReport.creditSalesDetails.map((tx) => (
                        <tr key={tx.saleId}>
                          <td style={{ fontFamily: "var(--font-mono)", whiteSpace: "nowrap" }}>
                            {tx.saleNumber}
                          </td>
                          <td>{tx.customerName}</td>
                          <td style={{ whiteSpace: "nowrap" }}>
                            {formatHistoryDateTime(tx.timestamp)}
                          </td>
                          <td className="num is-amber">
                            {formatCurrencyInr(tx.creditAmountCents)}
                          </td>
                          <td className="num">{formatCurrencyInr(tx.totalAmountCents)}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </div>
          </section>
        </>
      )}
    </main>
  );
};
