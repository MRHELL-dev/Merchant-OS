/**
 * Stock Corrections & Inventory Adjustments IPC Service
 * 
 * Provides typed operations for retrieving stock correction form data,
 * fetching correction audit history, preparing correction quotes, and
 * committing physical inventory adjustments via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  StockCorrectionsFormData,
  StockCorrectionsSummary,
  PrepareStockCorrectionIpcInput,
  PreparedStockCorrectionQuote,
  ConfirmStockCorrectionIpcInput,
  StockCorrectionReceipt,
} from "@merchant-os/shared";

/**
 * Retrieves the catalog products available for stock correction adjustments.
 * 
 * Maps to Tauri command: `get_stock_corrections_form_data`
 */
export async function getStockCorrectionsFormData(): Promise<StockCorrectionsFormData> {
  return invoke<StockCorrectionsFormData>("get_stock_corrections_form_data");
}

/**
 * Retrieves the audit history summary of past physical stock corrections.
 * 
 * Maps to Tauri command: `get_stock_corrections_summary`
 */
export async function getStockCorrectionsSummary(): Promise<StockCorrectionsSummary> {
  return invoke<StockCorrectionsSummary>("get_stock_corrections_summary");
}

/**
 * Prepares and validates a physical stock adjustment quote (validates delta,
 * reason code, non-negative inventory rule, and generates a single-use token).
 * 
 * Maps to Tauri command: `prepare_stock_correction`
 */
export async function prepareStockCorrection(
  input: PrepareStockCorrectionIpcInput
): Promise<PreparedStockCorrectionQuote> {
  return invoke<PreparedStockCorrectionQuote>("prepare_stock_correction", { input });
}

/**
 * Confirms and executes an atomic stock correction from a valid preparation token,
 * mutating inventory quantities and inserting an immutable audit log receipt.
 * 
 * Maps to Tauri command: `confirm_stock_correction`
 */
export async function confirmStockCorrection(
  input: ConfirmStockCorrectionIpcInput
): Promise<StockCorrectionReceipt> {
  return invoke<StockCorrectionReceipt>("confirm_stock_correction", { input });
}

export const stockCorrectionsService = {
  getStockCorrectionsFormData,
  getStockCorrectionsSummary,
  prepareStockCorrection,
  confirmStockCorrection,
};

