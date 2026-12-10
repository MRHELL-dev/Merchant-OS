import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import type { ProductForPurchase } from "@merchant-os/shared";
import { filterProductsForPosLocal } from "../src/utils/pos-search.ts";
import {
  addProductToPurchaseCart,
  calculatePurchaseSubtotalCents,
  type PurchaseCartItem,
} from "../src/utils/purchase-search.ts";

const samplePurchaseProducts: ProductForPurchase[] = [
  {
    id: "pur_p1",
    name: "Basmati Rice 25kg Bag",
    productType: "PACKAGED",
    unit: "pcs",
    costPriceCents: 180000,
    sellingPriceCents: 220000,
    currentQuantity: 10000,
    barcode: "890100000001",
  },
  {
    id: "pur_p2",
    name: "Mustard Oil Pure",
    productType: "LOOSE",
    unit: "litre",
    costPriceCents: 14000,
    sellingPriceCents: 17500,
    currentQuantity: 50000,
    barcode: "890100000002",
  },
  {
    id: "pur_p3",
    name: "Zero Stock Basmati Rice",
    productType: "PACKAGED",
    unit: "pcs",
    costPriceCents: 42000,
    sellingPriceCents: 50000,
    currentQuantity: 0,
    barcode: "890200000777",
  },
];

test("Purchase search supports full name, partial name, exact barcode, partial barcode, and empty results", () => {
  // Full product name
  const full = filterProductsForPosLocal(samplePurchaseProducts, "Mustard Oil Pure");
  assert.deepEqual(
    full.map((p) => p.id),
    ["pur_p2"]
  );

  // Case-insensitive partial product name (prefix ranked before substring)
  const partialName = filterProductsForPosLocal(samplePurchaseProducts, "  bAsMaTi  ");
  assert.deepEqual(
    partialName.map((p) => p.id),
    ["pur_p1", "pur_p3"]
  );

  // Exact barcode match
  const exactBarcode = filterProductsForPosLocal(samplePurchaseProducts, "890200000777");
  assert.deepEqual(
    exactBarcode.map((p) => p.id),
    ["pur_p3"]
  );

  // Partial barcode match
  const partialBarcode = filterProductsForPosLocal(samplePurchaseProducts, "890100");
  assert.deepEqual(
    partialBarcode.map((p) => p.id),
    ["pur_p1", "pur_p2"]
  );

  // No matching product
  const none = filterProductsForPosLocal(samplePurchaseProducts, "nonexistent-sku");
  assert.deepEqual(none, []);
});

test("addProductToPurchaseCart allows zero-stock restock, prevents duplicates, preserves custom cost, and computes totals", () => {
  let items: PurchaseCartItem[] = [];

  // 1. Zero-stock product can be selected for purchase restocking
  const firstAdd = addProductToPurchaseCart(items, samplePurchaseProducts[2]!);
  items = firstAdd.cart;
  assert.equal(items.length, 1);
  assert.equal(items[0]!.productId, "pur_p3");
  assert.equal(items[0]!.quantityMillie, 1000);
  assert.equal(items[0]!.unitCostCents, 42000);
  assert.equal(items[0]!.unitCostRupees, "420.00");

  // 2. Simulate merchant modifying quantity and buying price
  items[0] = {
    ...items[0]!,
    quantityMillie: 2000,
    quantityDisplay: "2",
    unitCostCents: 41000,
    unitCostRupees: "410.00",
  };

  // 3. Re-selecting same product increments quantity without duplicating row and preserves edited buying cost
  const duplicateAdd = addProductToPurchaseCart(items, samplePurchaseProducts[2]!);
  items = duplicateAdd.cart;
  assert.equal(items.length, 1);
  assert.equal(items[0]!.quantityMillie, 3000);
  assert.equal(items[0]!.quantityDisplay, "3");
  assert.equal(items[0]!.unitCostCents, 41000);
  assert.equal(items[0]!.unitCostRupees, "410.00");

  // 4. Add a second product (LOOSE oil) and modify quantity to 1.500 litre
  const secondAdd = addProductToPurchaseCart(items, samplePurchaseProducts[1]!);
  items = secondAdd.cart;
  assert.equal(items.length, 2);
  items[1] = {
    ...items[1]!,
    quantityMillie: 1500,
    quantityDisplay: "1.5",
  };

  // 5. Subtotal: 3 * 41000 (123000) + 1.5 * 14000 (21000) = 144000 cents
  assert.equal(calculatePurchaseSubtotalCents(items), 144000);
});

test("Purchase search preserves existing cart across repeated searches and uses visible search input styling", () => {
  // 1. Cart preservation across multiple searches
  let cart: PurchaseCartItem[] = [];
  cart = addProductToPurchaseCart(cart, samplePurchaseProducts[0]!).cart;

  // Perform a search that returns no results -> existing cart remains intact
  const emptyResults = filterProductsForPosLocal(samplePurchaseProducts, "nonexistent");
  assert.equal(emptyResults.length, 0);
  assert.equal(cart.length, 1);
  assert.equal(cart[0]!.productId, "pur_p1");

  // Search for a second item and add it -> both items stay in cart
  const oilMatches = filterProductsForPosLocal(samplePurchaseProducts, "Mustard");
  assert.equal(oilMatches.length, 1);
  cart = addProductToPurchaseCart(cart, oilMatches[0]!).cart;
  assert.equal(cart.length, 2);

  // 2. Regression check: Purchase search input has explicit visible border/background CSS (not borderless .barcode-input)
  const cssPath = path.resolve(import.meta.dirname, "../src/index.css");
  const appPath = path.resolve(import.meta.dirname, "../src/App.tsx");
  const cssSource = fs.readFileSync(cssPath, "utf8");
  const appSource = fs.readFileSync(appPath, "utf8");

  assert.match(cssSource, /\.purchase-search-input\s*\{[^}]*background:\s*var\(--bg-input\)/s);
  assert.match(cssSource, /\.purchase-search-input\s*\{[^}]*border:\s*1px solid var\(--border-medium\)/s);
  assert.match(cssSource, /\.purchase-search-input::placeholder\s*\{[^}]*color:\s*var\(--text-secondary\)/s);

  assert.ok(appSource.includes('className="purchase-search-form"'));
  assert.ok(appSource.includes('className="purchase-search-input"'));
  assert.ok(appSource.includes("const visiblePurchaseProducts = hasPurchaseQuery"));
  assert.ok(appSource.includes("purchaseSearchResults"));
});
