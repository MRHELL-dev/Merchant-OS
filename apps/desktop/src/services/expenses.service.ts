/**
 * Operating Expenses & Cost Tracking IPC Service
 * 
 * Provides typed operations for retrieving operating expenses summary,
 * preparing expense quotes with category validation, and confirming
 * atomic expense commitments via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  ExpensesSummary,
  PrepareExpenseIpcInput,
  PreparedExpenseQuote,
  ConfirmExpenseIpcInput,
  ExpenseReceipt,
} from "@merchant-os/shared";

/**
 * Retrieves all registered operating expenses and total expense metrics
 * across the business.
 * 
 * Maps to Tauri command: `get_expenses_summary`
 */
export async function getExpensesSummary(): Promise<ExpensesSummary> {
  return invoke<ExpensesSummary>("get_expenses_summary");
}

/**
 * Prepares and validates an operating expense quote (validates category,
 * positive amount, date/time formats, and generates a single-use preparation token).
 * 
 * Maps to Tauri command: `prepare_expense`
 */
export async function prepareExpense(
  input: PrepareExpenseIpcInput
): Promise<PreparedExpenseQuote> {
  return invoke<PreparedExpenseQuote>("prepare_expense", { input });
}

/**
 * Confirms and executes an atomic expense commitment from a valid preparation token,
 * inserting an immutable expense record with audit tracking.
 * 
 * Maps to Tauri command: `confirm_expense`
 */
export async function confirmExpense(
  input: ConfirmExpenseIpcInput
): Promise<ExpenseReceipt> {
  return invoke<ExpenseReceipt>("confirm_expense", { input });
}

export function cancelExpense(input: ConfirmExpenseIpcInput): Promise<void> {
  return invoke<void>("cancel_expense", { input });
}

export const expensesService = {
  cancelExpense,
  getExpensesSummary,
  prepareExpense,
  confirmExpense,
};

