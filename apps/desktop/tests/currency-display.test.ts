import test from "node:test";
import assert from "node:assert/strict";
import {
  formatCurrencyInr,
  formatLineTotalInr,
  formatRupeesInr,
  formatSignedCurrencyInr,
} from "../src/utils/currency-display.ts";
import {
  formatProductOptionSuffix,
  formatProductUnitCell,
  formatStockBadgeInStock,
  formatUnitPriceLabel,
} from "../src/utils/stock-display.ts";

test("formatCurrencyInr formats paise into en-IN rupee grouping with 2 decimals and guards invalid inputs", () => {
  assert.equal(formatCurrencyInr(0), "₹0.00");
  assert.equal(formatCurrencyInr(1500), "₹15.00");
  assert.equal(formatCurrencyInr(4500000), "₹45,000.00");
  assert.equal(formatCurrencyInr(28500000), "₹2,85,000.00");
  assert.equal(formatCurrencyInr(999999900), "₹99,99,999.00");
  assert.equal(formatCurrencyInr(12550), "₹125.50");
  assert.equal(formatCurrencyInr(-12550), "-₹125.50");
  assert.equal(formatCurrencyInr(-4500000), "-₹45,000.00");
  assert.equal(formatCurrencyInr(null), "₹0.00");
  assert.equal(formatCurrencyInr(undefined), "₹0.00");
  assert.equal(formatCurrencyInr(Number.NaN), "₹0.00");
});

test("formatSignedCurrencyInr, formatRupeesInr, and formatLineTotalInr compute and format INR accurately", () => {
  assert.equal(formatSignedCurrencyInr(4500000), "+₹45,000.00");
  assert.equal(formatSignedCurrencyInr(-4500000), "-₹45,000.00");
  assert.equal(formatSignedCurrencyInr(0), "+₹0.00");
  assert.equal(formatRupeesInr(285000), "₹2,85,000.00");
  assert.equal(formatLineTotalInr(500, 9900), "₹49.50");
  assert.equal(formatLineTotalInr(2000, 75000), "₹1,500.00");
  assert.equal(formatLineTotalInr(125, 80000), "₹100.00");
});

test("Wave 4 unit helpers strip bare numeric tokens, preserve 0.125 kg, and apply INR grouping on unit prices", () => {
  assert.equal(formatProductUnitCell("150"), "—");
  assert.equal(formatProductUnitCell("100"), "—");
  assert.equal(formatProductUnitCell("50"), "—");
  assert.equal(formatProductUnitCell(""), "—");
  assert.equal(formatProductUnitCell("kg"), "kg");
  assert.equal(formatProductUnitCell("packets"), "packets");
  assert.equal(formatProductUnitCell("150g"), "150g");

  assert.equal(formatUnitPriceLabel(1500, "150", "PACKAGED"), "₹15.00 / piece");
  assert.equal(formatUnitPriceLabel(1500, "150"), "₹15.00");
  assert.equal(formatUnitPriceLabel(125000, "kg", "LOOSE"), "₹1,250.00 / kg");
  assert.equal(formatUnitPriceLabel(2000, "packets", "PACKAGED"), "₹20.00 / packets");

  assert.equal(formatStockBadgeInStock(125, "kg"), "0.125 kg in stock");
  assert.equal(formatStockBadgeInStock(140000, "150"), "140 in stock");
  assert.equal(formatStockBadgeInStock(0, "50"), "0 in stock");

  assert.equal(formatProductOptionSuffix("150"), "");
  assert.equal(formatProductOptionSuffix("kg"), " (kg)");
  assert.equal(formatProductOptionSuffix("packets"), " (packets)");
});
