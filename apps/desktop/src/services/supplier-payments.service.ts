/**
 * Supplier Payments & Accounts Payable Ledger IPC Service
 * 
 * Provides typed operations for retrieving supplier debt/dues balances,
 * viewing chronological supplier audit ledgers, preparing debt settlement payment quotes,
 * and confirming supplier payments via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  SuppliersSummary,
  SupplierLedgerHistory,
  PrepareSupplierPaymentIpcInput,
  PreparedSupplierPaymentQuote,
  ConfirmSupplierPaymentIpcInput,
  SupplierPaymentReceipt,
} from "@merchant-os/shared";

/**
 * Retrieves all registered suppliers with their current outstanding debt/dues balances,
 * along with the aggregate accounts payable across the business.
 * 
 * Maps to Tauri command: `get_suppliers_summary`
 */
export async function getSuppliersSummary(): Promise<SuppliersSummary> {
  return invoke<SuppliersSummary>("get_suppliers_summary");
}

/**
 * Retrieves the complete chronological ledger history and current credit profile
 * for a specific supplier.
 * 
 * Maps to Tauri command: `get_supplier_ledger_history`
 */
export async function getSupplierLedgerHistory(supplierId: string): Promise<SupplierLedgerHistory> {
  return invoke<SupplierLedgerHistory>("get_supplier_ledger_history", { supplierId });
}

/**
 * Prepares and validates a supplier payment quote (validates positive payment amount,
 * caps payment against outstanding dues, verifies supplier active status,
 * and generates a single-use preparation token).
 * 
 * Maps to Tauri command: `prepare_supplier_payment`
 */
export async function prepareSupplierPayment(
  input: PrepareSupplierPaymentIpcInput
): Promise<PreparedSupplierPaymentQuote> {
  return invoke<PreparedSupplierPaymentQuote>("prepare_supplier_payment", { input });
}

/**
 * Confirms and executes an atomic supplier payment from a valid preparation token,
 * reducing outstanding supplier dues and inserting an immutable audit ledger entry.
 * 
 * Maps to Tauri command: `confirm_supplier_payment`
 */
export async function confirmSupplierPayment(
  input: ConfirmSupplierPaymentIpcInput
): Promise<SupplierPaymentReceipt> {
  return invoke<SupplierPaymentReceipt>("confirm_supplier_payment", { input });
}

export const supplierPaymentsService = {
  getSuppliersSummary,
  getSupplierLedgerHistory,
  prepareSupplierPayment,
  confirmSupplierPayment,
};

