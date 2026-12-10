import type { StockCorrectionHistoryItem } from "@merchant-os/shared";
import { formatStockAuditQuantities, type AuditDeltaTone } from "../utils/stock-display";
import { formatHistoryDate, formatHistoryDateTime, formatHistoryTime } from "../utils/timestamps";

export interface StockAdjustmentsAuditLogProps {
  totalCount: number;
  items: StockCorrectionHistoryItem[];
  searchQuery: string;
  onSearchQueryChange: (value: string) => void;
}

export interface AuditLogEntryPresentation {
  adjustmentDisplay: string;
  stockBeforeDisplay: string;
  stockAfterDisplay: string;
  deltaTone: AuditDeltaTone;
  reasonClassName: string;
  dateLabel: string;
  timeLabel: string;
  dateTimeLabel: string;
  adminLabel: string;
  noteLabel: string;
}

const REASON_CLASS_MAP: Record<string, string> = {
  DAMAGED: "stock-reason-badge stock-reason-damaged",
  EXPIRED: "stock-reason-badge stock-reason-expired",
  LOST: "stock-reason-badge stock-reason-lost",
  MISCOUNT: "stock-reason-badge stock-reason-miscount",
};

/**
 * Computes unit-aware, sign-aware, and timezone-consistent display fields for
 * a physical stock adjustment audit log entry across desktop table and mobile cards.
 */
export function formatAuditLogEntry(item: StockCorrectionHistoryItem): AuditLogEntryPresentation {
  const quantities = formatStockAuditQuantities(
    item.quantityChange,
    item.quantityBefore,
    item.quantityAfter,
    item.unit
  );

  return {
    ...quantities,
    reasonClassName: REASON_CLASS_MAP[item.reason] ?? "stock-reason-badge stock-reason-default",
    dateLabel: formatHistoryDate(item.createdAt),
    timeLabel: formatHistoryTime(item.createdAt),
    dateTimeLabel: formatHistoryDateTime(item.createdAt),
    adminLabel: item.adminUsername?.trim() || "—",
    noteLabel: item.note?.trim() || "—",
  };
}

export function StockAdjustmentsAuditLog({
  totalCount,
  items,
  searchQuery,
  onSearchQueryChange,
}: StockAdjustmentsAuditLogProps) {
  return (
    <section className="panel-card stock-audit-panel">
      <div className="panel-header stock-audit-panel-header">
        <div>
          <h2 className="panel-title">Stock Adjustments Audit Log</h2>
          <p className="panel-desc">
            Authoritative audit ledger of all physical adjustments and shrinkage records.
          </p>
        </div>
        <div className="font-mono stock-audit-count-pill">
          {totalCount} total adjustments
        </div>
      </div>

      <div className="stock-audit-search-wrap">
        <input
          type="text"
          aria-label="Search stock adjustments audit log"
          placeholder="Search by product, reason, note, or admin..."
          value={searchQuery}
          onChange={(e) => onSearchQueryChange(e.target.value)}
          className="form-control stock-audit-search-input"
        />
      </div>

      {items.length === 0 ? (
        <div className="stock-audit-empty">
          {totalCount === 0
            ? "No stock adjustments recorded yet."
            : "No stock adjustments match your search."}
        </div>
      ) : (
        <>
          {/* Desktop Audit Table (> 1024px) */}
          <div className="stock-audit-table-wrap">
            <table className="stock-audit-table">
              <colgroup>
                <col className="col-audit-product" />
                <col className="col-audit-reason" />
                <col className="col-audit-delta" />
                <col className="col-audit-before" />
                <col className="col-audit-after" />
                <col className="col-audit-admin" />
                <col className="col-audit-note" />
                <col className="col-audit-date" />
              </colgroup>
              <thead>
                <tr>
                  <th>Product</th>
                  <th>Reason</th>
                  <th className="num">Adjustment</th>
                  <th className="num">Stock Before</th>
                  <th className="num">Stock After</th>
                  <th>Authorized By</th>
                  <th>Audit Note</th>
                  <th>Date &amp; Time</th>
                </tr>
              </thead>
              <tbody>
                {items.map((item) => {
                  const entry = formatAuditLogEntry(item);
                  return (
                    <tr key={item.id}>
                      <td className="stock-audit-product-cell">{item.productName}</td>
                      <td>
                        <span className={entry.reasonClassName}>{item.reason}</span>
                      </td>
                      <td className={`num font-mono stock-delta-cell stock-delta-${entry.deltaTone}`}>
                        {entry.adjustmentDisplay}
                      </td>
                      <td className="num font-mono stock-before-cell">
                        {entry.stockBeforeDisplay}
                      </td>
                      <td className="num font-mono stock-after-cell">
                        {entry.stockAfterDisplay}
                      </td>
                      <td className="stock-audit-admin-cell">{entry.adminLabel}</td>
                      <td className="stock-audit-note-cell">{entry.noteLabel}</td>
                      <td className="stock-audit-date-cell font-mono">
                        <span className="stock-audit-date-line">{entry.dateLabel}</span>
                        {entry.timeLabel && (
                          <span className="stock-audit-time-line">{entry.timeLabel}</span>
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>

          {/* Responsive Adjustment Cards (<= 1024px) */}
          <div className="stock-audit-cards">
            {items.map((item) => {
              const entry = formatAuditLogEntry(item);
              return (
                <article key={item.id} className="stock-audit-card">
                  <header className="stock-audit-card-header">
                    <div className="stock-audit-card-product">{item.productName}</div>
                    <div className="stock-audit-card-datetime font-mono">
                      {entry.dateTimeLabel}
                    </div>
                  </header>

                  <div className="stock-audit-card-adjustment">
                    <span className={entry.reasonClassName}>{item.reason}</span>
                    <span
                      className={`font-mono stock-audit-card-delta stock-delta-${entry.deltaTone}`}
                    >
                      {entry.adjustmentDisplay}
                    </span>
                  </div>

                  <div className="stock-audit-card-movement">
                    <div className="stock-audit-movement-point">
                      <span className="stock-audit-movement-label">Stock Before</span>
                      <span className="font-mono stock-before-cell">
                        {entry.stockBeforeDisplay}
                      </span>
                    </div>
                    <span className="stock-audit-movement-arrow" aria-hidden="true">
                      &rarr;
                    </span>
                    <div className="stock-audit-movement-point stock-audit-movement-after">
                      <span className="stock-audit-movement-label">Stock After</span>
                      <span className="font-mono stock-after-cell">
                        {entry.stockAfterDisplay}
                      </span>
                    </div>
                  </div>

                  <div className="stock-audit-card-audit">
                    <div className="stock-audit-card-meta-row">
                      <span className="stock-audit-card-meta-label">Authorized By</span>
                      <span className="stock-audit-card-meta-value">{entry.adminLabel}</span>
                    </div>
                    <div className="stock-audit-card-meta-row">
                      <span className="stock-audit-card-meta-label">Audit Note</span>
                      <span className="stock-audit-card-meta-value stock-audit-card-note">
                        {entry.noteLabel}
                      </span>
                    </div>
                  </div>
                </article>
              );
            })}
          </div>
        </>
      )}
    </section>
  );
}
