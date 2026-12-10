/**
 * Merchant OS - Dashboard Metrics & Daily Reporting Contracts
 */

import type { DemandRecommendationDto } from "./ai.js";


export interface DashboardTodaySalesDto {
  totalSalesCents: number;
  totalSalesCount: number;
  paidAmountCents: number;
  creditAmountCents: number;
}

export interface DashboardStockAlertsDto {
  lowStockCount: number;
  outOfStockCount: number;
  totalAlertsCount: number;
}

export interface DashboardPendingOrdersDto {
  pendingOrdersCount: number;
  pendingOrdersTotalCents: number;
}

export interface DashboardMoneyDueDto {
  customerOutstandingCents: number;
  supplierOutstandingCents: number;
  netReceivableCents: number;
}

export interface DashboardAlertItemDto {
  id: string;
  level: "CRITICAL" | "WARNING" | "INFO";
  title: string;
  message: string;
}

export interface DashboardRecentActivityItemDto {
  id: string;
  action: string;
  entityType: string;
  entityId: string;
  userId: string;
  details: string;
  timestamp: string;
}

export interface DashboardSummaryDto {
  todaySales: DashboardTodaySalesDto;
  stockAlerts: DashboardStockAlertsDto;
  pendingOrders: DashboardPendingOrdersDto;
  moneyDue: DashboardMoneyDueDto;
  urgentStock: DemandRecommendationDto[];
  importantAlerts: DashboardAlertItemDto[];
  recentActivity: DashboardRecentActivityItemDto[];
}

export interface DailyTopSoldItemDto {
  productId: string;
  productName: string;
  unit: string;
  quantitySoldMillie: number;
  totalSellingCents: number;
  unitSellingPriceCents?: number;
  totalCostCents?: number | null;
  hasReliableCost?: boolean;
  marginPercentage?: number | null;
}

export interface DailyCreditDetailDto {
  saleId: string;
  saleNumber: string;
  customerId: string | null;
  customerName: string;
  creditAmountCents: number;
  totalAmountCents: number;
  timestamp: string;
}

export interface DailyReportDto {
  reportDate: string;
  totalSellingCents: number;
  totalCostCents: number;
  markupPercentage: number;
  paidAmountCents: number;
  creditAmountCents: number;
  creditTransactionCount: number;
  topSoldProducts: DailyTopSoldItemDto[];
  creditTransactions: DailyCreditDetailDto[];
  completedSalesCount?: number;
  totalItemsSoldMillie?: number;
  averageTransactionValueCents?: number;
  grossMarginPercentage?: number | null;
  hasReliableCost?: boolean;
  cashReceivedCents?: number;
  upiReceivedCents?: number;
  bankCardReceivedCents?: number;
  otherPaymentsCents?: number;
  totalCollectedCents?: number;
  creditSettlementsCollectedCents?: number;
  customerReturnsCount?: number;
  customerReturnsCents?: number;
  customerRefundsCents?: number;
  netSalesCents?: number;
}

