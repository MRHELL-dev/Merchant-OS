/**
 * Customer Credits, Khata Ledger, and Dues Settlement IPC Service
 * 
 * Provides typed operations for retrieving customer credit balances,
 * viewing chronological audit ledgers, preparing dues settlement payment quotes,
 * and confirming customer debt payments via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  CustomerCreditsSummary,
  CustomerLedgerHistory,
  PrepareCustomerPaymentIpcInput,
  PreparedCustomerPaymentQuote,
  ConfirmCustomerPaymentIpcInput,
  CustomerPaymentReceipt,
} from "@merchant-os/shared";

/**
 * Retrieves all registered customers with their current credit/dues balances,
 * along with the aggregate outstanding dues across the business.
 * 
 * Maps to Tauri command: `get_customer_credits_summary`
 */
export async function getCustomerCreditsSummary(): Promise<CustomerCreditsSummary> {
  return invoke<CustomerCreditsSummary>("get_customer_credits_summary");
}

/**
 * Retrieves the complete chronological ledger history and current credit profile
 * for a specific customer.
 * 
 * Maps to Tauri command: `get_customer_ledger_history`
 */
export async function getCustomerLedgerHistory(customerId: string): Promise<CustomerLedgerHistory> {
  return invoke<CustomerLedgerHistory>("get_customer_ledger_history", { customerId });
}

/**
 * Prepares and validates a customer payment quote (validates positive payment amount,
 * caps payment against outstanding dues, verifies customer active status,
 * and generates a single-use preparation token).
 * 
 * Maps to Tauri command: `prepare_customer_payment`
 */
export async function prepareCustomerPayment(
  input: PrepareCustomerPaymentIpcInput
): Promise<PreparedCustomerPaymentQuote> {
  return invoke<PreparedCustomerPaymentQuote>("prepare_customer_payment", { input });
}

/**
 * Confirms and executes an atomic customer payment from a valid preparation token,
 * reducing outstanding customer credit and inserting an immutable audit ledger entry.
 * 
 * Maps to Tauri command: `confirm_customer_payment`
 */
export async function confirmCustomerPayment(
  input: ConfirmCustomerPaymentIpcInput
): Promise<CustomerPaymentReceipt> {
  return invoke<CustomerPaymentReceipt>("confirm_customer_payment", { input });
}

export const creditsService = {
  getCustomerCreditsSummary,
  getCustomerLedgerHistory,
  prepareCustomerPayment,
  confirmCustomerPayment,
};

