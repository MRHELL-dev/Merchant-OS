/**
 * Unified Transaction History & Ledger Audit IPC Service
 * 
 * Provides typed operations for querying the unified historical ledger of all
 * business transactions (sales, purchases, expenses, customer returns, supplier returns)
 * and aggregate financial cashflow metrics via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  UnifiedHistorySummary,
} from "@merchant-os/shared";

/**
 * Retrieves the complete chronological list of unified business transactions
 * and authoritative financial cashflow totals (sales, purchases, expenses, returns, net cashflow).
 * 
 * Maps to Tauri command: `get_unified_transactions`
 */
export async function getUnifiedTransactions(): Promise<UnifiedHistorySummary> {
  return invoke<UnifiedHistorySummary>("get_unified_transactions");
}

export const unifiedHistoryService = {
  getUnifiedTransactions,
};

