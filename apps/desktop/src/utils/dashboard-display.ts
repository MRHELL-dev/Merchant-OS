/**
 * Pure presentation helpers for Dashboard KPI currency values.
 * Applies Indian rupee (`en-IN`) grouping without altering underlying cents or rounding away non-zero paise.
 */
export function formatDashboardSubRupeeAmount(cents: number): string {
  const safeCents = typeof cents === "number" && Number.isFinite(cents) ? cents : 0;
  const hasFractionalPaise = Math.round(Math.abs(safeCents)) % 100 !== 0;
  const rupees = Math.abs(safeCents) / 100;
  const formatted = rupees.toLocaleString("en-IN", {
    minimumFractionDigits: hasFractionalPaise ? 2 : 0,
    maximumFractionDigits: 2,
  });
  return `${safeCents < 0 ? "-" : ""}₹${formatted}`;
}
