/**
 * Purchases & Supplier Procurement IPC Service
 * 
 * Provides typed operations for retrieving purchase form data, resolving barcodes,
 * preparing purchase quotes, confirming procurements, and registering suppliers
 * via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  PurchaseFormData,
  ProductForPurchase,
  SupplierSummary,
  CreateSupplierForPurchaseInput,
  PreparePurchaseIpcInput,
  PreparedPurchaseQuote,
  ConfirmPurchaseIpcInput,
  PurchaseReceipt,
  PurchaseDetail,
} from "@merchant-os/shared";

/**
 * Retrieves initial products and registered suppliers for the procurement screen.
 * 
 * Maps to Tauri command: `get_purchase_form_data`
 */
export async function getPurchaseFormData(): Promise<PurchaseFormData> {
  return invoke<PurchaseFormData>("get_purchase_form_data");
}

/**
 * Resolves a scanned or entered barcode into an active purchase product from the catalog.
 * 
 * Maps to Tauri command: `resolve_barcode_for_purchase`
 */
export async function resolveBarcodeForPurchase(barcode: string): Promise<ProductForPurchase> {
  return invoke<ProductForPurchase>("resolve_barcode_for_purchase", { barcode });
}

/**
 * Searches active purchase products locally by case-insensitive partial name or exact/partial barcode.
 *
 * Maps to Tauri command: `search_products_for_purchase`
 */
export async function searchProductsForPurchase(
  query: string,
  limit: number = 50
): Promise<ProductForPurchase[]> {
  return invoke<ProductForPurchase[]>("search_products_for_purchase", { query, limit });
}

/**
 * Prepares and validates a purchase order (calculates line items, partial/paid/credit settlement,
 * and caches a preparation token).
 * 
 * Maps to Tauri command: `prepare_purchase`
 */
export async function preparePurchase(input: PreparePurchaseIpcInput): Promise<PreparedPurchaseQuote> {
  return invoke<PreparedPurchaseQuote>("prepare_purchase", { input });
}

/**
 * Confirms and executes an atomic purchase checkout from a valid prepared quote token,
 * increasing inventory stock, updating supplier ledger balances, and generating an audit receipt.
 * 
 * Maps to Tauri command: `confirm_purchase`
 */
export async function confirmPurchase(input: ConfirmPurchaseIpcInput): Promise<PurchaseReceipt> {
  return invoke<PurchaseReceipt>("confirm_purchase", { input });
}

/**
 * Quickly creates a new supplier during procurement workflow and returns their summary.
 * 
 * Maps to Tauri command: `create_supplier_for_purchase`
 */
export async function createSupplierForPurchase(request: CreateSupplierForPurchaseInput): Promise<SupplierSummary> {
  return invoke<SupplierSummary>("create_supplier_for_purchase", { request });
}

/**
 * Retrieves the full historical detail of a completed purchase order by its ID.
 * 
 * Maps to Tauri command: `get_purchase_detail`
 */
export async function getPurchaseDetail(purchaseId: string): Promise<PurchaseDetail> {
  return invoke<PurchaseDetail>("get_purchase_detail", { purchaseId });
}

export const purchasesService = {
  getPurchaseFormData,
  resolveBarcodeForPurchase,
  searchProductsForPurchase,
  preparePurchase,
  confirmPurchase,
  createSupplierForPurchase,
  getPurchaseDetail,
};

