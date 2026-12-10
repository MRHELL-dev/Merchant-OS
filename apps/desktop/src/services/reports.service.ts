/**
 * Daily Reports IPC Service
 *
 * Provides typed operations for retrieving daily financial and performance audit
 * summaries, including sales revenues, inventory costs, profit markups, and credit breakdown.
 */

import { invoke } from "@tauri-apps/api/core";
import type { DailyReportDto } from "@merchant-os/shared";

/**
 * Retrieves the compiled end-of-day summary report for a specific target date (YYYY-MM-DD)
 * evaluated in the merchant's local timezone offset (minutes East of UTC, e.g. 330 for IST).
 */
export async function getDailyReport(
  targetDate: string,
  tzOffsetMinutes: number = -new Date().getTimezoneOffset()
): Promise<DailyReportDto> {
  return invoke<DailyReportDto>("get_daily_report", { targetDate, tzOffsetMinutes });
}

export const reportsService = {
  getDailyReport,
};

