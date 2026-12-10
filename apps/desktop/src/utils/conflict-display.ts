/**
 * Pure display/conversion helpers for Sync Conflict Center customer credit payloads.
 * Preserves exact integer `currentCreditCents` contract fields while presenting
 * user-friendly rupee currency in the UI.
 */

export function formatConflictCreditBalance(cents: number | null | undefined): string {
  const safeCents = typeof cents === "number" && Number.isFinite(cents) ? cents : 0;
  const sign = safeCents < 0 ? "-" : "";
  const formatted = (Math.abs(safeCents) / 100).toLocaleString("en-IN", {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  });
  return `${sign}₹${formatted}`;
}

export function formatCentsForRupeeInput(cents: number | null | undefined): string {
  const safeCents = typeof cents === "number" && Number.isFinite(cents) ? cents : 0;
  return (safeCents / 100).toFixed(2);
}

export function parseRupeesInputToCents(rupeeText: string): number {
  const trimmed = rupeeText.trim();
  if (!trimmed) return 0;
  const parsed = Number(trimmed);
  if (!Number.isFinite(parsed)) return 0;
  return Math.round(parsed * 100);
}
