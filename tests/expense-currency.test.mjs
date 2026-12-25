import test from "node:test";
import assert from "node:assert/strict";
import { formatCurrencyInr, parseExpensePaise } from "./dist/currency-display.js";

test("expense entry preserves paise and Indian grouping", () => {
  for (const [value, expected] of [
    ["0.01", 1], ["0.10", 10], ["0.29", 29], ["1.05", 105], ["10.99", 1099],
    ["99.99", 9999], ["100", 10000], ["1,234.56", 123456], ["12,345.67", 1234567],
    ["1,00,000.00", 10000000], [".5", 50], ["90071992547409.91", Number.MAX_SAFE_INTEGER],
  ]) {
    assert.equal(parseExpensePaise(value), expected, value);
    assert.equal(parseExpensePaise(formatCurrencyInr(expected).slice(1)), expected);
  }
});

test("expense entry rejects malformed or unsafe amounts", () => {
  for (const value of ["", " ", "0", "-0.2", "1.001", "1e5", "1.20abc", "NaN", "Infinity",
    "1,00", "0.00", "90071992547409.92"]) {
    assert.equal(parseExpensePaise(value), null, value);
  }
});
