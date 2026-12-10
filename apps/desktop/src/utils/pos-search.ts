import type { ProductForSale } from "@merchant-os/shared";

export interface PosCartItem {
  id: string;
  productId: string;
  productName: string;
  productType: "PACKAGED" | "LOOSE";
  unit: string;
  quantityDisplay: string;
  quantityMillie: number;
  sellingPriceCents: number;
  availableStockMillie: number;
}

export type AddToPosCartResult<T extends PosCartItem> =
  | { ok: true; cart: T[]; message: string }
  | { ok: false; error: string };

const DEFAULT_POS_SEARCH_LIMIT = 50;
const MAX_POS_SEARCH_LIMIT = 100;

export function clampPosSearchLimit(limit?: number): number {
  if (typeof limit !== "number" || !Number.isFinite(limit)) {
    return DEFAULT_POS_SEARCH_LIMIT;
  }
  return Math.min(MAX_POS_SEARCH_LIMIT, Math.max(1, Math.floor(limit)));
}

/**
 * Browser-preview / offline fallback POS search matching backend ranking:
 * 0: exact barcode match
 * 1: exact case-insensitive name match
 * 2: prefix name match
 * 3: partial name or barcode match
 */
export function filterProductsForPosLocal<T extends ProductForSale>(
  products: readonly T[],
  query: string,
  limit: number = DEFAULT_POS_SEARCH_LIMIT
): T[] {
  const boundedLimit = clampPosSearchLimit(limit);
  const trimmed = query.trim();
  const compareTieBreak = (a: T, b: T) =>
    a.name.localeCompare(b.name) || a.id.localeCompare(b.id);

  if (!trimmed) {
    return [...products].sort(compareTieBreak).slice(0, boundedLimit);
  }

  const lower = trimmed.toLowerCase();
  const rankProduct = (p: T): number | null => {
    const nameLower = p.name.toLowerCase();
    const barcodeTrimmed = (p.barcode ?? "").trim();
    const barcodeLower = barcodeTrimmed.toLowerCase();

    const exactBarcode = barcodeTrimmed.length > 0 && barcodeTrimmed === trimmed;
    const partialBarcode = barcodeLower.length > 0 && barcodeLower.includes(lower);
    const exactName = nameLower === lower;
    const prefixName = nameLower.startsWith(lower);
    const partialName = nameLower.includes(lower);

    if (!exactBarcode && !partialBarcode && !partialName) {
      return null;
    }
    if (exactBarcode) return 0;
    if (exactName) return 1;
    if (prefixName) return 2;
    return 3;
  };

  return products
    .map((product) => ({ product, rank: rankProduct(product) }))
    .filter((entry): entry is { product: T; rank: number } => entry.rank !== null)
    .sort((a, b) => a.rank - b.rank || compareTieBreak(a.product, b.product))
    .slice(0, boundedLimit)
    .map((entry) => entry.product);
}

/**
 * Pure cart update helper preserving Merchant OS unit, increment, stock cap,
 * and unique-productId (no duplicate rows) rules.
 */
export function addProductToPosCart<T extends PosCartItem>(
  cart: readonly T[],
  prod: ProductForSale
): AddToPosCartResult<T> {
  if (prod.currentQuantity <= 0) {
    return { ok: false, error: `"${prod.name}" is out of stock!` };
  }

  const existingIndex = cart.findIndex((item) => item.productId === prod.id);
  if (existingIndex >= 0) {
    const updated = [...cart];
    const current = updated[existingIndex]!;
    const liveAvailableStock = prod.currentQuantity;
    const step = prod.productType === "LOOSE" ? 500 : 1000;
    const newQty = current.quantityMillie + step;

    if (newQty > liveAvailableStock) {
      const formattedStock =
        liveAvailableStock === 0
          ? "0"
          : (liveAvailableStock / 1000).toFixed(3).replace(/\.?0+$/, "");
      const trimmedUnit = (prod.unit ?? "").trim();
      const unitSuffix = trimmedUnit && !/^\d/.test(trimmedUnit) ? ` ${trimmedUnit}` : "";
      return {
        ok: false,
        error: `Cannot exceed available stock of ${formattedStock}${unitSuffix}`,
      };
    }

    updated[existingIndex] = {
      ...current,
      quantityMillie: newQty,
      quantityDisplay: (newQty / 1000).toString(),
      availableStockMillie: liveAvailableStock,
    };
    return {
      ok: true,
      cart: updated,
      message: `Added ${prod.name} to cart`,
    };
  }

  const defaultQty = 1000;
  const newItem = {
    id: `pos_row_${Date.now()}_${Math.random().toString(36).substring(2, 5)}`,
    productId: prod.id,
    productName: prod.name,
    productType: prod.productType,
    unit: prod.unit,
    quantityDisplay: (defaultQty / 1000).toString(),
    quantityMillie: defaultQty,
    sellingPriceCents: prod.sellingPriceCents,
    availableStockMillie: prod.currentQuantity,
  } as T;

  return {
    ok: true,
    cart: [...cart, newItem],
    message: `Added ${prod.name} to cart`,
  };
}
