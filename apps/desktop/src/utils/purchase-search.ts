import type { ProductForPurchase } from "@merchant-os/shared";

export interface PurchaseCartItem {
  id: string;
  productId: string;
  productName: string;
  productType: "PACKAGED" | "LOOSE";
  unit: string;
  quantityDisplay: string;
  quantityMillie: number;
  unitCostRupees: string;
  unitCostCents: number;
}

export interface AddToPurchaseCartResult<T extends PurchaseCartItem> {
  cart: T[];
  message: string;
}

/**
 * Pure Purchase cart update helper preserving Merchant OS quantity (+1000 millie-units),
 * existing buying price, 0-stock restock eligibility, and unique-productId (no duplicate rows).
 */
export function addProductToPurchaseCart<T extends PurchaseCartItem>(
  cart: readonly T[],
  prod: ProductForPurchase
): AddToPurchaseCartResult<T> {
  const existingIndex = cart.findIndex((item) => item.productId === prod.id);
  if (existingIndex >= 0) {
    const updated = [...cart];
    const current = updated[existingIndex]!;
    const newQty = current.quantityMillie + 1000;
    updated[existingIndex] = {
      ...current,
      quantityMillie: newQty,
      quantityDisplay: (newQty / 1000).toString(),
    };
    return {
      cart: updated,
      message: `Added ${prod.name} to purchase`,
    };
  }

  const defaultQtyMillie = 1000;
  const newItem = {
    id: `pur_row_${Date.now()}_${Math.random().toString(36).substring(2, 5)}`,
    productId: prod.id,
    productName: prod.name,
    productType: prod.productType,
    unit: prod.unit,
    quantityDisplay: (defaultQtyMillie / 1000).toString(),
    quantityMillie: defaultQtyMillie,
    unitCostRupees: (prod.costPriceCents / 100).toFixed(2),
    unitCostCents: prod.costPriceCents,
  } as T;

  return {
    cart: [...cart, newItem],
    message: `Added ${prod.name} to purchase`,
  };
}

/** Mirrors existing Purchase subtotal calculation in cents without altering rounding rules. */
export function calculatePurchaseSubtotalCents(
  items: readonly Pick<PurchaseCartItem, "quantityMillie" | "unitCostCents">[]
): number {
  return items.reduce((acc, item) => {
    const lineTotal = Math.round((item.quantityMillie * item.unitCostCents) / 1000);
    return acc + lineTotal;
  }, 0);
}
