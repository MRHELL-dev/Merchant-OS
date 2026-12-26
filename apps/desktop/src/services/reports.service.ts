/**
 * Daily Reports IPC Service
 *
 * Provides typed operations for retrieving daily financial and performance audit
 * summaries, including sales revenues, inventory costs, profit markups, and credit breakdown.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  DailyReportDto,
  ReportExpenseDetailsResponseDto,
  ReportsAnalyticsDto,
} from "@merchant-os/shared";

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

/**
 * Retrieves the comprehensive Reports & Analytics summary for an inclusive calendar date range
 * (`startDate`..=`endDate` in YYYY-MM-DD), optionally including a comparison against the immediately
 * preceding period of equal day count.
 */
export async function getReportsAnalytics(
  startDate: string,
  endDate: string,
  comparePrevious: boolean = false,
  tzOffsetMinutes: number = -new Date().getTimezoneOffset()
): Promise<ReportsAnalyticsDto> {
  return invoke<ReportsAnalyticsDto>("get_reports_analytics", {
    startDate,
    endDate,
    comparePrevious,
    tzOffsetMinutes,
  });
}

/**
 * Retrieves authorized expense detail drill-down rows for a report date range and optional category.
 * Requires both REPORTS and EXPENSES permissions on the backend.
 */
export async function getReportExpenseDetails(
  startDate: string,
  endDate: string,
  category?: string | null,
  tzOffsetMinutes: number = -new Date().getTimezoneOffset()
): Promise<ReportExpenseDetailsResponseDto> {
  return invoke<ReportExpenseDetailsResponseDto>("get_report_expense_details", {
    startDate,
    endDate,
    category: category ?? null,
    tzOffsetMinutes,
  });
}

export const reportsService = {
  getDailyReport,
  getReportsAnalytics,
  getReportExpenseDetails,
};

