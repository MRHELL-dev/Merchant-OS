/**
 * Merchant OS - WhatsApp Ordering Contracts & Interfaces
 */

export interface WhatsAppConfigDto {
  enabled: boolean;
  businessPhone: string;
  displayName: string;
  welcomeMessage: string;
  webhookVerifyToken?: string | null;
  hasAppSecret?: boolean;
}

export interface SaveWhatsAppConfigInput {
  enabled: boolean;
  businessPhone: string;
  displayName?: string | null;
  welcomeMessage?: string | null;
  webhookVerifyToken?: string | null;
  appSecret?: string | null;
}

export interface WhatsAppOrderItemInput {
  productId: string;
  productName?: string | null;
  quantity: number; // millie-units (e.g. 1000 = 1 unit)
}

export interface WhatsAppOrderingLinkRequest {
  customerPhone?: string | null;
  customerName?: string | null;
  items: WhatsAppOrderItemInput[];
  notes?: string | null;
}

export interface WhatsAppOrderingLinkResponse {
  url: string;
  prefilledText: string;
  merchantPhone: string;
  estimatedTotalCents: number;
  validItemsCount: number;
}

export interface ParsedWhatsAppOrderItem {
  productId: string;
  productName: string;
  unit: string;
  unitPriceCents: number;
  quantity: number;
  lineTotalCents: number;
  availableStock: number;
}

export interface WhatsAppOrderParseResult {
  customerPhone?: string | null;
  customerName?: string | null;
  items: ParsedWhatsAppOrderItem[];
  unmatchedLines: string[];
  notes?: string | null;
  estimatedTotalCents: number;
  isIdempotentDuplicate?: boolean;
  existingOrderId?: string | null;
  existingOrderNumber?: string | null;
}

export interface ParseWhatsAppMessageInput {
  messageText: string;
  senderPhone?: string | null;
  senderName?: string | null;
}

export interface CreateOrderFromWhatsAppInput {
  messageText?: string | null;
  whatsappMessageId?: string | null;
  customerPhone: string;
  customerName?: string | null;
  items: WhatsAppOrderItemInput[];
  notes?: string | null;
}

