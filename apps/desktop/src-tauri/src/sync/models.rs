use serde::{Deserialize, Serialize};

// ================================================================================================
// 1. SYNC ENUMS
// ================================================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SyncOperation {
    Create,
    Update,
    Delete,
}

impl SyncOperation {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Create => "CREATE",
            Self::Update => "UPDATE",
            Self::Delete => "DELETE",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "CREATE" => Some(Self::Create),
            "UPDATE" => Some(Self::Update),
            "DELETE" => Some(Self::Delete),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OutboxStatus {
    Pending,
    InFlight,
    Acknowledged,
    Failed,
}

impl OutboxStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::InFlight => "IN_FLIGHT",
            Self::Acknowledged => "ACKNOWLEDGED",
            Self::Failed => "FAILED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "PENDING" => Some(Self::Pending),
            "IN_FLIGHT" => Some(Self::InFlight),
            "ACKNOWLEDGED" => Some(Self::Acknowledged),
            "FAILED" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConflictResolutionStatus {
    Unresolved,
    ResolvedLocal,
    ResolvedRemote,
    ResolvedMerged,
}

impl ConflictResolutionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Unresolved => "UNRESOLVED",
            Self::ResolvedLocal => "RESOLVED_LOCAL",
            Self::ResolvedRemote => "RESOLVED_REMOTE",
            Self::ResolvedMerged => "RESOLVED_MERGED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "UNRESOLVED" => Some(Self::Unresolved),
            "RESOLVED_LOCAL" => Some(Self::ResolvedLocal),
            "RESOLVED_REMOTE" => Some(Self::ResolvedRemote),
            "RESOLVED_MERGED" => Some(Self::ResolvedMerged),
            _ => None,
        }
    }
}

// ================================================================================================
// 2. CORE SYNC EVENT & OUTBOX MODELS
// ================================================================================================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncEvent {
    pub event_id: String,
    pub merchant_account_id: String,
    pub business_id: String,
    pub device_id: String,
    pub origin_device_id: String,
    pub entity_type: String,
    pub entity_id: String,
    pub operation: SyncOperation,
    pub payload: String,
    pub schema_version: i64,
    pub sequence_number: Option<i64>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OutboxEntry {
    pub id: String,
    pub event_id: String,
    pub merchant_account_id: String,
    pub business_id: String,
    pub device_id: String,
    pub entity_type: String,
    pub entity_id: String,
    pub operation: SyncOperation,
    pub payload: String,
    pub status: OutboxStatus,
    pub retry_count: i64,
    pub last_error: Option<String>,
    pub next_retry_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

// ================================================================================================
// 3. CONFLICT MODEL
// ================================================================================================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncConflictRecord {
    pub id: String,
    pub merchant_account_id: String,
    pub business_id: String,
    pub entity_type: String,
    pub entity_id: String,
    pub local_event_id: Option<String>,
    pub remote_event_id: Option<String>,
    pub detected_at: String,
    pub resolution_status: ConflictResolutionStatus,
    pub local_payload: Option<String>,
    pub remote_payload: Option<String>,
    pub resolution_payload: Option<String>,
    pub resolved_at: Option<String>,
    pub resolved_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RejectedEvent {
    pub event_id: String,
    pub reason: String,
    pub error_code: String,
}

// ================================================================================================
// 4. API REQUEST / RESPONSE DTOs
// ================================================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPushRequest {
    pub events: Vec<SyncEvent>,
    pub device_id: String,
    pub cursor: Option<i64>,
    pub schema_version: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPushResponse {
    pub accepted_events: Vec<String>,
    pub duplicate_events: Vec<String>,
    pub rejected_events: Vec<RejectedEvent>,
    pub conflicts: Vec<SyncConflictRecord>,
    pub next_cursor: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPullRequest {
    pub cursor: i64,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPullResponse {
    pub events: Vec<SyncEvent>,
    pub next_cursor: i64,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncAckRequest {
    pub device_id: String,
    pub cursor: i64,
    pub event_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncAckResponse {
    pub success: bool,
    pub cursor: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatusDto {
    pub merchant_account_id: String,
    pub device_id: String,
    pub last_cloud_sequence: i64,
    pub pending_outbox_count: usize,
    pub failed_outbox_count: usize,
    pub conflict_count: usize,
    pub last_sync_at: Option<String>,
}

// ================================================================================================
// 5. FIRST DOMAIN: CUSTOMER PAYLOAD
// ================================================================================================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CustomerSyncPayload {
    pub id: String,
    pub name: String,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub current_credit_cents: i64,
    pub is_active: bool,
    pub version: i64,
    pub created_at: String,
    pub updated_at: String,
}

// ================================================================================================
// 6. BUILD 06D: WORKER, DEVICE HEALTH & OBSERVABILITY DTOs
// ================================================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WorkerHealthStatus {
    Connected,
    Offline,
    Syncing,
    Failed,
    AuthRequired,
}

impl WorkerHealthStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Connected => "CONNECTED",
            Self::Offline => "OFFLINE",
            Self::Syncing => "SYNCING",
            Self::Failed => "FAILED",
            Self::AuthRequired => "AUTH_REQUIRED",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncWorkerStatusDto {
    pub status: WorkerHealthStatus,
    pub is_online: bool,
    pub is_running: bool,
    pub last_run_at: Option<String>,
    pub last_success_at: Option<String>,
    pub last_error: Option<String>,
    pub pending_count: usize,
    pub failed_count: usize,
    pub conflict_count: usize,
    pub current_cursor: i64,
    pub cloud_sequence: i64,
    pub stop_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceSyncStatusDto {
    pub device_id: String,
    pub device_name: String,
    pub device_type: String,
    pub last_seen_at: Option<String>,
    pub last_sync_at: Option<String>,
    pub sync_health: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictDetailDto {
    pub conflict_id: String,
    pub entity_type: String,
    pub entity_id: String,
    pub customer_name: String,
    pub local_change: String,
    pub cloud_change: String,
    pub local_payload: Option<CustomerSyncPayload>,
    pub remote_payload: Option<CustomerSyncPayload>,
    pub detected_at: String,
    pub resolution_status: ConflictResolutionStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MerchantSyncObservabilityDto {
    pub merchant_account_id: String,
    pub merchant_name: Option<String>,
    pub last_sync_at: Option<String>,
    pub device_count: usize,
    pub pending_events: usize,
    pub failed_events: usize,
    pub conflict_count: usize,
    pub last_cloud_sequence: i64,
}
