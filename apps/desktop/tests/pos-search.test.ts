import test from "node:test";
import assert from "node:assert/strict";
import type { ProductForSale } from "@merchant-os/shared";
import {
  addProductToPosCart,
  clampPosSearchLimit,
  filterProductsForPosLocal,
  type PosCartItem,
} from "../src/utils/pos-search.ts";

const sampleProducts: ProductForSale[] = [
  {
    id: "p1",
    name: "Basmati Rice 25kg Bag",
    productType: "PACKAGED",
    unit: "pcs",
    costPriceCents: 180000,
    sellingPriceCents: 220000,
    currentQuantity: 10000,
    barcode: "890103000001",
  },
  {
    id: "p2",
    name: "India Gate Basmati Rice",
    productType: "PACKAGED",
    unit: "pcs",
    costPriceCents: 45000,
    sellingPriceCents: 52000,
    currentQuantity: 15000,
    barcode: "890103000002",
  },
  {
    id: "p3",
    name: "Refined Sugar",
    productType: "PACKAGED",
    unit: "kg",
    costPriceCents: 3800,
    sellingPriceCents: 4500,
    currentQuantity: 2000,
    barcode: "890200000111",
  },
  {
    id: "p4",
    name: "Refined Sugar",
    productType: "LOOSE",
    unit: "kg",
    costPriceCents: 4000,
    sellingPriceCents: 4800,
    currentQuantity: 1500,
    barcode: "890200000222",
  },
  {
    id: "p5",
    name: "Out Of Stock Oil",
    productType: "LOOSE",
    unit: "litre",
    costPriceCents: 14000,
    sellingPriceCents: 17500,
    currentQuantity: 0,
    barcode: null,
  },
];

test("filterProductsForPosLocal handles case-insensitive partial name, spaces, and ranking", () => {
  const matches = filterProductsForPosLocal(sampleProducts, "  bAsMaTi  ");
  assert.deepEqual(
    matches.map((p) => p.id),
    ["p1", "p2"]
  );
});

test("filterProductsForPosLocal matches exact and partial barcodes", () => {
  const exact = filterProductsForPosLocal(sampleProducts, "890103000002");
  assert.deepEqual(
    exact.map((p) => p.id),
    ["p2"]
  );

  const partial = filterProductsForPosLocal(sampleProducts, "890200");
  assert.deepEqual(
    partial.map((p) => p.id),
    ["p3", "p4"]
  );
});

test("filterProductsForPosLocal handles empty query, no matches, and bounded limit", () => {
  assert.equal(clampPosSearchLimit(0), 1);
  assert.equal(clampPosSearchLimit(500), 100);

  const empty = filterProductsForPosLocal(sampleProducts, "   ", 3);
  assert.equal(empty.length, 3);

  const none = filterProductsForPosLocal(sampleProducts, "missing product");
  assert.deepEqual(none, []);
});

test("addProductToPosCart selects exact product, increments without duplicates, and preserves distinct IDs for identical names", () => {
  let cart: PosCartItem[] = [];

  // Select first Refined Sugar (p3)
  const addFirst = addProductToPosCart(cart, sampleProducts[2]!);
  assert.equal(addFirst.ok, true);
  if (!addFirst.ok) return;
  cart = addFirst.cart;
  assert.equal(cart.length, 1);
  assert.equal(cart[0]!.productId, "p3");
  assert.equal(cart[0]!.quantityMillie, 1000);

  // Repeated selection of p3 increments quantity rather than creating duplicate row
  const addAgain = addProductToPosCart(cart, sampleProducts[2]!);
  assert.equal(addAgain.ok, true);
  if (!addAgain.ok) return;
  cart = addAgain.cart;
  assert.equal(cart.length, 1);
  assert.equal(cart[0]!.quantityMillie, 2000);

  // Exceeding stock fails cleanly
  const exceedStock = addProductToPosCart(cart, sampleProducts[2]!);
  assert.equal(exceedStock.ok, false);

  // Selecting distinct Refined Sugar (p4, identical name, different barcode/price) adds separate row
  const addSecondVariant = addProductToPosCart(cart, sampleProducts[3]!);
  assert.equal(addSecondVariant.ok, true);
  if (!addSecondVariant.ok) return;
  cart = addSecondVariant.cart;
  assert.equal(cart.length, 2);
  assert.equal(cart[1]!.productId, "p4");
  assert.equal(cart[1]!.sellingPriceCents, 4800);

  // Repeated selection of LOOSE variant increments by 500 millie-units
  const incrementLoose = addProductToPosCart(cart, sampleProducts[3]!);
  assert.equal(incrementLoose.ok, true);
  if (!incrementLoose.ok) return;
  assert.equal(incrementLoose.cart[1]!.quantityMillie, 1500);

  // Out of stock item cannot be added
  const oos = addProductToPosCart(cart, sampleProducts[4]!);
  assert.equal(oos.ok, false);

  // Replenished live stock on an already-queued cart item updates availableStockMillie cleanly
  const replenished = { ...sampleProducts[2]!, currentQuantity: 5000 };
  const addAfterRestock = addProductToPosCart(cart, replenished);
  assert.equal(addAfterRestock.ok, true);
  if (!addAfterRestock.ok) return;
  assert.equal(addAfterRestock.cart[0]!.quantityMillie, 3000);
  assert.equal(addAfterRestock.cart[0]!.availableStockMillie, 5000);
});

test("addProductToPosCart stock-exceeded error strips numeric pack-size unit strings while keeping real units", () => {
  const numericUnitProduct: ProductForSale = {
    id: "p_num_1",
    name: "Maggi",
    productType: "PACKAGED",
    unit: "150",
    costPriceCents: 1200,
    sellingPriceCents: 1500,
    currentQuantity: 1000,
    barcode: null,
  };
  const first = addProductToPosCart([], numericUnitProduct);
  assert.equal(first.ok, true);
  if (!first.ok) return;

  const exceeded = addProductToPosCart(first.cart, numericUnitProduct);
  assert.equal(exceeded.ok, false);
  if (exceeded.ok) return;
  assert.equal(exceeded.error, "Cannot exceed available stock of 1");

  const kgExceed = addProductToPosCart(
    [
      {
        id: "row_kg",
        productId: "p3",
        productName: "Refined Sugar",
        productType: "PACKAGED",
        unit: "kg",
        quantityDisplay: "2",
        quantityMillie: 2000,
        sellingPriceCents: 4500,
        availableStockMillie: 2000,
      },
    ],
    sampleProducts[2]!
  );
  assert.equal(kgExceed.ok, false);
  if (kgExceed.ok) return;
  assert.equal(kgExceed.error, "Cannot exceed available stock of 2 kg");
});
