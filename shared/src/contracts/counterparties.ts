/**
 * Merchant OS - Customer & Supplier Dues, Credits, and Ledger Contracts
 */

import type { CustomerLedgerEntryType, SupplierLedgerEntryType, PaymentMethod } from "./common.js";

// --- BUILD 08: Customer Credits & Payments IPC Contracts ---

export interface CustomerCreditItem {
  id: string;
  name: string;
  phone: string | null;
  address: string | null;
  currentCreditCents: number;
  isActive: number;
  createdAt: string;
  updatedAt: string;
}

export interface CustomerCreditsSummary {
  customers: CustomerCreditItem[];
  totalOutstandingCents: number;
}

export interface CustomerLedgerItem {
  id: string;
  customerId: string;
  entryType: CustomerLedgerEntryType;
  amountCents: number;
  balanceBeforeCents: number;
  balanceAfterCents: number;
  referenceType: "SALE" | "PAYMENT" | "RETURN";
  referenceId: string;
  notes: string | null;
  userId: string;
  userName?: string;
  createdAt: string;
}

export interface CustomerLedgerHistory {
  customer: CustomerCreditItem;
  entries: CustomerLedgerItem[];
}

export interface PrepareCustomerPaymentIpcInput {
  customerId: string;
  amountCents: number;
  paymentMethod: PaymentMethod;
  notes?: string | null;
}

export interface PreparedCustomerPaymentQuote {
  preparationToken: string;
  paymentId: string;
  customerId: string;
  customerName: string;
  customerPhone: string | null;
  amountCents: number;
  balanceBeforeCents: number;
  balanceAfterCents: number;
  paymentMethod: PaymentMethod;
  notes: string | null;
  preparedAt: string;
}

export interface ConfirmCustomerPaymentIpcInput {
  preparationToken: string;
}

export interface CustomerPaymentReceipt {
  paymentId: string;
  customerId: string;
  customerName: string;
  customerPhone: string | null;
  amountCents: number;
  balanceBeforeCents: number;
  balanceAfterCents: number;
  paymentMethod: PaymentMethod;
  notes: string | null;
  paymentDate: string;
  createdAt: string;
}

// --- PACKAGE B / FEATURE 1: Supplier Payments IPC Contracts ---

export interface SupplierItem {
  id: string;
  name: string;
  phone: string | null;
  address: string | null;
  currentOutstandingCents: number;
  isActive: number;
  createdAt: string;
  updatedAt: string;
}

export interface SuppliersSummary {
  suppliers: SupplierItem[];
  totalOutstandingCents: number;
}

export interface SupplierLedgerItem {
  id: string;
  supplierId: string;
  entryType: SupplierLedgerEntryType;
  amountCents: number;
  balanceBeforeCents: number;
  balanceAfterCents: number;
  referenceType: "PURCHASE" | "PAYMENT" | "RETURN";
  referenceId: string;
  notes: string | null;
  userId: string;
  userName?: string;
  createdAt: string;
}

export interface SupplierLedgerHistory {
  supplier: SupplierItem;
  entries: SupplierLedgerItem[];
}

export interface PrepareSupplierPaymentIpcInput {
  supplierId: string;
  amountCents: number;
  paymentMethod: PaymentMethod;
  notes?: string | null;
}

export interface PreparedSupplierPaymentQuote {
  preparationToken: string;
  paymentId: string;
  supplierId: string;
  supplierName: string;
  supplierPhone: string | null;
  amountCents: number;
  balanceBeforeCents: number;
  balanceAfterCents: number;
  paymentMethod: PaymentMethod;
  notes: string | null;
  preparedAt: string;
}

export interface ConfirmSupplierPaymentIpcInput {
  preparationToken: string;
}

export interface SupplierPaymentReceipt {
  paymentId: string;
  supplierId: string;
  supplierName: string;
  supplierPhone: string | null;
  amountCents: number;
  balanceBeforeCents: number;
  balanceAfterCents: number;
  paymentMethod: PaymentMethod;
  notes: string | null;
  paymentDate: string;
  createdAt: string;
}

