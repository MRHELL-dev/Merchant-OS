import type { ProductType } from "@merchant-os/shared";

/**
 * Returns true when a configured product unit is a readable unit label
 * (e.g. "packets", "pcs", "kg", "litre") rather than a bare numeric value or
 * leading-digit pack weight/size (e.g. "150", "100", "150g", "500ml").
 */
export function shouldAppendUnitToStock(unit: string | null | undefined): boolean {
  const trimmed = (unit ?? "").trim();
  if (!trimmed) return false;
  return !/^\d/.test(trimmed);
}

/**
 * Formats a millie-unit stock or threshold quantity for the Product Catalog,
 * preserving fractional precision (e.g., 0.125 kg) and stripping bare numeric pack sizes.
 */
export function formatCatalogStockValue(
  quantityMillie: number,
  _productType: ProductType,
  unit: string | null | undefined
): string {
  return formatStockWithUnit(quantityMillie, unit);
}

/**
 * Formats a millie-unit quantity for Morning Stock Alert cells cleanly:
 * omits trailing `.00` on whole numbers, preserves fractional weight precision (e.g., 0.125 kg),
 * and suppresses unexplained numeric pack-size units.
 */
export function formatUrgentStockValue(
  quantityMillie: number,
  unit: string | null | undefined
): string {
  return formatStockWithUnit(quantityMillie, unit);
}

/**
 * Formats a millie-unit stock quantity into a clean human-readable number:
 * whole numbers omit decimals (140000 -> "140"), while meaningful fractions
 * preserve up to 3 decimals without trailing zeros (89500 -> "89.5", 125 -> "0.125").
 */
export function formatStockQuantity(quantityMillie: number): string {
  const safe = typeof quantityMillie === "number" && Number.isFinite(quantityMillie) ? quantityMillie : 0;
  if (Math.abs(safe) < 0.5) return "0";
  const formatted = (safe / 1000).toFixed(3).replace(/\.?0+$/, "");
  return formatted === "-0" ? "0" : formatted;
}

/**
 * Formats a millie-unit quantity with its configured unit when that unit is a
 * readable label, omitting bare numeric or leading-digit unit strings.
 */
export function formatStockWithUnit(
  quantityMillie: number,
  unit: string | null | undefined
): string {
  const qtyFormatted = formatStockQuantity(quantityMillie);
  const trimmedUnit = (unit ?? "").trim();
  return shouldAppendUnitToStock(trimmedUnit) ? `${qtyFormatted} ${trimmedUnit}` : qtyFormatted;
}

/**
 * Formats a millie-unit adjustment delta with sign (+ for increases, - preserved
 * for decreases, unsigned 0 when unchanged) and unit-aware formatting.
 */
export function formatStockDeltaWithUnit(
  deltaMillie: number,
  unit: string | null | undefined
): string {
  const formatted = formatStockWithUnit(deltaMillie, unit);
  return deltaMillie > 0 ? `+${formatted}` : formatted;
}

/**
 * Formats an option label for the Physical Stock Adjustment product selector.
 */
export function formatStockAdjustmentOptionLabel(
  productName: string,
  quantityMillie: number,
  unit: string | null | undefined
): string {
  return `${productName} — Current Stock: ${formatStockWithUnit(quantityMillie, unit)}`;
}

export type AuditDeltaTone = "positive" | "negative" | "neutral";

export interface StockAuditQuantityPresentation {
  adjustmentDisplay: string;
  stockBeforeDisplay: string;
  stockAfterDisplay: string;
  deltaTone: AuditDeltaTone;
}

/**
 * Formats Adjustment, Stock Before, and Stock After values for the Stock Adjustments Audit Log
 * using shared unit-aware formatters, preserving positive/negative/zero distinction.
 */
export function formatStockAuditQuantities(
  quantityChangeMillie: number,
  quantityBeforeMillie: number,
  quantityAfterMillie: number,
  unit: string | null | undefined
): StockAuditQuantityPresentation {
  return {
    adjustmentDisplay: formatStockDeltaWithUnit(quantityChangeMillie, unit),
    stockBeforeDisplay: formatStockWithUnit(quantityBeforeMillie, unit),
    stockAfterDisplay: formatStockWithUnit(quantityAfterMillie, unit),
    deltaTone:
      quantityChangeMillie > 0 ? "positive" : quantityChangeMillie < 0 ? "negative" : "neutral",
  };
}

/**
 * Formats available stock shown on POS product cards ("Stock: 140", "Stock: 89.5 kg", or "OUT").
 */
export function formatPosCardStockLabel(
  quantityMillie: number,
  unit: string | null | undefined
): string {
  if (quantityMillie <= 0) return "OUT";
  return `Stock: ${formatStockWithUnit(quantityMillie, unit)}`;
}

/**
 * Formats the Product Catalog / Detail unit display cell:
 * preserves readable units and pack-size labels (e.g., "kg", "packets", "150g"),
 * while replacing bare numeric tokens (e.g., "150", "100", "50") or empty strings with "—".
 */
export function formatProductUnitCell(unit: string | null | undefined): string {
  const trimmed = (unit ?? "").trim();
  if (!trimmed || /^\d+(\.\d+)?$/.test(trimmed)) return "—";
  return trimmed;
}

/**
 * Formats a unit price / cost label with `en-IN` rupee grouping and unit awareness
 * (e.g., "₹15.00 / piece", "₹80.00 / kg", or "₹15.00" when numeric unit has no type context).
 */
export function formatUnitPriceLabel(
  priceCents: number,
  unit: string | null | undefined,
  productType?: ProductType
): string {
  const safeCents = typeof priceCents === "number" && Number.isFinite(priceCents) ? priceCents : 0;
  const sign = safeCents < 0 ? "-" : "";
  const formatted = (Math.abs(safeCents) / 100).toLocaleString("en-IN", {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  });
  const basePrice = `${sign}₹${formatted}`;
  const trimmed = (unit ?? "").trim();

  if (shouldAppendUnitToStock(trimmed)) {
    const normalized =
      productType === "PACKAGED" && (trimmed.toLowerCase() === "pcs" || trimmed.toLowerCase() === "piece")
        ? "piece"
        : trimmed;
    return `${basePrice} / ${normalized}`;
  }

  return productType === "PACKAGED" ? `${basePrice} / piece` : basePrice;
}

/**
 * Formats a stock availability badge with exact unit preservation
 * (e.g., "0.125 kg in stock", "140 in stock", "10 packets in stock").
 */
export function formatStockBadgeInStock(
  quantityMillie: number,
  unit: string | null | undefined
): string {
  return `${formatStockWithUnit(quantityMillie, unit)} in stock`;
}

/**
 * Returns " (<unit>)" only when the unit string is a readable label, or "" for numeric pack tokens.
 */
export function formatProductOptionSuffix(unit: string | null | undefined): string {
  const trimmed = (unit ?? "").trim();
  return shouldAppendUnitToStock(trimmed) ? ` (${trimmed})` : "";
}

/**
 * Formats the selling price label for POS product cards (e.g., "₹15.00 / piece" or "₹80.00 / kg"),
 * omitting numeric pack-size unit strings and defaulting packaged items cleanly to "piece".
 */
export function formatPosSellingPriceLabel(
  sellingPriceCents: number,
  productType: ProductType,
  unit: string | null | undefined
): string {
  return formatUnitPriceLabel(sellingPriceCents, unit, productType);
}

/**
 * Returns a readable unit suffix beside the POS cart quantity input, or null when `unit`
 * holds a bare numeric or pack-size token (such as "100", "150", "50", or "150g").
 */
export function getPosCartUnitSuffix(unit: string | null | undefined): string | null {
  const trimmed = (unit ?? "").trim();
  return shouldAppendUnitToStock(trimmed) ? trimmed : null;
}
