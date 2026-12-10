/**
 * Merchant OS - Stock Corrections & Inventory Adjustment Contracts
 */

import type { ProductType, CorrectionReason } from "./common.js";

// --- BUILD 11: Stock Corrections & Physical Inventory Adjustment IPC Contracts ---

export interface ProductForCorrection {
  id: string;
  name: string;
  productType: ProductType;
  unit: string;
  currentQuantity: number; // millie-units (scale 1000)
  costPriceCents: number;
  sellingPriceCents: number;
}

export interface StockCorrectionsFormData {
  products: ProductForCorrection[];
}

export interface PrepareStockCorrectionIpcInput {
  productId: string;
  quantityChange: number; // signed delta in millie-units (scale 1000)
  reason: CorrectionReason; // "DAMAGED" | "EXPIRED" | "LOST" | "MISCOUNT"
  note: string;
}

export interface PreparedStockCorrectionQuote {
  preparationToken: string;
  correctionId: string;
  productId: string;
  productName: string;
  productType: ProductType;
  unit: string;
  quantityChange: number; // signed delta in millie-units
  quantityBefore: number; // millie-units
  quantityAfter: number; // millie-units
  reason: CorrectionReason;
  note: string;
  adminUserId: string;
  adminUsername: string;
  preparedAt: string;
}

export interface ConfirmStockCorrectionIpcInput {
  preparationToken: string;
}

export interface StockCorrectionReceipt {
  correctionId: string;
  productId: string;
  productName: string;
  productType: ProductType;
  unit: string;
  quantityChange: number;
  quantityBefore: number;
  quantityAfter: number;
  reason: CorrectionReason;
  note: string;
  adminUserId: string;
  adminUsername: string;
  createdAt: string;
}

export interface StockCorrectionHistoryItem {
  id: string;
  productId: string;
  productName: string;
  unit: string;
  quantityChange: number;
  quantityBefore: number;
  quantityAfter: number;
  reason: CorrectionReason;
  note: string;
  adminUserId: string;
  adminUsername: string;
  createdAt: string;
}

export interface StockCorrectionsSummary {
  corrections: StockCorrectionHistoryItem[];
  totalCorrectionsCount: number;
}

