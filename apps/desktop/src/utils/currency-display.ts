const inrCurrencyFormatter = new Intl.NumberFormat("en-IN", {
  minimumFractionDigits: 2,
  maximumFractionDigits: 2,
});

/**
 * Formats integer paise/cents using Indian Rupee grouping (`en-IN`) with 2 decimal places
 * (e.g., 4500000 -> "₹45,000.00", 28500000 -> "₹2,85,000.00", -12550 -> "-₹125.50").
 */
export function formatCurrencyInr(cents: number | null | undefined): string {
  const safeCents = typeof cents === "number" && Number.isFinite(cents) ? cents : 0;
  if (Number.isSafeInteger(safeCents) && Math.abs(safeCents) >= 2 ** 52) {
    const digits = Math.abs(safeCents).toString();
    const whole = Number(digits.slice(0, -2)).toLocaleString("en-IN");
    return (safeCents < 0 ? "-" : "") + "₹" + whole + "." + digits.slice(-2);
  }
  const sign = safeCents < 0 ? "-" : "";
  return `${sign}₹${inrCurrencyFormatter.format(Math.abs(safeCents) / 100)}`;
}

/**
 * Formats a signed currency delta with explicit "+" for non-negative values or "-" for negative values
 * (e.g., 4500000 -> "+₹45,000.00", -4500000 -> "-₹45,000.00").
 */
export function formatSignedCurrencyInr(cents: number | null | undefined): string {
  const safeCents = typeof cents === "number" && Number.isFinite(cents) ? cents : 0;
  const prefix = safeCents >= 0 ? "+" : "-";
  return `${prefix}₹${inrCurrencyFormatter.format(Math.abs(safeCents) / 100)}`;
}

/**
 * Formats an already-converted rupee amount using Indian Rupee grouping (`en-IN`) with 2 decimals
 * (e.g., 285000 -> "₹2,85,000.00").
 */
export function formatRupeesInr(rupees: number | null | undefined): string {
  const safeRupees = typeof rupees === "number" && Number.isFinite(rupees) ? rupees : 0;
  const sign = safeRupees < 0 ? "-" : "";
  return `${sign}₹${inrCurrencyFormatter.format(Math.abs(safeRupees))}`;
}

/**
 * Computes `Math.round((quantityMillie * unitPriceCents) / 1000)` and formats in INR.
 */
export function formatLineTotalInr(
  quantityMillie: number | null | undefined,
  unitPriceCents: number | null | undefined
): string {
  const safeQty = typeof quantityMillie === "number" && Number.isFinite(quantityMillie) ? quantityMillie : 0;
  const safePrice = typeof unitPriceCents === "number" && Number.isFinite(unitPriceCents) ? unitPriceCents : 0;
  return formatCurrencyInr(Math.round((safeQty * safePrice) / 1000));
}

// Parse decimal digits directly. Grouped paste must use valid Indian grouping.
export function parseExpensePaise(value: string): number | null {
  const match = /^(\d+|\d{1,2}(?:,\d{2})*,\d{3})?(?:\.(\d{1,2}))?$/.exec(value.trim());
  if (!match) return null;
  const whole = (match[1] || "0").replaceAll(",", "");
  const paise = Number(whole + (match[2] || "").padEnd(2, "0"));
  return Number.isSafeInteger(paise) && paise > 0 ? paise : null;
}
