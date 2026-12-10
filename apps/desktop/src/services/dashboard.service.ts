/**
 * Dashboard & Analytics IPC Service
 *
 * Provides typed operations for retrieving aggregated sales metrics, low stock alerts,
 * customer credit balance summaries, and recent activity logs via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type { DashboardSummaryDto } from "@merchant-os/shared";

/**
 * Retrieves the comprehensive real-time dashboard summary metrics using the merchant's local timezone offset.
 */
export async function getDashboardSummary(
  tzOffsetMinutes: number = -new Date().getTimezoneOffset()
): Promise<DashboardSummaryDto> {
  return invoke<DashboardSummaryDto>("get_dashboard_summary", { tzOffsetMinutes });
}

export const dashboardService = {
  getDashboardSummary,
};

