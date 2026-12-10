/**
 * Merchant OS - Operating Expenses & Unified History IPC Contracts
 */

import type { ProductType, ExpenseCategory } from "./common.js";

// --- PACKAGE B / FEATURE 2: Expenses IPC Contracts ---

export interface ExpenseItem {
  id: string;
  expenseName: string;
  amountCents: number;
  category: ExpenseCategory;
  expenseDate: string;
  expenseTime: string | null;
  notes: string | null;
  userId: string;
  userName?: string | null;
  createdAt: string;
}

export interface ExpensesSummary {
  expenses: ExpenseItem[];
  totalExpenseCents: number;
  totalCount: number;
  totalAmountCents?: number;
  categories?: string[];
}

export interface PrepareExpenseIpcInput {
  expenseName: string;
  amountCents: number;
  category: string;
  expenseDate: string;
  expenseTime?: string | null;
  notes?: string | null;
}

export interface PreparedExpenseQuote {
  preparationToken: string;
  expenseId: string;
  expenseName: string;
  amountCents: number;
  category: string;
  expenseDate: string;
  expenseTime: string | null;
  notes: string | null;
  preparedAt: string;
}

export interface ConfirmExpenseIpcInput {
  preparationToken: string;
}

export interface ExpenseReceipt {
  expenseId: string;
  expenseName: string;
  amountCents: number;
  category: string;
  expenseDate: string;
  expenseTime: string | null;
  notes: string | null;
  userId: string;
  userName?: string | null;
  createdAt: string;
}

// --- PACKAGE B / FEATURE 3: Unified Sales & Purchase History IPC Contracts ---

export type UnifiedTransactionType =
  | "SALE"
  | "PURCHASE"
  | "EXPENSE"
  | "CUSTOMER_RETURN"
  | "SUPPLIER_RETURN";

export interface UnifiedTransactionItem {
  id: string;
  transactionType: UnifiedTransactionType;
  referenceNumber: string;
  entityName: string;
  counterpartyName: string | null;
  totalAmountCents: number;
  paidAmountCents: number | null;
  creditAmountCents: number | null;
  paymentStatus: string | null;
  paymentMethod: string | null;
  userId: string;
  userName: string | null;
  transactionDate: string;
  createdAt: string;
}

export interface UnifiedHistorySummary {
  transactions: UnifiedTransactionItem[];
  totalSalesCents: number;
  totalPurchasesCents: number;
  totalExpensesCents: number;
  totalReturnsCents: number;
  netCashflowCents: number;
}

export interface SaleItemDetail {
  id: string;
  productId: string;
  productName: string;
  productType: ProductType;
  unit: string;
  quantity: number; // millie-units (scale 1000)
  unitPriceCents: number; // historical selling price
  costPriceCents: number; // historical cost price
  totalCents: number;
}

export interface SaleDetail {
  id: string;
  saleNumber: string;
  customerId: string | null;
  customerName: string | null;
  customerPhone: string | null;
  totalAmountCents: number;
  paidAmountCents: number;
  creditAmountCents: number;
  paymentStatus: string;
  paymentMethod: string | null;
  userId: string;
  userName: string | null;
  saleDate: string;
  createdAt: string;
  items: SaleItemDetail[];
}

export interface PurchaseItemDetail {
  id: string;
  productId: string;
  productName: string;
  productType: ProductType;
  unit: string;
  quantity: number; // millie-units (scale 1000)
  unitCostCents: number; // actual buying cost
  totalCents: number;
}

export interface PurchaseDetail {
  id: string;
  purchaseNumber: string;
  supplierId: string;
  supplierName: string;
  supplierPhone: string | null;
  totalAmountCents: number;
  paidAmountCents: number;
  creditAmountCents: number;
  paymentMethod: string | null;
  userId: string;
  userName: string | null;
  purchaseDate: string;
  createdAt: string;
  items: PurchaseItemDetail[];
}

