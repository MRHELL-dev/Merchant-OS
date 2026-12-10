/**
 * Merchant OS - AI Assistant, Voice Intelligence, & Demand Recommendations
 */

// ==============================================================================================
// BUILD 13: AI & VOICE INTELLIGENCE LAYER CONTRACTS
// ==============================================================================================

export type AIIntentType =
  | "CHECK_STOCK"
  | "CREATE_SALE"
  | "CREATE_PURCHASE"
  | "CREATE_CUSTOMER_ORDER"
  | "CHECK_CUSTOMER_CREDIT"
  | "RECORD_CUSTOMER_PAYMENT"
  | "CHECK_SUPPLIER_BALANCE"
  | "CHECK_SALES"
  | "CHECK_DEMAND"
  | "CHECK_LOW_STOCK"
  | "PREPARE_REORDER"
  | "TRANSLATE"
  | "GENERAL_QUERY";

export type AIResponseMode =
  | "INFORMATIONAL"
  | "RECOMMENDATION"
  | "PREPARED_ACTION"
  | "AMBIGUOUS"
  | "ERROR";

export interface SaleIntentItem {
  productReference: string;
  productId?: string | null;
  productName?: string | null;
  quantityDisplay: string;
  quantityMillie: number;
  unitPriceCents?: number | null;
}

export interface PurchaseIntentItem {
  productReference: string;
  productId?: string | null;
  productName?: string | null;
  quantityDisplay: string;
  quantityMillie: number;
  unitCostCents?: number | null;
}

export interface OrderIntentItem {
  productReference: string;
  productId?: string | null;
  productName?: string | null;
  quantityDisplay: string;
  quantityMillie: number;
}

export interface CreateSaleIntent {
  intentType: "CREATE_SALE";
  items: SaleIntentItem[];
  customerReference?: string | null;
  customerId?: string | null;
  paymentMethod: "CASH" | "UPI" | "CARD" | "CREDIT";
  settlementMode: "PAID" | "CREDIT";
}

export interface CreatePurchaseIntent {
  intentType: "CREATE_PURCHASE";
  items: PurchaseIntentItem[];
  supplierReference: string;
  supplierId?: string | null;
  paymentMethod: "CASH" | "UPI" | "BANK_TRANSFER" | "CREDIT";
}

export interface CreateCustomerOrderIntent {
  intentType: "CREATE_CUSTOMER_ORDER";
  items: OrderIntentItem[];
  customerReference?: string | null;
  customerId?: string | null;
  notes?: string | null;
}

export interface CheckStockIntent {
  intentType: "CHECK_STOCK";
  productReference: string;
  productId?: string | null;
}

export interface CheckCustomerCreditIntent {
  intentType: "CHECK_CUSTOMER_CREDIT";
  customerReference: string;
  customerId?: string | null;
}

export interface RecordCustomerPaymentIntent {
  intentType: "RECORD_CUSTOMER_PAYMENT";
  customerReference: string;
  customerId?: string | null;
  amountCents: number;
  paymentMethod: "CASH" | "UPI" | "CARD" | "BANK_TRANSFER";
}

export interface CheckSupplierBalanceIntent {
  intentType: "CHECK_SUPPLIER_BALANCE";
  supplierReference: string;
  supplierId?: string | null;
}

export interface CheckSalesIntent {
  intentType: "CHECK_SALES";
  period?: "TODAY" | "THIS_WEEK" | "THIS_MONTH" | null;
}

export interface CheckDemandIntent {
  intentType: "CHECK_DEMAND";
  categoryReference?: string | null;
}

export interface CheckLowStockIntent {
  intentType: "CHECK_LOW_STOCK";
}

export interface PrepareReorderIntent {
  intentType: "PREPARE_REORDER";
  productReference?: string | null;
  productId?: string | null;
}

export interface TranslateIntent {
  intentType: "TRANSLATE";
  text: string;
  targetLanguage: string;
}

export interface GeneralQueryIntent {
  intentType: "GENERAL_QUERY";
  query: string;
}

export type StructuredIntent =
  | CreateSaleIntent
  | CreatePurchaseIntent
  | CreateCustomerOrderIntent
  | CheckStockIntent
  | CheckCustomerCreditIntent
  | RecordCustomerPaymentIntent
  | CheckSupplierBalanceIntent
  | CheckSalesIntent
  | CheckDemandIntent
  | CheckLowStockIntent
  | PrepareReorderIntent
  | TranslateIntent
  | GeneralQueryIntent;

export interface DemandRecommendationDto {
  productId: string;
  productName: string;
  unit: string;
  currentStockMillie: number;
  minStockLevelMillie: number;
  recentSalesMillie: number;
  estimatedDaysToStockout: number | null;
  recommendedReorderMillie: number;
  suggestedSupplierId: string | null;
  suggestedSupplierName: string | null;
  reason: string;
  confidence: number; // 0.0 to 1.0
}

export interface AIResponseDto {
  mode: AIResponseMode;
  intentType: AIIntentType;
  explanation: string;
  preparedAction: StructuredIntent | null;
  recommendations: DemandRecommendationDto[];
  ambiguityOptions: string[];
  offlineMode: boolean;
  providerName: string;
}

export interface AIQueryInput {
  query: string;
  language?: string | null;
  isVoiceTranscript?: boolean;
}

export interface AIStatusDto {
  providerName: string;
  isAvailable: boolean;
  isOfflineCapable: boolean;
  voiceTranscriberAvailable: boolean;
  supportedLanguages: string[];
}

