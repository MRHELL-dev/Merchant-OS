import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import {
  formatCatalogStockValue,
  formatPosCardStockLabel,
  formatPosSellingPriceLabel,
  formatStockAdjustmentOptionLabel,
  formatStockAuditQuantities,
  formatStockDeltaWithUnit,
  formatStockQuantity,
  formatStockWithUnit,
  formatUrgentStockValue,
  getPosCartUnitSuffix,
  shouldAppendUnitToStock,
} from "../src/utils/stock-display.ts";

test("shouldAppendUnitToStock accepts non-numeric unit labels and omits bare numeric or weight/size strings", () => {
  assert.equal(shouldAppendUnitToStock("packets"), true);
  assert.equal(shouldAppendUnitToStock("pcs"), true);
  assert.equal(shouldAppendUnitToStock("kg"), true);
  assert.equal(shouldAppendUnitToStock("litre"), true);

  assert.equal(shouldAppendUnitToStock("150"), false);
  assert.equal(shouldAppendUnitToStock("100"), false);
  assert.equal(shouldAppendUnitToStock("10"), false);
  assert.equal(shouldAppendUnitToStock("150g"), false);
  assert.equal(shouldAppendUnitToStock("500ml"), false);
  assert.equal(shouldAppendUnitToStock("   "), false);
  assert.equal(shouldAppendUnitToStock(null), false);
});

test("formatCatalogStockValue avoids double-number displays when unit holds pack size/number", () => {
  assert.equal(formatCatalogStockValue(149000, "PACKAGED", "150"), "149");
  assert.equal(formatCatalogStockValue(10000, "PACKAGED", "150"), "10");
  assert.equal(formatCatalogStockValue(90000, "PACKAGED", "100"), "90");
  assert.equal(formatCatalogStockValue(86000, "PACKAGED", "100"), "86");
  assert.equal(formatCatalogStockValue(5000, "PACKAGED", "100"), "5");
  assert.equal(formatCatalogStockValue(0, "PACKAGED", "10"), "0");
});

test("formatCatalogStockValue preserves configured unit labels and fractional precision", () => {
  assert.equal(formatCatalogStockValue(149000, "PACKAGED", "packets"), "149 packets");
  assert.equal(formatCatalogStockValue(10000, "PACKAGED", "packets"), "10 packets");
  assert.equal(formatCatalogStockValue(12500, "LOOSE", "kg"), "12.5 kg");
  assert.equal(formatCatalogStockValue(125, "LOOSE", "kg"), "0.125 kg");
  assert.equal(formatCatalogStockValue(0, "LOOSE", "kg"), "0 kg");
});

test("formatUrgentStockValue omits trailing zeroes, preserves 0.125 kg, and avoids numeric-unit collisions", () => {
  assert.equal(formatUrgentStockValue(10000, "pcs"), "10 pcs");
  assert.equal(formatUrgentStockValue(12500, "kg"), "12.5 kg");
  assert.equal(formatUrgentStockValue(125, "kg"), "0.125 kg");
  assert.equal(formatUrgentStockValue(3000, "50"), "3");
  assert.equal(formatUrgentStockValue(90000, "100"), "90");
  assert.equal(formatUrgentStockValue(10000, "150g"), "10");
  assert.equal(formatUrgentStockValue(5000, ""), "5");
});

test("formatStockQuantity renders whole numbers cleanly and preserves meaningful fractions", () => {
  assert.equal(formatStockQuantity(0), "0");
  assert.equal(formatStockQuantity(140000), "140");
  assert.equal(formatStockQuantity(108000), "108");
  assert.equal(formatStockQuantity(89500), "89.5");
  assert.equal(formatStockQuantity(1250), "1.25");
  assert.equal(formatStockQuantity(125), "0.125");
  assert.equal(formatStockQuantity(5), "0.005");
});

test("formatStockAdjustmentOptionLabel renders unit-aware labels and avoids unexplained numeric unit suffixes", () => {
  assert.equal(
    formatStockAdjustmentOptionLabel("Happy Happy Biscuit", 140000, "packets"),
    "Happy Happy Biscuit — Current Stock: 140 packets"
  );
  assert.equal(
    formatStockAdjustmentOptionLabel("Basmati Rice", 89500, "kg"),
    "Basmati Rice — Current Stock: 89.5 kg"
  );
  assert.equal(
    formatStockAdjustmentOptionLabel("Water Bottle", 108000, "pieces"),
    "Water Bottle — Current Stock: 108 pieces"
  );
  assert.equal(
    formatStockAdjustmentOptionLabel("Cooking Oil", 2250, "litre"),
    "Cooking Oil — Current Stock: 2.25 litre"
  );

  // Products whose unit column stores bare numeric pack/size values
  assert.equal(
    formatStockAdjustmentOptionLabel("Happy Happy Biscuit", 140000, "150"),
    "Happy Happy Biscuit — Current Stock: 140"
  );
  assert.equal(
    formatStockAdjustmentOptionLabel("Basmati Rice", 0, "10"),
    "Basmati Rice — Current Stock: 0"
  );
  assert.equal(
    formatStockAdjustmentOptionLabel("Uncle's Chips", 197000, "190"),
    "Uncle's Chips — Current Stock: 197"
  );
  assert.equal(formatStockWithUnit(89000, "100"), "89");
});

test("Physical Stock Adjustment summary helpers format current, zero/positive/negative delta, and resulting stock cleanly", () => {
  // Packaged product with numeric malformed unit ("150")
  assert.equal(formatStockWithUnit(160000, "150"), "160");
  assert.equal(formatStockDeltaWithUnit(0, "150"), "0");
  assert.equal(formatStockDeltaWithUnit(-5000, "150"), "-5");
  assert.equal(formatStockDeltaWithUnit(12000, "150"), "+12");
  assert.equal(formatStockWithUnit(155000, "150"), "155");

  // Packaged product with configured unit ("packets")
  assert.equal(formatStockWithUnit(160000, "packets"), "160 packets");
  assert.equal(formatStockDeltaWithUnit(0, "packets"), "0 packets");
  assert.equal(formatStockDeltaWithUnit(-5000, "packets"), "-5 packets");
  assert.equal(formatStockDeltaWithUnit(10000, "packets"), "+10 packets");
  assert.equal(formatStockWithUnit(155000, "packets"), "155 packets");

  // Fractional loose weight quantities ("kg")
  assert.equal(formatStockWithUnit(89500, "kg"), "89.5 kg");
  assert.equal(formatStockDeltaWithUnit(-1250, "kg"), "-1.25 kg");
  assert.equal(formatStockDeltaWithUnit(750, "kg"), "+0.75 kg");
  assert.equal(formatStockWithUnit(88250, "kg"), "88.25 kg");
});

test("Authorize Stock Adjustment confirmation quote values strip malformed numeric units and keep real units", () => {
  // Packaged product with numeric malformed unit ("50")
  assert.equal(formatStockWithUnit(100000, "50"), "100");
  assert.equal(formatStockDeltaWithUnit(-5000, "50"), "-5");
  assert.equal(formatStockWithUnit(95000, "50"), "95");
  assert.equal(formatStockDeltaWithUnit(15000, "50"), "+15");
  assert.equal(formatStockWithUnit(115000, "50"), "115");

  // Packaged products with real unit labels
  assert.equal(formatStockWithUnit(100000, "packets"), "100 packets");
  assert.equal(formatStockDeltaWithUnit(-5000, "packets"), "-5 packets");
  assert.equal(formatStockWithUnit(95000, "packets"), "95 packets");
  assert.equal(formatStockWithUnit(40000, "pieces"), "40 pieces");
  assert.equal(formatStockDeltaWithUnit(8000, "pieces"), "+8 pieces");

  // Loose weight / fractional quantities ("kg")
  assert.equal(formatStockWithUnit(89500, "kg"), "89.5 kg");
  assert.equal(formatStockDeltaWithUnit(-2250, "kg"), "-2.25 kg");
  assert.equal(formatStockWithUnit(87250, "kg"), "87.25 kg");
});

test("Stock Adjustments Audit Log formats negative, positive, zero, packaged, numeric-unit, and fractional quantities cleanly", () => {
  // 1. Prompt example: packaged item with numeric malformed unit ("50"), negative adjustment (-90)
  assert.deepEqual(formatStockAuditQuantities(-90000, 100000, 10000, "50"), {
    adjustmentDisplay: "-90",
    stockBeforeDisplay: "100",
    stockAfterDisplay: "10",
    deltaTone: "negative",
  });

  // 2. Packaged item with numeric malformed units ("100", "150"), positive adjustment
  assert.deepEqual(formatStockAuditQuantities(15000, 140000, 155000, "150"), {
    adjustmentDisplay: "+15",
    stockBeforeDisplay: "140",
    stockAfterDisplay: "155",
    deltaTone: "positive",
  });

  // 3. Legitimate packaged units ("packets", "pieces")
  assert.deepEqual(formatStockAuditQuantities(-5000, 80000, 75000, "packets"), {
    adjustmentDisplay: "-5 packets",
    stockBeforeDisplay: "80 packets",
    stockAfterDisplay: "75 packets",
    deltaTone: "negative",
  });
  assert.deepEqual(formatStockAuditQuantities(12000, 28000, 40000, "pieces"), {
    adjustmentDisplay: "+12 pieces",
    stockBeforeDisplay: "28 pieces",
    stockAfterDisplay: "40 pieces",
    deltaTone: "positive",
  });

  // 4. Fractional loose-weight quantities ("kg") preserving meaningful decimals without trailing zeros
  assert.deepEqual(formatStockAuditQuantities(1250, 18500, 19750, "kg"), {
    adjustmentDisplay: "+1.25 kg",
    stockBeforeDisplay: "18.5 kg",
    stockAfterDisplay: "19.75 kg",
    deltaTone: "positive",
  });
  assert.deepEqual(formatStockAuditQuantities(-375, 10000, 9625, "kg"), {
    adjustmentDisplay: "-0.375 kg",
    stockBeforeDisplay: "10 kg",
    stockAfterDisplay: "9.625 kg",
    deltaTone: "negative",
  });

  // 5. Zero adjustment handling
  assert.deepEqual(formatStockAuditQuantities(0, 50000, 50000, "100"), {
    adjustmentDisplay: "0",
    stockBeforeDisplay: "50",
    stockAfterDisplay: "50",
    deltaTone: "neutral",
  });
  assert.deepEqual(formatStockAuditQuantities(0, 25500, 25500, "kg"), {
    adjustmentDisplay: "0 kg",
    stockBeforeDisplay: "25.5 kg",
    stockAfterDisplay: "25.5 kg",
    deltaTone: "neutral",
  });
});

test("Stock Adjustments Audit Log defines 8 desktop columns, responsive card layout, and overflow-free CSS", () => {
  const componentPath = path.resolve(import.meta.dirname, "../src/components/StockAdjustmentsAuditLog.tsx");
  const appPath = path.resolve(import.meta.dirname, "../src/App.tsx");
  const cssPath = path.resolve(import.meta.dirname, "../src/index.css");

  const componentSource = fs.readFileSync(componentPath, "utf8");
  const appSource = fs.readFileSync(appPath, "utf8");
  const cssSource = fs.readFileSync(cssPath, "utf8");

  // Component uses shared StockAdjustmentsAuditLog in App.tsx with dedicated grid layout
  assert.ok(appSource.includes('className="purchase-workspace stock-corrections-workspace"'));
  assert.ok(appSource.includes('className="stock-corrections-layout-grid"'));
  assert.ok(appSource.includes("<StockAdjustmentsAuditLog"));

  // Desktop table has exact 8 required columns
  const expectedHeaders = [
    "<th>Product</th>",
    "<th>Reason</th>",
    '<th className="num">Adjustment</th>',
    '<th className="num">Stock Before</th>',
    '<th className="num">Stock After</th>',
    "<th>Authorized By</th>",
    "<th>Audit Note</th>",
    "<th>Date &amp; Time</th>",
  ];
  let prevIdx = -1;
  for (const header of expectedHeaders) {
    const idx = componentSource.indexOf(header);
    assert.ok(idx > prevIdx, `Expected header ${header} in order`);
    prevIdx = idx;
  }

  // Responsive card structure preserves all audit sections
  assert.ok(componentSource.includes('className="stock-audit-cards"'));
  assert.ok(componentSource.includes('className="stock-audit-card-header"'));
  assert.ok(componentSource.includes('className="stock-audit-card-adjustment"'));
  assert.ok(componentSource.includes('className="stock-audit-card-movement"'));
  assert.ok(componentSource.includes('className="stock-audit-card-audit"'));

  // CSS prevents horizontal overflow and switches to responsive cards below 1024px
  assert.match(cssSource, /\.stock-audit-table-wrap\s*\{[^}]*overflow-x:\s*hidden/s);
  assert.match(cssSource, /\.stock-audit-table\s*\{[^}]*table-layout:\s*fixed/s);
  assert.match(cssSource, /\.stock-audit-table td\s*\{[^}]*overflow-wrap:\s*anywhere/s);
  const media1320Idx = cssSource.indexOf("@media (max-width: 1320px)");
  assert.ok(media1320Idx !== -1);
  assert.ok(cssSource.includes(".stock-corrections-layout-grid", media1320Idx));
  const media1024Idx = cssSource.indexOf("@media (max-width: 1024px)");
  assert.ok(media1024Idx !== -1);
  assert.ok(cssSource.includes(".stock-audit-table-wrap", media1024Idx));
  assert.ok(cssSource.includes(".stock-audit-cards", media1024Idx));
});

test("Authorize Stock Adjustment modal uses unified modal-dialog layout with header, warning banner, scrollable body, and pinned footer", () => {
  const appPath = path.resolve(import.meta.dirname, "../src/App.tsx");
  const cssPath = path.resolve(import.meta.dirname, "../src/index.css");

  const appSource = fs.readFileSync(appPath, "utf8");
  const cssSource = fs.readFileSync(cssPath, "utf8");

  const modalStart = appSource.indexOf("{preparedCorrectionQuote && (");
  const modalEnd = appSource.indexOf("{completedCorrectionReceipt && (", modalStart);
  assert.ok(modalStart !== -1 && modalEnd > modalStart);
  const modalBlock = appSource.slice(modalStart, modalEnd);

  // Unified dialog shell and proper controls (must NOT use undefined modal-card/modal-close/header-subtitle)
  assert.ok(modalBlock.includes('className="modal-dialog stock-correction-modal-dialog"'));
  assert.ok(modalBlock.includes('className="btn-modal-close"'));
  assert.ok(modalBlock.includes('className="modal-subtitle"'));
  assert.ok(!modalBlock.includes("modal-card"));
  assert.ok(!modalBlock.includes('"modal-close"'));
  assert.ok(!modalBlock.includes('"header-subtitle"'));

  // Exact structural sequence inside the dialog: Header -> Warning Banner -> Body -> Footer
  const idxHeader = modalBlock.indexOf('className="modal-header"');
  const idxWarning = modalBlock.indexOf('className="stock-correction-warning-banner"');
  const idxBody = modalBlock.indexOf('className="modal-body"');
  const idxFooter = modalBlock.indexOf('className="modal-footer stock-correction-modal-footer"');
  assert.ok(idxHeader > 0 && idxWarning > idxHeader && idxBody > idxWarning && idxFooter > idxBody);

  // Required fields and preserved quantity formatting utilities
  assert.ok(modalBlock.includes("formatStockWithUnit(preparedCorrectionQuote.quantityBefore"));
  assert.ok(modalBlock.includes("formatStockDeltaWithUnit(preparedCorrectionQuote.quantityChange"));
  assert.ok(modalBlock.includes("formatStockWithUnit(preparedCorrectionQuote.quantityAfter"));
  assert.ok(modalBlock.includes("Confirm & Commit to Inventory"));

  // CSS rules ensure bounded height + internal body scroll inside the white dialog
  assert.match(cssSource, /\.stock-correction-modal-dialog\s*\{[^}]*max-height:\s*calc\(100vh - 2rem\)/s);
  assert.match(cssSource, /\.stock-correction-modal-dialog \.modal-body\s*\{[^}]*overflow-y:\s*auto/s);
  assert.match(cssSource, /\.stock-correction-warning-wrap\s*\{[^}]*flex-shrink:\s*0/s);
  assert.match(cssSource, /\.stock-correction-modal-footer\s*\{[^}]*flex-shrink:\s*0/s);
});

test("Stock Adjustment Applied success receipt formats before/delta/after cleanly and uses unified modal-dialog hierarchy", () => {
  // Exact prompt success receipt scenario ("150" malformed numeric unit, -20 adjustment)
  assert.deepEqual(formatStockAuditQuantities(-20000, 160000, 140000, "150"), {
    adjustmentDisplay: "-20",
    stockBeforeDisplay: "160",
    stockAfterDisplay: "140",
    deltaTone: "negative",
  });

  // Positive & zero adjustment receipt checks with legitimate & numeric units
  assert.deepEqual(formatStockAuditQuantities(5000, 100000, 105000, "50"), {
    adjustmentDisplay: "+5",
    stockBeforeDisplay: "100",
    stockAfterDisplay: "105",
    deltaTone: "positive",
  });
  assert.deepEqual(formatStockAuditQuantities(0, 89500, 89500, "kg"), {
    adjustmentDisplay: "0 kg",
    stockBeforeDisplay: "89.5 kg",
    stockAfterDisplay: "89.5 kg",
    deltaTone: "neutral",
  });

  const appPath = path.resolve(import.meta.dirname, "../src/App.tsx");
  const componentPath = path.resolve(import.meta.dirname, "../src/components/StockAdjustmentsAuditLog.tsx");
  const appSource = fs.readFileSync(appPath, "utf8");
  const componentSource = fs.readFileSync(componentPath, "utf8");

  const receiptStart = appSource.indexOf("{completedCorrectionReceipt && (");
  const receiptEnd = appSource.indexOf("{showCreateBackupModal && (", receiptStart);
  assert.ok(receiptStart !== -1 && receiptEnd > receiptStart);
  const receiptBlock = appSource.slice(receiptStart, receiptEnd);

  // Unified dialog shell & light-theme controls
  assert.ok(receiptBlock.includes('className="modal-dialog stock-correction-modal-dialog"'));
  assert.ok(receiptBlock.includes('className="receipt-check-icon"'));
  assert.ok(receiptBlock.includes('className="btn-modal-close"'));
  assert.ok(receiptBlock.includes('className="modal-subtitle"'));
  assert.ok(!receiptBlock.includes("modal-card"));
  assert.ok(!receiptBlock.includes('"modal-close"'));
  assert.ok(!receiptBlock.includes('"header-subtitle"'));

  // Required receipt structure & print action
  for (const requiredText of [
    "Stock Adjustment Applied",
    "MERCHANT OS STORE",
    "Inventory Audit &amp; Reconciliation Slip",
    "Correction ID",
    "Product",
    "Reason",
    "Admin User",
    "Timestamp",
    "Stock Before",
    "Adjustment Applied",
    "CURRENT INVENTORY",
    "Audit Note",
    "Print Slip",
    "Done",
  ]) {
    assert.ok(receiptBlock.includes(requiredText), `Missing receipt content: ${requiredText}`);
  }

  // Uses shared unit-aware formatters, never raw .toFixed(...)
  assert.ok(receiptBlock.includes("formatStockWithUnit(completedCorrectionReceipt.quantityBefore"));
  assert.ok(receiptBlock.includes("formatStockDeltaWithUnit(completedCorrectionReceipt.quantityChange"));
  assert.ok(receiptBlock.includes("formatStockWithUnit(completedCorrectionReceipt.quantityAfter"));
  assert.ok(!receiptBlock.includes(".toFixed("));

  // Complete Physical Stock Adjustment workflow audit: zero raw / 1000 or .toFixed in workspace + handlers + component
  const correctionsStart = appSource.indexOf('{activeTab === "corrections" && (');
  const correctionsEnd = appSource.indexOf('{activeTab === "backups" && (', correctionsStart);
  const correctionsSection = appSource.slice(correctionsStart, correctionsEnd);
  assert.ok(!correctionsSection.includes("/ 1000"));
  assert.ok(!correctionsSection.includes(".toFixed("));
  assert.ok(!componentSource.includes("/ 1000"));
  assert.ok(!componentSource.includes(".toFixed("));
});

test("POS product cards and cart strip numeric pack-size units and show clean stock and per-piece price", () => {
  // Packaged product with numeric pack-size unit ("150") — Maggi example
  assert.equal(formatPosCardStockLabel(140000, "150"), "Stock: 140");
  assert.equal(formatPosSellingPriceLabel(1500, "PACKAGED", "150"), "₹15.00 / piece");
  assert.equal(getPosCartUnitSuffix("150"), null);

  // Packaged product with numeric pack-size unit ("100") — Tata Salt example
  assert.equal(formatPosCardStockLabel(80000, "100"), "Stock: 80");
  assert.equal(formatPosSellingPriceLabel(2800, "PACKAGED", "100"), "₹28.00 / piece");
  assert.equal(getPosCartUnitSuffix("100"), null);

  // Numeric unit "50" & pack-size token "150g"
  assert.equal(formatPosCardStockLabel(60000, "50"), "Stock: 60");
  assert.equal(formatPosSellingPriceLabel(1000, "PACKAGED", "50"), "₹10.00 / piece");
  assert.equal(getPosCartUnitSuffix("50"), null);
  assert.equal(getPosCartUnitSuffix("150g"), null);

  // Out of stock card
  assert.equal(formatPosCardStockLabel(0, "150"), "OUT");

  // Legitimate word-based units & loose fractional weights
  assert.equal(formatPosCardStockLabel(89500, "kg"), "Stock: 89.5 kg");
  assert.equal(formatPosSellingPriceLabel(4500, "LOOSE", "kg"), "₹45.00 / kg");
  assert.equal(getPosCartUnitSuffix("kg"), "kg");

  assert.equal(formatPosCardStockLabel(40000, "packets"), "Stock: 40 packets");
  assert.equal(formatPosSellingPriceLabel(2000, "PACKAGED", "packets"), "₹20.00 / packets");
  assert.equal(getPosCartUnitSuffix("packets"), "packets");

  assert.equal(formatPosSellingPriceLabel(2200, "PACKAGED", "pcs"), "₹22.00 / piece");

  // Verify App.tsx POS product cards & cart render clean formatting without redundant barcode metadata or raw numeric units
  const appPath = path.resolve(import.meta.dirname, "../src/App.tsx");
  const appSource = fs.readFileSync(appPath, "utf8");
  const posShelfStart = appSource.indexOf("{/* Quick Products Shelf Chips */}");
  const posCartEnd = appSource.indexOf("{/* Right Column: Settlement & Checkout Card */}", posShelfStart);
  assert.ok(posShelfStart !== -1 && posCartEnd > posShelfStart);
  const posSection = appSource.slice(posShelfStart, posCartEnd);

  assert.ok(posSection.includes("formatPosCardStockLabel(p.currentQuantity, p.unit)"));
  assert.ok(posSection.includes("formatPosSellingPriceLabel(p.sellingPriceCents, p.productType, p.unit)"));
  assert.ok(!posSection.includes("{p.barcode}"));
  assert.ok(posSection.includes("formatStockWithUnit(item.availableStockMillie, item.unit)"));
  assert.ok(posSection.includes("getPosCartUnitSuffix(item.unit)"));
  assert.ok(posSection.includes("Available: {availableStockText}"));
  assert.ok(!posSection.includes("{stockAvailableDisplay} {item.unit}"));
  assert.ok(!posSection.includes('<span className="qty-unit">{item.unit}</span>'));
});

test("Confirm Sale & Generate Invoice modal and Sale Complete receipt strip numeric units, preserve loose units, and use opaque modal-dialog cards", () => {
  // 1-4. Whole-number packaged with numeric malformed units ("150", "100", "50") vs legitimate loose units ("kg", "litre") & fractions
  assert.equal(formatStockWithUnit(1000, "150"), "1");
  assert.equal(formatStockWithUnit(2000, "100"), "2");
  assert.equal(formatStockWithUnit(1000, "50"), "1");
  assert.equal(formatStockWithUnit(1500, "kg"), "1.5 kg");
  assert.equal(formatStockWithUnit(750, "litre"), "0.75 litre");

  const appPath = path.resolve(import.meta.dirname, "../src/App.tsx");
  const cssPath = path.resolve(import.meta.dirname, "../src/index.css");
  const appSource = fs.readFileSync(appPath, "utf8");
  const cssSource = fs.readFileSync(cssPath, "utf8");

  // Confirm Sale modal block
  const quoteStart = appSource.indexOf("{preparedSaleQuote && (");
  const quoteEnd = appSource.indexOf("{completedSaleReceipt && (", quoteStart);
  assert.ok(quoteStart !== -1 && quoteEnd > quoteStart);
  const quoteBlock = appSource.slice(quoteStart, quoteEnd);

  assert.ok(quoteBlock.includes('className="modal-dialog sale-quote-modal-dialog"'));
  assert.ok(quoteBlock.includes('className="btn-modal-close"'));
  assert.ok(!quoteBlock.includes("modal-card"));
  assert.ok(!quoteBlock.includes('"modal-close"'));
  assert.ok(quoteBlock.includes("formatStockWithUnit(it.quantity, it.unit)"));
  assert.ok(!quoteBlock.includes(".toFixed(it.unit"));
  assert.ok(quoteBlock.includes("Confirm Sale &amp; Generate Invoice"));
  assert.ok(quoteBlock.includes("Zero Oversell Stock Protection"));
  assert.ok(quoteBlock.includes("onClick={() => setPreparedSaleQuote(null)}"));
  assert.ok(quoteBlock.includes("onClick={handleConfirmSale}"));
  assert.ok(quoteBlock.includes("Back to Cart"));
  assert.ok(quoteBlock.includes("Confirm & Issue Receipt"));

  // Completed Sale receipt block (screen + window.print DOM)
  const receiptStart = quoteEnd;
  const receiptEnd = appSource.indexOf("{/* 5. MODALS: INLINE CREATE CUSTOMER */}", receiptStart);
  assert.ok(receiptEnd > receiptStart);
  const receiptBlock = appSource.slice(receiptStart, receiptEnd);

  assert.ok(receiptBlock.includes('className="modal-dialog sale-receipt-modal-dialog"'));
  assert.ok(receiptBlock.includes('className="receipt-check-icon"'));
  assert.ok(receiptBlock.includes('className="btn-modal-close"'));
  assert.ok(receiptBlock.includes('className="modal-subtitle"'));
  assert.ok(!receiptBlock.includes("modal-card"));
  assert.ok(!receiptBlock.includes('"modal-close"'));
  assert.ok(!receiptBlock.includes('"header-subtitle"'));
  assert.ok(receiptBlock.includes("formatStockWithUnit(it.quantity, it.unit)"));
  assert.ok(!receiptBlock.includes(".toFixed(it.unit"));
  assert.ok(receiptBlock.includes("onClick={() => window.print()}"));
  assert.ok(receiptBlock.includes("Print Receipt"));
  assert.ok(receiptBlock.includes("New Sale"));

  // CSS rules verify opaque dialog background, containment, scrollable body, and responsive totals grid
  assert.match(cssSource, /\.modal-dialog\s*\{[^}]*background:\s*#FFFFFF/s);
  assert.match(cssSource, /\.sale-quote-modal-dialog\s*\{[^}]*max-width:\s*640px/s);
  assert.match(cssSource, /\.sale-receipt-modal-dialog\s*\{[^}]*max-width:\s*480px/s);
  assert.match(cssSource, /@media\s*\(max-width:\s*560px\)\s*\{[^}]*\.quote-totals-grid/s);
});
