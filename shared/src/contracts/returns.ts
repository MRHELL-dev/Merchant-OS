/**
 * Merchant OS - Customer & Supplier Returns & Stock Reversals
 */

import type { ProductType, PaymentMethod, ReturnType } from "./common.js";
import type { ProductForSale, CustomerSummary } from "./sales.js";
import type { SupplierSummary } from "./purchases.js";

// --- BUILD 10: Returns & Stock Reversal IPC Contracts ---

export interface ReturnItemInput {
  productId: string;
  quantity: number; // millie-units (scale 1000)
}

export interface PrepareCustomerReturnIpcInput {
  customerId?: string | null;
  referenceSaleId?: string | null;
  items: ReturnItemInput[];
  reason: string;
  refundPaymentMethod?: PaymentMethod | null;
}

export interface PreparedCustomerReturnItemQuote {
  productId: string;
  productName: string;
  productType: ProductType;
  unit: string;
  quantity: number;
  unitPriceCents: number; // Selling price
  lineTotalCents: number;
}

export interface PreparedCustomerReturnQuote {
  preparationToken: string;
  returnId: string;
  returnNumber: string;
  customerId: string | null;
  customerName: string | null;
  customerPhone: string | null;
  referenceSaleId: string | null;
  items: PreparedCustomerReturnItemQuote[];
  totalAmountCents: number;
  debtReductionCents: number;
  refundAmountCents: number;
  refundPaymentMethod: PaymentMethod | null;
  balanceBeforeCents: number;
  balanceAfterCents: number;
  reason: string;
  preparedAt: string;
}

export interface ConfirmCustomerReturnIpcInput {
  preparationToken: string;
}

export interface CustomerReturnReceipt {
  returnId: string;
  returnNumber: string;
  customerId: string | null;
  customerName: string | null;
  items: PreparedCustomerReturnItemQuote[];
  totalAmountCents: number;
  debtReductionCents: number;
  refundAmountCents: number;
  refundPaymentMethod: PaymentMethod | null;
  balanceBeforeCents: number;
  balanceAfterCents: number;
  reason: string;
  createdAt: string;
}

export interface PrepareSupplierReturnIpcInput {
  supplierId?: string | null;
  referencePurchaseId?: string | null;
  items: ReturnItemInput[];
  reason: string;
}

export interface PreparedSupplierReturnItemQuote {
  productId: string;
  productName: string;
  productType: ProductType;
  unit: string;
  quantity: number;
  unitCostCents: number; // Cost price
  lineTotalCents: number;
  availableStock: number;
}

export interface PreparedSupplierReturnQuote {
  preparationToken: string;
  returnId: string;
  returnNumber: string;
  supplierId: string | null;
  supplierName: string | null;
  referencePurchaseId: string | null;
  items: PreparedSupplierReturnItemQuote[];
  totalAmountCents: number;
  balanceBeforeCents: number;
  balanceAfterCents: number;
  reason: string;
  preparedAt: string;
}

export interface ConfirmSupplierReturnIpcInput {
  preparationToken: string;
}

export interface SupplierReturnReceipt {
  returnId: string;
  returnNumber: string;
  supplierId: string | null;
  supplierName: string | null;
  items: PreparedSupplierReturnItemQuote[];
  totalAmountCents: number;
  balanceBeforeCents: number;
  balanceAfterCents: number;
  reason: string;
  createdAt: string;
}

export interface ReturnSummaryItem {
  id: string;
  returnNumber: string;
  returnType: ReturnType;
  counterpartyName: string | null;
  itemCount: number;
  totalAmountCents: number;
  reason: string;
  createdAt: string;
}

export interface ReturnItemDetail {
  productId: string;
  productName: string;
  productType: ProductType;
  unit: string;
  quantity: number;
  unitPriceCents: number;
  totalCents: number;
}

export interface ReturnDetail {
  id: string;
  returnNumber: string;
  returnType: ReturnType;
  referenceId: string | null;
  customerId: string | null;
  customerName: string | null;
  supplierId: string | null;
  supplierName: string | null;
  totalAmountCents: number;
  reason: string;
  adminUserId: string;
  adminUserName?: string;
  items: ReturnItemDetail[];
  createdAt: string;
}

export interface ReturnReferenceItemDto {
  productId: string;
  productName: string;
  productType: ProductType;
  unit: string;
  originalQuantity: number;
  alreadyReturnedQuantity: number;
  remainingReturnableQuantity: number;
  unitPriceCents: number;
}

export interface ReturnReferenceSaleDto {
  id: string;
  saleNumber: string;
  customerId: string | null;
  customerName: string | null;
  saleDate: string;
  totalAmountCents: number;
  items: ReturnReferenceItemDto[];
}

export interface ReturnReferencePurchaseDto {
  id: string;
  purchaseNumber: string;
  supplierId: string;
  supplierName: string;
  purchaseDate: string;
  totalAmountCents: number;
  items: ReturnReferenceItemDto[];
}

export interface ReturnsFormData {
  customers: CustomerSummary[];
  suppliers: SupplierSummary[];
  products: ProductForSale[];
  sales?: ReturnReferenceSaleDto[];
  purchases?: ReturnReferencePurchaseDto[];
}

