/**
 * Sales & POS Checkout IPC Service
 * 
 * Provides typed operations for retrieving POS form data, resolving barcodes,
 * preparing sale quotes, confirming checkouts, and registering customers for sales
 * via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  SalesFormData,
  ProductForSale,
  CustomerSummary,
  CreateCustomerForSaleInput,
  PrepareSaleIpcInput,
  PreparedSaleQuote,
  ConfirmSaleIpcInput,
  SaleReceipt,
  SaleDetail,
} from "@merchant-os/shared";

/**
 * Retrieves initial products and registered customers for the POS checkout screen.
 * 
 * Maps to Tauri command: `get_sales_form_data`
 */
export async function getSalesFormData(): Promise<SalesFormData> {
  return invoke<SalesFormData>("get_sales_form_data");
}

/**
 * Resolves a scanned or entered barcode into an active sale product from the catalog.
 * 
 * Maps to Tauri command: `resolve_barcode_for_sale`
 */
export async function resolveBarcodeForSale(barcode: string): Promise<ProductForSale> {
  return invoke<ProductForSale>("resolve_barcode_for_sale", { barcode });
}

export async function searchProductsForSale(
  query: string,
  limit: number = 50
): Promise<ProductForSale[]> {
  return invoke<ProductForSale[]>("search_products_for_sale", { query, limit });
}

/**
 * Prepares and validates a sale quote (calculates line items, settlement mode,
 * verifies stock availability, and caches a preparation token).
 * 
 * Maps to Tauri command: `prepare_sale`
 */
export async function prepareSale(input: PrepareSaleIpcInput): Promise<PreparedSaleQuote> {
  return invoke<PreparedSaleQuote>("prepare_sale", { input });
}

/**
 * Confirms and executes an atomic sale checkout from a valid prepared quote token,
 * updating inventory, customer balances, and recording audit ledger entries.
 * 
 * Maps to Tauri command: `confirm_sale`
 */
export async function confirmSale(input: ConfirmSaleIpcInput): Promise<SaleReceipt> {
  return invoke<SaleReceipt>("confirm_sale", { input });
}

/**
 * Quickly creates a new customer during POS sale flow and returns their summary.
 * 
 * Maps to Tauri command: `create_customer_for_sale`
 */
export async function createCustomerForSale(request: CreateCustomerForSaleInput): Promise<CustomerSummary> {
  return invoke<CustomerSummary>("create_customer_for_sale", { request });
}

/**
 * Retrieves the full historical detail of a completed sale by its ID.
 * 
 * Maps to Tauri command: `get_sale_detail`
 */
export async function getSaleDetail(saleId: string): Promise<SaleDetail> {
  return invoke<SaleDetail>("get_sale_detail", { saleId });
}

export const salesService = {
  getSalesFormData,
  resolveBarcodeForSale,
  searchProductsForSale,
  prepareSale,
  confirmSale,
  createCustomerForSale,
  getSaleDetail,
};

