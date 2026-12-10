use serde::{Deserialize, Serialize};

// ================================================================================================
// 1. CLOUD ENUMS
// ================================================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CloudMerchantAccountStatus {
    Active,
    Suspended,
    Closed,
}

impl CloudMerchantAccountStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Active => "ACTIVE",
            Self::Suspended => "SUSPENDED",
            Self::Closed => "CLOSED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "ACTIVE" => Some(Self::Active),
            "SUSPENDED" => Some(Self::Suspended),
            "CLOSED" => Some(Self::Closed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CloudBusinessStatus {
    Active,
    Inactive,
}

impl CloudBusinessStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Active => "ACTIVE",
            Self::Inactive => "INACTIVE",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "ACTIVE" => Some(Self::Active),
            "INACTIVE" => Some(Self::Inactive),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CloudUserRole {
    Owner,
    Employee,
}

impl CloudUserRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Owner => "OWNER",
            Self::Employee => "EMPLOYEE",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "OWNER" | "ADMIN" => Some(Self::Owner),
            "EMPLOYEE" => Some(Self::Employee),
            _ => None,
        }
    }

    pub fn is_owner(&self) -> bool {
        matches!(self, Self::Owner)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CloudBusinessUserStatus {
    Active,
    Disabled,
}

impl CloudBusinessUserStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Active => "ACTIVE",
            Self::Disabled => "DISABLED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "ACTIVE" => Some(Self::Active),
            "DISABLED" => Some(Self::Disabled),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CloudDeviceType {
    Desktop,
    Tablet,
    Mobile,
    Terminal,
}

impl CloudDeviceType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Desktop => "DESKTOP",
            Self::Tablet => "TABLET",
            Self::Mobile => "MOBILE",
            Self::Terminal => "TERMINAL",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "DESKTOP" => Some(Self::Desktop),
            "TABLET" => Some(Self::Tablet),
            "MOBILE" => Some(Self::Mobile),
            "TERMINAL" => Some(Self::Terminal),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CloudDeviceStatus {
    Active,
    Revoked,
}

impl CloudDeviceStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Active => "ACTIVE",
            Self::Revoked => "REVOKED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "ACTIVE" => Some(Self::Active),
            "REVOKED" => Some(Self::Revoked),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CloudSessionStatus {
    Active,
    Expired,
    Revoked,
}

impl CloudSessionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Active => "ACTIVE",
            Self::Expired => "EXPIRED",
            Self::Revoked => "REVOKED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "ACTIVE" => Some(Self::Active),
            "EXPIRED" => Some(Self::Expired),
            "REVOKED" => Some(Self::Revoked),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CloudSubscriptionStatus {
    Active,
    Trial,
    Expired,
    Cancelled,
}

impl CloudSubscriptionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Active => "ACTIVE",
            Self::Trial => "TRIAL",
            Self::Expired => "EXPIRED",
            Self::Cancelled => "CANCELLED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "ACTIVE" => Some(Self::Active),
            "TRIAL" => Some(Self::Trial),
            "EXPIRED" => Some(Self::Expired),
            "CANCELLED" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CloudBootstrapChallengeStatus {
    Pending,
    Consumed,
    Expired,
    Revoked,
}

impl CloudBootstrapChallengeStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::Consumed => "CONSUMED",
            Self::Expired => "EXPIRED",
            Self::Revoked => "REVOKED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "PENDING" => Some(Self::Pending),
            "CONSUMED" => Some(Self::Consumed),
            "EXPIRED" => Some(Self::Expired),
            "REVOKED" => Some(Self::Revoked),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CloudPairingChallengeStatus {
    Pending,
    Approved,
    Consumed,
    Expired,
    Revoked,
}

impl CloudPairingChallengeStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::Approved => "APPROVED",
            Self::Consumed => "CONSUMED",
            Self::Expired => "EXPIRED",
            Self::Revoked => "REVOKED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "PENDING" => Some(Self::Pending),
            "APPROVED" => Some(Self::Approved),
            "CONSUMED" => Some(Self::Consumed),
            "EXPIRED" => Some(Self::Expired),
            "REVOKED" => Some(Self::Revoked),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CloudAuthChallengeStatus {
    Pending,
    Consumed,
    Expired,
}

impl CloudAuthChallengeStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::Consumed => "CONSUMED",
            Self::Expired => "EXPIRED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "PENDING" => Some(Self::Pending),
            "CONSUMED" => Some(Self::Consumed),
            "EXPIRED" => Some(Self::Expired),
            _ => None,
        }
    }
}

// ================================================================================================
// 2. CLOUD CORE ENTITIES
// ================================================================================================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CloudMerchantAccount {
    pub id: String,
    pub name: Option<String>,
    pub status: CloudMerchantAccountStatus,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CloudBusiness {
    pub id: String,
    pub merchant_account_id: String,
    pub name: String,
    pub status: CloudBusinessStatus,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CloudBusinessUser {
    pub id: String,
    pub merchant_account_id: String,
    pub business_id: String,
    pub user_id: String,
    pub role: CloudUserRole,
    pub status: CloudBusinessUserStatus,
    pub created_at: String,
    pub updated_at: String,
    #[serde(skip_serializing, default)]
    pub password_hash: Option<String>,
    #[serde(skip_serializing, default)]
    pub failed_auth_attempts: u32,
    #[serde(skip_serializing, default)]
    pub locked_until: Option<String>,
}

impl CloudBusinessUser {
    pub fn is_locked_out(&self, now: &str) -> bool {
        if let Some(until) = &self.locked_until {
            until.as_str() > now
        } else {
            false
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CloudDevice {
    pub id: String,
    pub merchant_account_id: String,
    pub device_type: CloudDeviceType,
    pub device_name: String,
    pub status: CloudDeviceStatus,
    pub last_authenticated_at: Option<String>,
    pub last_seen_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub public_key: Option<String>,
    #[serde(default)]
    pub device_role: Option<CloudUserRole>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CloudSession {
    pub id: String,
    pub session_token_hash: String,
    pub merchant_account_id: String,
    pub business_id: String,
    pub business_user_id: String,
    pub device_id: String,
    pub role: CloudUserRole,
    pub status: CloudSessionStatus,
    pub expires_at: String,
    pub revoked_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CloudSubscription {
    pub id: String,
    pub merchant_account_id: String,
    pub plan_code: String,
    pub status: CloudSubscriptionStatus,
    pub started_at: String,
    pub expires_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CloudAuditLog {
    pub id: String,
    pub merchant_account_id: String,
    pub actor_user_id: Option<String>,
    pub device_id: Option<String>,
    pub action: String,
    pub entity_type: String,
    pub entity_id: Option<String>,
    pub details: Option<String>,
    pub ip_address: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CloudBootstrapChallenge {
    pub id: String,
    pub merchant_account_id: String,
    pub business_id: String,
    pub owner_user_id: String,
    pub token_hash: String,
    pub salt: String,
    pub status: CloudBootstrapChallengeStatus,
    pub expires_at: String,
    pub consumed_at: Option<String>,
    pub consumed_device_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CloudPairingChallenge {
    pub id: String,
    pub merchant_account_id: String,
    pub pairing_pin_hash: String,
    pub pairing_token_hash: String,
    pub salt: String,
    pub target_device_name: String,
    pub target_device_type: CloudDeviceType,
    pub status: CloudPairingChallengeStatus,
    pub attempts: u32,
    pub max_attempts: u32,
    pub expires_at: String,
    pub approved_by_user_id: Option<String>,
    pub approved_at: Option<String>,
    pub consumed_device_id: Option<String>,
    pub consumed_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CloudAuthChallenge {
    pub id: String,
    pub challenge: String,
    pub merchant_account_id: String,
    pub device_id: String,
    pub user_id: String,
    pub status: CloudAuthChallengeStatus,
    pub expires_at: String,
    pub consumed_at: Option<String>,
    pub created_at: String,
}

// ================================================================================================
// 3. SESSION CONTEXT & RESOLVED IDENTITY
// ================================================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSessionContext {
    pub session: CloudSession,
    pub merchant_account: CloudMerchantAccount,
    pub business: CloudBusiness,
    pub business_user: CloudBusinessUser,
    pub device: CloudDevice,
}

// ================================================================================================
// 4. API REQUEST / RESPONSE MODELS
// ================================================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCloudSessionInput {
    pub merchant_account_id: String,
    pub business_id: String,
    pub user_id: String,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSessionAuthResponse {
    pub token: String,
    pub session: CloudSession,
    pub user: CloudBusinessUser,
    pub device: CloudDevice,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudLogoutInput {
    pub token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudLogoutResponse {
    pub success: bool,
    pub revoked_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudMeResponse {
    pub merchant_account: CloudMerchantAccount,
    pub business: CloudBusiness,
    pub business_user: CloudBusinessUser,
    pub device: CloudDevice,
    pub role: CloudUserRole,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudAccountOverviewDto {
    pub merchant_account: CloudMerchantAccount,
    pub businesses_count: usize,
    pub devices_count: usize,
    pub users_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudBusinessesResponse {
    pub businesses: Vec<CloudBusiness>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudUsersResponse {
    pub users: Vec<CloudBusinessUser>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudDevicesResponse {
    pub devices: Vec<CloudDevice>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSubscriptionResponse {
    pub subscription: Option<CloudSubscription>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudApiRequest {
    pub method: String,
    pub path: String,
    pub token: Option<String>,
    pub body: Option<serde_json::Value>,
    #[serde(default)]
    pub client_ip: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudApiResponse {
    pub status_code: u16,
    pub data: Option<serde_json::Value>,
    pub error: Option<String>,
    pub error_code: Option<String>,
    #[serde(skip_serializing, default)]
    pub set_cookie: Option<String>,
    #[serde(skip_serializing, default)]
    pub set_cookies: Vec<String>,
}

impl CloudApiResponse {
    pub fn ok<T: Serialize>(data: T) -> Self {
        Self {
            status_code: 200,
            data: Some(serde_json::to_value(data).unwrap_or(serde_json::Value::Null)),
            error: None,
            error_code: None,
            set_cookie: None,
            set_cookies: Vec::new(),
        }
    }

    pub fn ok_with_cookie<T: Serialize>(data: T, set_cookie: &str) -> Self {
        Self {
            status_code: 200,
            data: Some(serde_json::to_value(data).unwrap_or(serde_json::Value::Null)),
            error: None,
            error_code: None,
            set_cookie: Some(set_cookie.to_string()),
            set_cookies: Vec::new(),
        }
    }

    pub fn ok_with_cookies<T: Serialize>(data: T, cookies: Vec<String>) -> Self {
        let mut iter = cookies.into_iter().filter(|c| !c.trim().is_empty());
        let first = iter.next();
        let rest: Vec<String> = iter.collect();
        Self {
            status_code: 200,
            data: Some(serde_json::to_value(data).unwrap_or(serde_json::Value::Null)),
            error: None,
            error_code: None,
            set_cookie: first,
            set_cookies: rest,
        }
    }

    pub fn with_cookie(mut self, set_cookie: String) -> Self {
        if !set_cookie.trim().is_empty() {
            if self.set_cookie.is_none() {
                self.set_cookie = Some(set_cookie);
            } else {
                self.set_cookies.push(set_cookie);
            }
        }
        self
    }

    pub fn all_set_cookies(&self) -> Vec<&str> {
        let mut cookies = Vec::new();
        if let Some(ref c) = self.set_cookie {
            if !c.trim().is_empty() {
                cookies.push(c.as_str());
            }
        }
        for c in &self.set_cookies {
            if !c.trim().is_empty() {
                cookies.push(c.as_str());
            }
        }
        cookies
    }

    pub fn err(code: u16, err_code: &str, message: &str) -> Self {
        Self {
            status_code: code,
            data: None,
            error: Some(message.to_string()),
            error_code: Some(err_code.to_string()),
            set_cookie: None,
            set_cookies: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimBootstrapInput {
    pub token: String,
    pub merchant_account_id: Option<String>,
    pub device_name: String,
    pub device_type: CloudDeviceType,
    pub public_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClaimBootstrapResponse {
    pub device: CloudDevice,
    pub merchant_account: CloudMerchantAccount,
    pub business: CloudBusiness,
    pub owner_user_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudPairingRequestInput {
    pub merchant_account_id: String,
    pub device_name: String,
    #[serde(default)]
    pub device_type: Option<CloudDeviceType>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CloudPairingRequestResponse {
    pub pairing_challenge_id: String,
    pub pairing_pin: String,
    pub pairing_token: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudPairingApproveInput {
    pub pairing_challenge_id: String,
    pub pairing_pin: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CloudPairingApproveResponse {
    pub success: bool,
    pub pairing_challenge_id: String,
    pub status: CloudPairingChallengeStatus,
    pub approved_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudPairingClaimInput {
    pub pairing_challenge_id: String,
    pub pairing_token: String,
    pub public_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CloudPairingClaimResponse {
    pub device: CloudDevice,
    pub merchant_account: CloudMerchantAccount,
    pub business: CloudBusiness,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudAuthChallengeRequestInput {
    pub merchant_account_id: String,
    pub device_id: String,
    pub user_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CloudAuthChallengeResponse {
    pub challenge: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudVerifyChallengeInput {
    pub merchant_account_id: String,
    pub device_id: String,
    pub challenge: String,
    pub timestamp: String,
    pub signature: String,
    pub user_id: String,
    #[serde(default)]
    pub password: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnrollUserCredentialInput {
    pub user_id: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EnrollUserCredentialResponse {
    pub success: bool,
    pub user_id: String,
    pub enrolled_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeUserPasswordInput {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChangeUserPasswordResponse {
    pub success: bool,
    pub user_id: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudRevokeDeviceInput {
    pub device_id: String,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CloudRevokeDeviceResponse {
    pub success: bool,
    pub device_id: String,
    pub revoked_at: String,
}
