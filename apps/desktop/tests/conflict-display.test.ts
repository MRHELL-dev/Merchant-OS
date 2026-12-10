import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import {
  formatCentsForRupeeInput,
  formatConflictCreditBalance,
  parseRupeesInputToCents,
} from "../src/utils/conflict-display.ts";

const desktopSrcDir = path.resolve(import.meta.dirname, "../src");

test("formatConflictCreditBalance formats integer cents cleanly in en-IN rupees", () => {
  assert.equal(formatConflictCreditBalance(45000), "₹450.00");
  assert.equal(formatConflictCreditBalance(52000), "₹520.00");
  assert.equal(formatConflictCreditBalance(0), "₹0.00");
  assert.equal(formatConflictCreditBalance(-12550), "-₹125.50");
  assert.equal(formatConflictCreditBalance(null), "₹0.00");
});

test("parseRupeesInputToCents and formatCentsForRupeeInput round-trip without drift", () => {
  assert.equal(formatCentsForRupeeInput(45000), "450.00");
  assert.equal(parseRupeesInputToCents("450.00"), 45000);
  assert.equal(parseRupeesInputToCents("199.99"), 19999);
  assert.equal(parseRupeesInputToCents(""), 0);
  assert.equal(parseRupeesInputToCents("invalid"), 0);
});

test("Wave 2 CSS & TSX classes eliminate master-detail, settlement, and table overflow regressions", () => {
  const cssSource = fs.readFileSync(path.join(desktopSrcDir, "index.css"), "utf8");
  const appSource = fs.readFileSync(path.join(desktopSrcDir, "App.tsx"), "utf8");
  const conflictSource = fs.readFileSync(path.join(desktopSrcDir, "workspaces/ConflictCenter.tsx"), "utf8");

  assert.match(cssSource, /\.master-detail-layout-grid\s*\{/);
  assert.match(cssSource, /\.returns-settlement-grid\s*\{/);
  assert.match(cssSource, /\.table-responsive\s*\{[^}]*overflow-x:\s*auto/s);
  assert.match(cssSource, /\.table-container\s*\{[^}]*overflow-x:\s*auto/s);
  assert.match(cssSource, /\.conflict-center-layout\s*\{/);

  assert.equal(conflictSource.includes("Credit Cents:"), false, "Raw Credit Cents label must not appear in ConflictCenter UI");
  assert.equal(appSource.includes('className="returns-settlement-grid"'), true, "Returns settlement card must use responsive .returns-settlement-grid");
});
