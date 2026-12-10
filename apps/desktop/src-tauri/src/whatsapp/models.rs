use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatsAppConfigDto {
    pub enabled: bool,
    pub business_phone: String,
    pub display_name: String,
    pub welcome_message: String,
    pub webhook_verify_token: Option<String>,
    pub has_app_secret: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveWhatsAppConfigInput {
    pub enabled: bool,
    pub business_phone: String,
    pub display_name: Option<String>,
    pub welcome_message: Option<String>,
    pub webhook_verify_token: Option<String>,
    pub app_secret: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatsAppOrderItemInput {
    pub product_id: String,
    pub product_name: Option<String>,
    pub quantity: i64, // milli-units (1000 = 1 standard unit)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatsAppOrderingLinkRequest {
    pub customer_phone: Option<String>,
    pub customer_name: Option<String>,
    pub items: Vec<WhatsAppOrderItemInput>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatsAppOrderingLinkResponse {
    pub url: String,
    pub prefilled_text: String,
    pub merchant_phone: String,
    pub estimated_total_cents: i64,
    pub valid_items_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedWhatsAppOrderItem {
    pub product_id: String,
    pub product_name: String,
    pub unit: String,
    pub unit_price_cents: i64,
    pub quantity: i64,
    pub line_total_cents: i64,
    pub available_stock: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatsAppOrderParseResult {
    pub customer_phone: Option<String>,
    pub customer_name: Option<String>,
    pub items: Vec<ParsedWhatsAppOrderItem>,
    pub unmatched_lines: Vec<String>,
    pub notes: Option<String>,
    pub estimated_total_cents: i64,
    pub is_idempotent_duplicate: bool,
    pub existing_order_id: Option<String>,
    pub existing_order_number: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParseWhatsAppMessageInput {
    pub message_text: String,
    pub sender_phone: Option<String>,
    pub sender_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateOrderFromWhatsAppInput {
    pub message_text: Option<String>,
    pub whatsapp_message_id: Option<String>,
    pub customer_phone: String,
    pub customer_name: Option<String>,
    pub items: Vec<WhatsAppOrderItemInput>,
    pub notes: Option<String>,
}

// ================================================================================================
// META WHATSAPP BUSINESS CLOUD API WEBHOOK PAYLOAD MODELS
// ================================================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaWebhookPayload {
    pub object: Option<String>,
    pub entry: Option<Vec<MetaWebhookEntry>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaWebhookEntry {
    pub id: Option<String>,
    pub changes: Option<Vec<MetaWebhookChange>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaWebhookChange {
    pub field: Option<String>,
    pub value: Option<MetaWebhookValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaWebhookValue {
    pub messaging_product: Option<String>,
    pub metadata: Option<MetaWebhookMetadata>,
    pub contacts: Option<Vec<MetaWebhookContact>>,
    pub messages: Option<Vec<MetaWebhookMessage>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaWebhookMetadata {
    pub display_phone_number: Option<String>,
    pub phone_number_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaWebhookContact {
    pub profile: Option<MetaWebhookProfile>,
    pub wa_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaWebhookProfile {
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaWebhookMessage {
    pub from: Option<String>,
    pub id: Option<String>,
    pub timestamp: Option<String>,
    pub text: Option<MetaWebhookText>,
    #[serde(rename = "type")]
    pub msg_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaWebhookText {
    pub body: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatsAppWebhookResponse {
    pub success: bool,
    pub order_id: Option<String>,
    pub order_number: Option<String>,
    pub acknowledgement: String,
    pub is_duplicate: bool,
}

