/**
 * Merchant OS - Customer Orders & Conversion IPC Contracts
 */

import type { ProductType, OrderStatus, PaymentMethod } from "./common.js";
import type { ProductForSale, CustomerSummary, PreparedSaleItemQuote } from "./sales.js";

// --- BUILD 09: Customer Orders IPC Contracts ---

export interface CustomerOrderItemInput {
  productId: string;
  quantity: number; // millie-units (scale 1000)
  notes?: string | null;
}

export interface CreateCustomerOrderIpcInput {
  customerId?: string | null;
  items: CustomerOrderItemInput[];
  notes?: string | null;
  source?: "WALK_IN" | "WHATSAPP" | string | null;
  whatsappMessageId?: string | null;
}

export interface UpdateCustomerOrderIpcInput {
  orderId: string;
  customerId?: string | null;
  items: CustomerOrderItemInput[];
  notes?: string | null;
}

export interface CustomerOrderItemDetail {
  id: string;
  orderId: string;
  productId: string;
  productName: string;
  productType: ProductType;
  unit: string;
  quantity: number; // millie-units
  unitPriceCents: number; // paise/cents
  lineTotalCents: number; // paise/cents
  availableStock: number; // informational current stock
  notes: string | null;
}

export interface CustomerOrderDetail {
  id: string;
  orderNumber: string;
  customerId: string | null;
  customerName: string | null;
  customerPhone: string | null;
  status: OrderStatus;
  totalAmountCents: number;
  convertedSaleId: string | null;
  convertedSaleNumber?: string | null;
  notes: string | null;
  source?: "WALK_IN" | "WHATSAPP" | string | null;
  whatsappMessageId?: string | null;
  userId: string;
  userName?: string;
  items: CustomerOrderItemDetail[];
  createdAt: string;
  updatedAt: string;
}

export interface CustomerOrderSummaryItem {
  id: string;
  orderNumber: string;
  customerId: string | null;
  customerName: string | null;
  customerPhone: string | null;
  status: OrderStatus;
  itemCount: number;
  totalAmountCents: number;
  convertedSaleId: string | null;
  notes: string | null;
  source?: "WALK_IN" | "WHATSAPP" | string | null;
  whatsappMessageId?: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface CustomerOrdersFormData {
  customers: CustomerSummary[];
  products: ProductForSale[];
}

export interface PrepareOrderConversionIpcInput {
  orderId: string;
  settlementMode: "PAID" | "CREDIT";
  paymentMethod?: PaymentMethod | null;
}

export interface PreparedOrderConversionQuote {
  preparationToken: string;
  orderId: string;
  orderNumber: string;
  saleId: string;
  saleNumber: string;
  customerId: string | null;
  customerName: string | null;
  customerPhone: string | null;
  items: PreparedSaleItemQuote[];
  totalAmountCents: number;
  paidAmountCents: number;
  creditAmountCents: number;
  settlementMode: "PAID" | "CREDIT";
  paymentMethod: PaymentMethod | null;
  preparedAt: string;
}

export interface ConfirmOrderConversionIpcInput {
  preparationToken: string;
}

