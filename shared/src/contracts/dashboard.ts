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
  soldQuantitiesByUnit?: UnitQuantitySummaryDto[];
}

export interface UnitQuantitySummaryDto {
  unit: string;
  quantityMillie: number;
}

export interface ReportsSalesSummaryDto {
  completedSalesCount: number;
  grossSalesCents: number;
  paidAtSaleCents: number;
  creditExtendedCents: number;
  creditSalesCount: number;
  averageBillValueCents: number;
  totalItemsSoldMillie: number;
  soldQuantitiesByUnit: UnitQuantitySummaryDto[];
  customerReturnsCount: number;
  linkedCustomerReturnsCount: number;
  standaloneCustomerReturnsCount: number;
  customerReturnsCents: number;
  customerReturnDebtReductionCents: number;
  customerReturnRefundsCents: number;
  netSalesCents: number;
  salesSplitBalanced: boolean;
}

export interface ReportsCollectionsSummaryDto {
  salePaymentsCashCents: number;
  salePaymentsUpiCents: number;
  salePaymentsCardBankCents: number;
  salePaymentsOtherCents: number;
  totalSalePaymentsCents: number;
  creditSettlementsCount: number;
  creditSettlementsCashCents: number;
  creditSettlementsUpiCents: number;
  creditSettlementsCardBankCents: number;
  creditSettlementsOtherCents: number;
  totalCreditSettlementsCents: number;
  totalInflowsCents: number;
  cashInflowsCents: number;
}

export interface ReportsPurchasesSummaryDto {
  purchasesCount: number;
  fullyPaidPurchasesCount: number;
  partiallyPaidPurchasesCount: number;
  creditPurchasesCount: number;
  totalPurchasesCents: number;
  paidAtPurchaseCents: number;
  creditAtPurchaseCents: number;
  supplierReturnsCount: number;
  linkedSupplierReturnsCount: number;
  standaloneSupplierReturnsCount: number;
  supplierReturnsCents: number;
  supplierReturnPayableReductionCents: number;
  supplierRefundsReceivedCents: number;
  netPurchasesCents: number;
  supplierSettlementsCount: number;
  supplierSettlementsCents: number;
  purchaseOutflowsCashCents: number;
  purchaseOutflowsUpiCents: number;
  purchaseOutflowsCardBankCents: number;
  purchaseOutflowsOtherCents: number;
  totalPurchaseOutflowsCents: number;
  purchasesSplitBalanced: boolean;
}

export interface ExpenseCategoryBreakdownDto {
  category: string;
  count: number;
  totalCents: number;
  sharePercentage: number;
}

export interface ReportsExpensesSummaryDto {
  expensesCount: number;
  totalExpensesCents: number;
  categoryBreakdown: ExpenseCategoryBreakdownDto[];
}

export interface ReportExpenseDetailItemDto {
  id: string;
  expenseName: string;
  category: string;
  amountCents: number;
  expenseDate: string;
  expenseTime: string | null;
  notes: string | null;
  userId: string;
  userName: string | null;
}

export interface ReportExpenseDetailsResponseDto {
  startDate: string;
  endDate: string;
  category: string | null;
  totalCount: number;
  totalAmountCents: number;
  truncated: boolean;
  items: ReportExpenseDetailItemDto[];
}

export interface ReportsProfitabilitySummaryDto {
  grossCogsCents: number | null;
  returnedCogsCents: number | null;
  netCogsCents: number | null;
  grossProfitCents: number | null;
  grossMarginPercentage: number | null;
  markupPercentage: number | null;
  operatingProfitCents: number | null;
  hasReliableCost: boolean;
  missingCostItemsCount: number;
  incompleteRecordsCount: number;
  unreliabilityReasons: string[];
}

export interface ReportsCashMovementDto {
  inflowsFromSalesCents: number;
  inflowsFromCreditSettlementsCents: number;
  totalInflowsCents: number;
  outflowsForPurchasesCents: number;
  outflowsForSupplierSettlementsCents: number;
  outflowsForCustomerRefundsCents: number;
  outflowsForExpensesCents: number;
  totalOutflowsCents: number;
  netCashMovementCents: number;
  cashOnlyNetMovementCents: number;
  confirmedCashInflowsCents: number;
  confirmedCashOutflowsCents: number;
  confirmedNonCashInflowsCents: number;
  confirmedNonCashOutflowsCents: number;
  unclassifiedInflowsCents: number;
  unclassifiedOutflowsCents: number;
  isCashClassificationComplete: boolean;
}

export interface ReportsOutstandingSnapshotDto {
  customerReceivablesCents: number;
  supplierPayablesCents: number;
  netWorkingReceivableCents: number;
}

export interface ReportProductPerformanceDto {
  productId: string;
  productName: string;
  unit: string;
  currentStockMillie: number;
  grossQuantitySoldMillie: number;
  returnedQuantityMillie: number;
  netQuantitySoldMillie: number;
  grossRevenueCents: number;
  returnedRevenueCents: number;
  netRevenueCents: number;
  totalCostCents: number | null;
  grossProfitCents: number | null;
  marginPercentage: number | null;
  hasReliableCost: boolean;
}

export interface ReportsProductPerformanceSectionDto {
  topByQuantity: ReportProductPerformanceDto[];
  topByRevenue: ReportProductPerformanceDto[];
  topByGrossProfit: ReportProductPerformanceDto[];
  lowVelocityProducts: ReportProductPerformanceDto[];
  unreliableCostProductsCount: number;
}

export interface ReportDailyTrendPointDto {
  date: string;
  grossSalesCents: number;
  netSalesCents: number;
  expensesCents: number;
  netCashMovementCents: number;
}

export interface ReportsPeriodComparisonDto {
  prevStartDate: string;
  prevEndDate: string;
  prevGrossSalesCents: number;
  prevNetSalesCents: number;
  prevExpensesCents: number;
  prevNetCashMovementCents: number;
  prevOperatingProfitCents: number | null;
  grossSalesDeltaCents: number;
  netSalesDeltaCents: number;
  expensesDeltaCents: number;
  netCashMovementDeltaCents: number;
  operatingProfitDeltaCents: number | null;
  grossSalesDeltaPct: number | null;
  netSalesDeltaPct: number | null;
  expensesDeltaPct: number | null;
}

export interface ReportsAnalyticsDto {
  startDate: string;
  endDate: string;
  dayCount: number;
  sales: ReportsSalesSummaryDto;
  collections: ReportsCollectionsSummaryDto;
  purchasesAndPayables: ReportsPurchasesSummaryDto;
  expenses: ReportsExpensesSummaryDto;
  profitability: ReportsProfitabilitySummaryDto;
  cashMovement: ReportsCashMovementDto;
  outstandingSnapshot: ReportsOutstandingSnapshotDto;
  productPerformance: ReportsProductPerformanceSectionDto;
  creditSalesDetails: DailyCreditDetailDto[];
  dailyTrend: ReportDailyTrendPointDto[];
  comparison: ReportsPeriodComparisonDto | null;
}

