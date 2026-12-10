/**
 * Merchant OS - Common Foundation Types, Primitives, and Entities
 */

// --- Foundation Contracts ---
export interface SystemStatus {
  status: string;
  database: string;
  sqliteVersion: string;
  internet: string;
  timestamp: string;
}

export const SYSTEM_DEFAULTS = {
  status: "LOCAL SYSTEM ONLINE",
  databaseConnected: "SQLite — Connected",
  internet: "Not Required",
} as const;

// --- Domain Invariants & Constants ---
/** Fixed scale factor for deterministic fractional quantity arithmetic (millie-units: 1 unit = 1000) */
export const QUANTITY_SCALE = 1000 as const;

// --- Domain Enums & Types ---
export type Role = "ADMIN" | "EMPLOYEE";

export const PERMISSION_KEYS = [
  "DASHBOARD",
  "SALES",
  "PURCHASES",
  "INVENTORY",
  "PRICES",
  "CUSTOMERS",
  "CUSTOMER_CREDITS",
  "CUSTOMER_ORDERS",
  "SUPPLIERS",
  "RETURNS",
  "CORRECTION",
  "EMPLOYEES",
  "PERMISSIONS",
  "EXPENSES",
  "TRANSACTION_HISTORY",
  "REPORTS",
  "BUSINESS_PROFILE",
  "BACKUP_RESTORE",
] as const;

export type PermissionKey = (typeof PERMISSION_KEYS)[number];


export type ProductType = "PACKAGED" | "LOOSE";
export type StockStatus = "LOW_STOCK" | "NORMAL";
export type BarcodeType = "MANUFACTURER" | "WEIGHING_SCALE" | "INTERNAL";
export type MovementType = "INITIAL_STOCK" | "PURCHASE" | "SALE" | "CUSTOMER_RETURN" | "SUPPLIER_RETURN" | "CORRECTION";
export type StockReferenceType = "PRODUCTS" | "SALES" | "PURCHASES" | "RETURNS" | "STOCK_CORRECTIONS";
export type CorrectionReason = "DAMAGED" | "EXPIRED" | "LOST" | "MISCOUNT";
export type CustomerLedgerEntryType = "SALE_CREDIT" | "PAYMENT_RECEIVED" | "RETURN_CREDIT";
export type SupplierLedgerEntryType = "PURCHASE_CREDIT" | "PAYMENT_MADE" | "RETURN_DEBIT";
export type OrderStatus = "DRAFT" | "CONVERTED" | "CANCELLED";
export type SalePaymentStatus = "PAID" | "PARTIAL" | "UNPAID";
export type PaymentMethod = "CASH" | "UPI" | "BANK_TRANSFER" | "CARD" | "OTHER";
export type PaymentType =
  | "CUSTOMER_SALE"
  | "CUSTOMER_CREDIT_SETTLEMENT"
  | "PURCHASE_PAYMENT"
  | "SUPPLIER_DUES_SETTLEMENT"
  | "CUSTOMER_RETURN_REFUND";
export type RelatedEntityType = "SALE" | "CUSTOMER" | "PURCHASE" | "SUPPLIER" | "RETURN";
export type ReturnType = "CUSTOMER_RETURN" | "SUPPLIER_RETURN";
export type ExpenseCategory =
  | "RENT"
  | "ELECTRICITY"
  | "WATER"
  | "INTERNET"
  | "TRANSPORT"
  | "SALARY"
  | "MAINTENANCE"
  | "PACKAGING"
  | "MISCELLANEOUS"
  | "UTILITIES"
  | "TEA_SNACKS"
  | "OTHER";


// --- Domain Entity Contracts ---

export interface Business {
  id: string;
  name: string;
  phone: string;
  address: string;
  createdAt: string;
  updatedAt: string;
}

export interface User {
  id: string;
  username: string;
  passwordHash: string;
  role: Role;
  isActive: number;
  createdAt: string;
  updatedAt: string;
}

export interface Permission {
  id: string;
  userId: string;
  featureKey: string;
  isEnabled: number;
  updatedAt: string;
}

export interface Category {
  id: string;
  name: string;
  slug: string;
  description: string | null;
  createdAt: string;
}

export interface Product {
  id: string;
  businessId: string | null;
  categoryId: string | null;
  name: string;
  productType: ProductType;
  unit: string;
  costPriceCents: number;
  sellingPriceCents: number;
  minStockLevel: number;
  isActive: number;
  createdAt: string;
  updatedAt: string;
}

export interface BarcodeMapping {
  id: string;
  barcode: string;
  productId: string;
  barcodeType: BarcodeType;
  notes: string | null;
  createdAt: string;
}

export interface Inventory {
  id: string;
  productId: string;
  currentQuantity: number; // millie-units (scale 1000)
  lastUpdatedAt: string;
}

export interface StockMovement {
  id: string;
  productId: string;
  quantityChange: number; // signed delta in millie-units
  quantityBefore: number;
  quantityAfter: number;
  movementType: MovementType;
  referenceType: StockReferenceType;
  referenceId: string;
  userId: string;
  createdAt: string;
}

export interface StockCorrection {
  id: string;
  productId: string;
  quantityChange: number;
  reason: CorrectionReason;
  note: string;
  adminUserId: string;
  createdAt: string;
}

export interface Customer {
  id: string;
  name: string;
  phone: string | null;
  address: string | null;
  currentCreditCents: number;
  isActive: number;
  createdAt: string;
  updatedAt: string;
}

export interface CustomerLedgerEntry {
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
  createdAt: string;
}

export interface Supplier {
  id: string;
  name: string;
  phone: string | null;
  address: string | null;
  currentOutstandingCents: number;
  isActive: number;
  createdAt: string;
  updatedAt: string;
}

export interface SupplierLedgerEntry {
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
  createdAt: string;
}

export interface CustomerOrder {
  id: string;
  orderNumber: string;
  customerId: string | null;
  status: OrderStatus;
  convertedSaleId: string | null;
  notes: string | null;
  userId: string;
  createdAt: string;
  updatedAt: string;
}

export interface CustomerOrderItem {
  id: string;
  orderId: string;
  productId: string;
  quantity: number; // millie-units
  unitPriceCents: number; // paise/cents
  notes: string | null;
}

export interface Sale {
  id: string;
  saleNumber: string;
  customerId: string | null;
  totalAmountCents: number;
  paidAmountCents: number;
  creditAmountCents: number;
  paymentStatus: SalePaymentStatus;
  userId: string;
  saleDate: string;
  createdAt: string;
}

export interface SaleItem {
  id: string;
  saleId: string;
  productId: string;
  quantity: number; // millie-units
  unitPriceCents: number; // historical selling price
  costPriceCents: number; // historical cost price
  totalCents: number;
}

export interface Purchase {
  id: string;
  purchaseNumber: string;
  supplierId: string;
  totalAmountCents: number;
  paidAmountCents: number;
  creditAmountCents: number;
  paymentMethod: PaymentMethod | null;
  userId: string;
  purchaseDate: string;
  createdAt: string;
}

export interface PurchaseItem {
  id: string;
  purchaseId: string;
  productId: string;
  quantity: number; // millie-units
  unitCostCents: number; // actual buying price
  totalCents: number;
}

export interface Return {
  id: string;
  returnNumber: string;
  returnType: ReturnType;
  referenceId: string | null;
  customerId: string | null;
  supplierId: string | null;
  totalAmountCents: number;
  reason: string;
  adminUserId: string;
  createdAt: string;
}

export interface ReturnItem {
  id: string;
  returnId: string;
  productId: string;
  quantity: number; // millie-units
  unitPriceCents: number;
  totalCents: number;
}

export interface Payment {
  id: string;
  paymentType: PaymentType;
  relatedEntityType: RelatedEntityType;
  relatedEntityId: string;
  amountCents: number;
  paymentMethod: PaymentMethod;
  userId: string;
  notes: string | null;
  createdAt: string;
}

export interface Expense {
  id: string;
  expenseName: string;
  amountCents: number;
  category: ExpenseCategory;
  expenseDate: string;
  notes: string | null;
  userId: string;
  createdAt: string;
}

export interface AuditLog {
  id: string;
  userId: string;
  action: string;
  entityType: string;
  entityId: string;
  details: string | null;
  createdAt: string;
}

export interface SystemMetadata {
  id: number;
  key: string;
  value: string;
  updatedAt: string;
}

export interface SchemaMigration {
  id: number;
  version: string;
  appliedAt: string;
  checksum: string;
}


// --- Structured Command Contracts (BUILD 03) ---

export interface SaleItemCommandInput {
  productId: string;
  quantity: number; // millie-units (scale 1000)
  unitPriceCents?: number; // optional explicit price; defaults to product selling price
}

export interface ConfirmSaleCommand {
  saleId: string;
  saleNumber: string;
  customerId?: string | null;
  items: SaleItemCommandInput[];
  paidAmountCents: number;
  paymentMethod?: PaymentMethod | null;
  userId: string;
  saleDate: string;
}

export interface PurchaseItemCommandInput {
  productId: string;
  quantity: number; // millie-units (scale 1000)
  unitCostCents: number; // required actual buying cost
}

export interface ConfirmPurchaseCommand {
  purchaseId: string;
  purchaseNumber: string;
  supplierId: string;
  items: PurchaseItemCommandInput[];
  paidAmountCents: number;
  paymentMethod?: PaymentMethod | null;
  userId: string;
  purchaseDate: string;
}

export interface RecordCustomerPaymentCommand {
  paymentId: string;
  customerId: string;
  amountCents: number;
  paymentMethod: PaymentMethod;
  userId: string;
  notes?: string | null;
}

export interface RecordSupplierPaymentCommand {
  paymentId: string;
  supplierId: string;
  amountCents: number;
  paymentMethod: PaymentMethod;
  userId: string;
  notes?: string | null;
}

export interface ReturnItemCommandInput {
  productId: string;
  quantity: number; // millie-units (scale 1000)
  unitPriceCents: number;
}

export interface ProcessCustomerReturnCommand {
  returnId: string;
  returnNumber: string;
  referenceSaleId?: string | null;
  customerId: string;
  items: ReturnItemCommandInput[];
  reason: string;
  adminUserId: string;
}

export interface ProcessSupplierReturnCommand {
  returnId: string;
  returnNumber: string;
  referencePurchaseId?: string | null;
  supplierId: string;
  items: ReturnItemCommandInput[];
  reason: string;
  adminUserId: string;
}

export interface RecordStockCorrectionCommand {
  correctionId: string;
  productId: string;
  quantityChange: number; // signed delta millie-units
  reason: CorrectionReason;
  note: string;
  adminUserId: string;
}

export interface ConvertOrderToSaleCommand {
  orderId: string;
  saleId: string;
  saleNumber: string;
  paidAmountCents: number;
  paymentMethod?: PaymentMethod | null;
  userId: string;
  saleDate: string;
}

export interface RecordExpenseCommand {
  expenseId: string;
  expenseName: string;
  amountCents: number;
  category: ExpenseCategory;
  paymentMethod: PaymentMethod;
  notes?: string | null;
  userId: string;
  expenseDate: string;
}

