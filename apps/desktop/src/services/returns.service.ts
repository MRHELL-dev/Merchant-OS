/**
 * Customer & Supplier Returns & Stock Reversals IPC Service
 * 
 * Provides typed operations for retrieving returns reference form data,
 * querying audit summaries and return details, preparing customer/supplier
 * return quotes, and confirming atomic stock and financial reversals via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  ReturnsFormData,
  ReturnSummaryItem,
  ReturnDetail,
  PrepareCustomerReturnIpcInput,
  PreparedCustomerReturnQuote,
  ConfirmCustomerReturnIpcInput,
  CustomerReturnReceipt,
  PrepareSupplierReturnIpcInput,
  PreparedSupplierReturnQuote,
  ConfirmSupplierReturnIpcInput,
  SupplierReturnReceipt,
} from "@merchant-os/shared";

// ================================================================================================
// SHARED / QUERY OPERATIONS
// ================================================================================================

/**
 * Retrieves reference form data needed for creating returns,
 * including active customers, suppliers, and available products.
 * 
 * Maps to Tauri command: `get_returns_form_data`
 */
export async function getReturnsFormData(): Promise<ReturnsFormData> {
  return invoke<ReturnsFormData>("get_returns_form_data");
}

/**
 * Retrieves return audit summaries with optional return type filtering.
 * 
 * Accepts either an optional filter string (e.g., 'CUSTOMER', 'SUPPLIER', or null)
 * or an object containing `{ filterType?: string | null }` or `{ typeFilter?: string | null }`.
 * 
 * Maps to Tauri command: `get_returns_summary`
 */
export async function getReturnsSummary(
  filterOrOptions?: string | null | { filterType?: string | null; typeFilter?: string | null }
): Promise<ReturnSummaryItem[]> {
  let filterVal: string | null = null;
  if (typeof filterOrOptions === "string") {
    filterVal = filterOrOptions;
  } else if (filterOrOptions && typeof filterOrOptions === "object") {
    filterVal = filterOrOptions.filterType ?? filterOrOptions.typeFilter ?? null;
  }

  return invoke<ReturnSummaryItem[]>("get_returns_summary", {
    filterType: filterVal,
    typeFilter: filterVal,
  });
}

/**
 * Retrieves the complete detail of a specific return voucher by its unique ID,
 * including counterparty metadata and line items.
 * 
 * Maps to Tauri command: `get_return_detail`
 */
export async function getReturnDetail(returnId: string): Promise<ReturnDetail> {
  return invoke<ReturnDetail>("get_return_detail", { returnId });
}

// ================================================================================================
// CUSTOMER RETURNS OPERATIONS
// ================================================================================================

/**
 * Prepares and validates a customer return quote (validates items, selling prices,
 * customer dues reduction or cash refund method, and generates a single-use token).
 * 
 * Maps to Tauri command: `prepare_customer_return`
 */
export async function prepareCustomerReturn(
  input: PrepareCustomerReturnIpcInput
): Promise<PreparedCustomerReturnQuote> {
  return invoke<PreparedCustomerReturnQuote>("prepare_customer_return", { input });
}

/**
 * Confirms and executes an atomic customer return from a valid preparation token,
 * incrementing inventory stock, reducing customer dues or recording cash refund,
 * and creating an immutable audit receipt.
 * 
 * Maps to Tauri command: `confirm_customer_return`
 */
export async function confirmCustomerReturn(
  input: ConfirmCustomerReturnIpcInput
): Promise<CustomerReturnReceipt> {
  return invoke<CustomerReturnReceipt>("confirm_customer_return", { input });
}

// ================================================================================================
// SUPPLIER RETURNS OPERATIONS
// ================================================================================================

/**
 * Prepares and validates a supplier return quote (validates available stock for reversal,
 * unit cost pricing, supplier balance adjustment, and generates a single-use token).
 * 
 * Maps to Tauri command: `prepare_supplier_return`
 */
export async function prepareSupplierReturn(
  input: PrepareSupplierReturnIpcInput
): Promise<PreparedSupplierReturnQuote> {
  return invoke<PreparedSupplierReturnQuote>("prepare_supplier_return", { input });
}

/**
 * Confirms and executes an atomic supplier return from a valid preparation token,
 * decrementing inventory stock, reducing supplier payable balance,
 * and creating an immutable audit receipt.
 * 
 * Maps to Tauri command: `confirm_supplier_return`
 */
export async function confirmSupplierReturn(
  input: ConfirmSupplierReturnIpcInput
): Promise<SupplierReturnReceipt> {
  return invoke<SupplierReturnReceipt>("confirm_supplier_return", { input });
}

export const returnsService = {
  getReturnsFormData,
  getReturnsSummary,
  getReturnDetail,
  prepareCustomerReturn,
  confirmCustomerReturn,
  prepareSupplierReturn,
  confirmSupplierReturn,
};

