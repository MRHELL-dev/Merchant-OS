/**
 * Merchant OS - Sales & POS Checkout IPC Contracts
 */

import type { ProductType, PaymentMethod } from "./common.js";

// --- BUILD 07: Sales / POS IPC Contracts ---

export interface ProductForSale {
  id: string;
  name: string;
  productType: ProductType;
  unit: string;
  costPriceCents: number;
  sellingPriceCents: number;
  currentQuantity: number; // millie-units (scale 1000)
  barcode?: string | null;
}

export interface CustomerSummary {
  id: string;
  name: string;
  phone: string | null;
  currentBalanceCents: number;
}

export interface SalesFormData {
  customers: CustomerSummary[];
  products: ProductForSale[];
}

export interface CreateCustomerForSaleInput {
  name: string;
  phone?: string | null;
}

export interface SaleItemIpcInput {
  productId: string;
  quantity: number; // millie-units (scale 1000)
}

export interface PrepareSaleIpcInput {
  customerId?: string | null;
  items: SaleItemIpcInput[];
  settlementMode: "PAID" | "CREDIT";
  paymentMethod?: PaymentMethod | null;
}

export interface PreparedSaleItemQuote {
  productId: string;
  productName: string;
  unit: string;
  quantity: number;
  unitPriceCents: number;
  lineTotalCents: number;
}

export interface PreparedSaleQuote {
  preparationToken: string;
  saleId: string;
  saleNumber: string;
  customerId: string | null;
  customerName: string | null;
  items: PreparedSaleItemQuote[];
  totalAmountCents: number;
  paidAmountCents: number;
  creditAmountCents: number;
  settlementMode: "PAID" | "CREDIT";
  paymentMethod: PaymentMethod | null;
  preparedAt: string;
}

export interface ConfirmSaleIpcInput {
  preparationToken: string;
}

export interface SaleReceiptItem {
  productId: string;
  productName: string;
  unit: string;
  quantity: number;
  unitPriceCents: number;
  totalCents: number;
}

export interface SaleReceipt {
  saleId: string;
  saleNumber: string;
  customerId: string | null;
  customerName: string | null;
  customerPhone: string | null;
  items: SaleReceiptItem[];
  totalAmountCents: number;
  paidAmountCents: number;
  creditAmountCents: number;
  settlementMode: "PAID" | "CREDIT";
  paymentMethod: PaymentMethod | null;
  saleDate: string;
  createdAt: string;
}

