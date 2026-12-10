/**
 * Merchant OS - Purchase & Supplier Procurement IPC Contracts
 */

import type { ProductType, PaymentMethod } from "./common.js";

// --- BUILD 06: Purchase IPC Contracts ---

export interface SupplierSummary {
  id: string;
  name: string;
  phone: string | null;
  address: string | null;
  currentOutstandingCents: number;
}

export interface CreateSupplierForPurchaseInput {
  name: string;
  phone?: string | null;
}

export interface ProductForPurchase {
  id: string;
  name: string;
  productType: ProductType;
  unit: string;
  costPriceCents: number;
  sellingPriceCents: number;
  currentQuantity: number;
  barcode?: string | null;
}

export interface PurchaseFormData {
  suppliers: SupplierSummary[];
  products: ProductForPurchase[];
}

export interface PurchaseItemIpcInput {
  productId: string;
  quantity: number; // millie-units (scale 1000)
  unitCostCents: number; // actual buying price in cents
}

export interface PreparePurchaseIpcInput {
  supplierId: string;
  items: PurchaseItemIpcInput[];
  paidAmountCents: number;
  paymentMethod?: PaymentMethod | null;
  purchaseDate?: string | null;
}

export interface PreparedPurchaseItemQuote {
  productId: string;
  productName: string;
  unit: string;
  quantity: number; // millie-units
  unitCostCents: number;
  lineTotalCents: number;
}

export interface PreparedPurchaseQuote {
  preparationToken: string; // opaque server-generated token
  purchaseId: string;
  purchaseNumber: string;
  supplierId: string;
  supplierName: string;
  items: PreparedPurchaseItemQuote[];
  totalAmountCents: number;
  paidAmountCents: number;
  creditAmountCents: number;
  paymentStatus: "PAID" | "PARTIAL" | "CREDIT";
  paymentMethod: PaymentMethod | null;
  purchaseDate: string;
  preparedAt: string;
}

export interface ConfirmPurchaseIpcInput {
  preparationToken: string;
}

export interface PurchaseReceiptItem {
  productId: string;
  productName: string;
  unit: string;
  quantity: number;
  unitCostCents: number;
  totalCents: number;
}

export interface PurchaseReceipt {
  purchaseId: string;
  purchaseNumber: string;
  supplierId: string;
  supplierName: string;
  supplierPhone: string | null;
  items: PurchaseReceiptItem[];
  totalAmountCents: number;
  paidAmountCents: number;
  creditAmountCents: number;
  paymentStatus: "PAID" | "PARTIAL" | "CREDIT";
  paymentMethod: PaymentMethod | null;
  purchaseDate: string;
  createdAt: string;
}

