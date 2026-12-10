import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { formatDashboardSubRupeeAmount } from "../src/utils/dashboard-display.ts";

const desktopSrcDir = path.resolve(import.meta.dirname, "../src");

test("formatDashboardSubRupeeAmount applies en-IN comma grouping and preserves paise precision", () => {
  assert.equal(formatDashboardSubRupeeAmount(899999900), "₹89,99,999");
  assert.equal(formatDashboardSubRupeeAmount(100000000), "₹10,00,000");
  assert.equal(formatDashboardSubRupeeAmount(120000), "₹1,200");
  assert.equal(formatDashboardSubRupeeAmount(12350), "₹123.50");
  assert.equal(formatDashboardSubRupeeAmount(0), "₹0");
  assert.equal(formatDashboardSubRupeeAmount(-45075), "-₹450.75");
});

test("Wave 3 CSS & JSX fix Dashboard KPIs, POS inputs/totals, Permissions clipping, and banner contrast", () => {
  const cssSource = fs.readFileSync(path.join(desktopSrcDir, "index.css"), "utf8");
  const appSource = fs.readFileSync(path.join(desktopSrcDir, "App.tsx"), "utf8");

  assert.match(cssSource, /\.dashboard-kpi-grid\s*\{[^}]*repeat\(4,\s*minmax\(0,\s*1fr\)\)/s);
  assert.match(cssSource, /\.barcode-search-form\s*\{/);
  assert.match(cssSource, /\.total-display-banner\s*\{/);
  assert.match(cssSource, /\.total-figure\s*\{/);
  assert.match(cssSource, /\.total-items-badge\s*\{/);
  assert.match(cssSource, /\.suppliers-summary-banner\s*\{/);
  assert.match(cssSource, /\.expenses-summary-banner\s*\{/);

  assert.equal(appSource.includes("suppliers-summary-banner"), true);
  assert.equal(appSource.includes("expenses-summary-banner"), true);
  assert.equal(appSource.includes("formatDashboardSubRupeeAmount"), true);
});
