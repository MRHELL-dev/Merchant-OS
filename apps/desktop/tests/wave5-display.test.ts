import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { formatCountLabel } from "../src/utils/text-display.ts";
import { formatDeviceDate, formatSubscriptionTimestamp } from "../src/utils/timestamps.ts";

const desktopSrcDir = path.resolve(import.meta.dirname, "../src");

test("formatDeviceDate handles valid timestamps, date-only values, missing values, and invalid strings safely", () => {
  assert.equal(formatDeviceDate(null), "—");
  assert.equal(formatDeviceDate(undefined), "—");
  assert.equal(formatDeviceDate(""), "—");
  assert.equal(formatDeviceDate("   "), "—");
  assert.equal(formatDeviceDate("invalid-date"), "—");
  assert.equal(formatDeviceDate("2026-02-30"), "—");

  const isoFormatted = formatDeviceDate("2026-12-07T10:15:00Z");
  assert.notEqual(isoFormatted, "—");
  assert.equal(isoFormatted.includes("Invalid"), false);

  const dateOnly = formatDeviceDate("2026-06-15");
  assert.equal(dateOnly, new Date(2026, 5, 15, 0, 0, 0, 0).toLocaleDateString());

  const sqliteUtc = formatDeviceDate("2026-12-07 10:15:00");
  assert.notEqual(sqliteUtc, "—");
  assert.equal(sqliteUtc.includes("Invalid"), false);
});

test("formatSubscriptionTimestamp separates empty perpetual fallbacks from corrupt timestamps", () => {
  assert.equal(formatSubscriptionTimestamp(null), "—");
  assert.equal(formatSubscriptionTimestamp(""), "—");
  assert.equal(formatSubscriptionTimestamp(null, "Never (Perpetual / Unrestricted)"), "Never (Perpetual / Unrestricted)");
  assert.equal(formatSubscriptionTimestamp("   ", "Never (Perpetual / Unrestricted)"), "Never (Perpetual / Unrestricted)");
  assert.equal(formatSubscriptionTimestamp("not-a-timestamp", "Never (Perpetual / Unrestricted)"), "—");

  const valid = formatSubscriptionTimestamp("2026-12-07T10:15:00Z");
  assert.notEqual(valid, "—");
  assert.equal(valid.includes("Invalid"), false);
});

test("formatCountLabel handles 0, 1, multiple, and invalid counts cleanly", () => {
  assert.equal(formatCountLabel(0, "entry", "entries"), "0 entries");
  assert.equal(formatCountLabel(1, "entry", "entries"), "1 entry");
  assert.equal(formatCountLabel(5, "entry", "entries"), "5 entries");
  assert.equal(formatCountLabel(1, "product"), "1 product");
  assert.equal(formatCountLabel(2, "product"), "2 products");
  assert.equal(formatCountLabel(1, "seat"), "1 seat");
  assert.equal(formatCountLabel(3, "seat"), "3 seats");
  assert.equal(formatCountLabel(Number.NaN, "Device"), "0 Devices");
});

test("Wave 5 CSS & TSX resolve .input-search, Subscription responsive grid, Devices dates, and internal build strings", () => {
  const cssSource = fs.readFileSync(path.join(desktopSrcDir, "index.css"), "utf8");
  const appSource = fs.readFileSync(path.join(desktopSrcDir, "App.tsx"), "utf8");
  const syncSource = fs.readFileSync(path.join(desktopSrcDir, "workspaces/SyncDashboard.tsx"), "utf8");
  const ccSource = fs.readFileSync(path.join(desktopSrcDir, "workspaces/ControlCenterWorkspace.tsx"), "utf8");

  assert.match(cssSource, /\.input-search\s*\{[^}]*border:\s*1px solid var\(--border-medium\)/s);
  assert.match(cssSource, /\.input-search:focus\s*\{/);
  assert.match(cssSource, /\.subscription-two-col-grid\s*\{[^}]*repeat\(2,\s*minmax\(0,\s*1fr\)\)/s);
  assert.match(cssSource, /@media\s*\(max-width:\s*768px\)\s*\{[^}]*\.subscription-two-col-grid/s);

  assert.equal(appSource.includes('value={supplierSearchQuery}'), true);
  assert.equal(appSource.includes('value={creditSearchQuery}'), true);
  const supplierSearchBlock = appSource.slice(
    appSource.indexOf("value={supplierSearchQuery}") - 100,
    appSource.indexOf("value={supplierSearchQuery}") + 160
  );
  const creditSearchBlock = appSource.slice(
    appSource.indexOf("value={creditSearchQuery}") - 100,
    appSource.indexOf("value={creditSearchQuery}") + 160
  );
  assert.equal(supplierSearchBlock.includes('className="input-search"'), true);
  assert.equal(supplierSearchBlock.includes("barcode-input"), false);
  assert.equal(creditSearchBlock.includes('className="input-search"'), true);
  assert.equal(creditSearchBlock.includes("barcode-input"), false);
  assert.equal(appSource.includes('.split("T")[0]'), false);
  assert.equal(appSource.includes("out-of-scope in Build 04"), false);
  assert.equal(appSource.includes("(BUILD 06D)"), false);
  assert.equal(appSource.includes("Merchant OS v0.1.0"), true);
  assert.equal(syncSource.includes("BUILD 06D"), false);
  assert.equal(ccSource.includes("BUILD 06B"), false);
});
