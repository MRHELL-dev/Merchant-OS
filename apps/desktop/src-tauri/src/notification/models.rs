use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderNotificationItem {
    pub id: String,
    pub merchant_id: Option<String>,
    pub user_id: Option<String>,
    pub title: String,
    pub message: String,
    pub notification_type: String,
    pub entity_type: String,
    pub entity_id: String,
    pub order_number: String,
    pub customer_name: Option<String>,
    pub customer_phone: Option<String>,
    pub order_source: String,
    pub items_summary: String,
    pub total_amount_cents: i64,
    pub status: String,
    pub created_at: String,
    pub read_at: Option<String>,
    pub dismissed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationSummaryResponse {
    pub unread_count: i64,
    pub notifications: Vec<OrderNotificationItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkNotificationReadInput {
    pub notification_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DismissNotificationInput {
    pub notification_id: String,
}

