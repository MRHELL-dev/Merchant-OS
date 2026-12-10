use crate::cloud::models::*;
use serde::{Deserialize, Serialize};

// ================================================================================================
// 1. PLATFORM ADMIN ENUMS
// ================================================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PlatformAdminRole {
    PlatformAdmin,
    PlatformSupport,
}

impl PlatformAdminRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PlatformAdmin => "PLATFORM_ADMIN",
            Self::PlatformSupport => "PLATFORM_SUPPORT",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "PLATFORM_ADMIN" => Some(Self::PlatformAdmin),
            "PLATFORM_SUPPORT" => Some(Self::PlatformSupport),
            _ => None,
        }
    }

    pub fn can_modify_account_status(&self) -> bool {
        matches!(self, Self::PlatformAdmin)
    }

    pub fn can_provision_merchants(&self) -> bool {
        matches!(self, Self::PlatformAdmin)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PlatformAdminStatus {
    Active,
    Suspended,
}

impl PlatformAdminStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Active => "ACTIVE",
            Self::Suspended => "SUSPENDED",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_uppercase().as_str() {
            "ACTIVE" => Some(Self::Active),
            "SUSPENDED" => Some(Self::Suspended),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PlatformAdminSessionStatus {
    Active,
    Expired,
    Revoked,
}

impl PlatformAdminSessionStatus {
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

// ================================================================================================
// 2. CORE ENTITIES
// ================================================================================================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlatformAdmin {
    pub id: String,
    pub username: String,
    #[serde(skip_serializing, default)]
    pub password_hash: String,
    pub full_name: String,
    pub role: PlatformAdminRole,
    pub status: PlatformAdminStatus,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlatformAdminSession {
    pub id: String,
    pub admin_id: String,
    #[serde(skip_serializing, default)]
    pub session_token_hash: String,
    pub role: PlatformAdminRole,
    pub status: PlatformAdminSessionStatus,
    pub expires_at: String,
    pub revoked_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlatformAdminPublicSessionDto {
    pub id: String,
    pub admin_id: String,
    pub role: PlatformAdminRole,
    pub status: PlatformAdminSessionStatus,
    pub expires_at: String,
    pub revoked_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<&PlatformAdminSession> for PlatformAdminPublicSessionDto {
    fn from(session: &PlatformAdminSession) -> Self {
        Self {
            id: session.id.clone(),
            admin_id: session.admin_id.clone(),
            role: session.role,
            status: session.status,
            expires_at: session.expires_at.clone(),
            revoked_at: session.revoked_at.clone(),
            created_at: session.created_at.clone(),
            updated_at: session.updated_at.clone(),
        }
    }
}

impl From<PlatformAdminSession> for PlatformAdminPublicSessionDto {
    fn from(session: PlatformAdminSession) -> Self {
        Self {
            id: session.id,
            admin_id: session.admin_id,
            role: session.role,
            status: session.status,
            expires_at: session.expires_at,
            revoked_at: session.revoked_at,
            created_at: session.created_at,
            updated_at: session.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformAdminSessionContext {
    pub admin: PlatformAdmin,
    pub session: PlatformAdminSession,
}

/// Public HTTP session validation DTO: structurally omits raw tokens and session_token_hash.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpAdminSessionContext {
    pub admin: PlatformAdmin,
    pub session: PlatformAdminPublicSessionDto,
}

impl From<&PlatformAdminSessionContext> for HttpAdminSessionContext {
    fn from(ctx: &PlatformAdminSessionContext) -> Self {
        Self {
            admin: ctx.admin.clone(),
            session: PlatformAdminPublicSessionDto::from(&ctx.session),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlatformAdminRecoveryCode {
    pub id: String,
    pub admin_id: String,
    #[serde(skip_serializing, default)]
    pub code_hash: String,
    pub is_used: bool,
    pub used_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapPlatformAdminOutcome {
    pub admin: PlatformAdmin,
    pub recovery_codes: Vec<String>,
}

// ================================================================================================
// 3. DTOs & INPUT / OUTPUT MODELS
// ================================================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapPlatformAdminInput {
    pub username: String,
    pub password: String,
    pub full_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlatformShopInfoDto {
    pub id: String,
    pub merchant_account_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformAdminLoginInput {
    pub username: String,
    pub password: String,
}

/// Stage-A password verification response: returns ONLY a restricted, short-lived,
/// single-use pre-authentication challenge token and server-determined MFA methods.
/// NEVER contains a full administrator session or session token.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformAdminPreAuthResponse {
    pub auth_status: String, // "MFA_REQUIRED"
    pub preauth_token: String,
    pub expires_in_seconds: u64,
    pub allowed_methods: Vec<String>, // subset of ["webauthn", "totp"]
}

/// Internal / Tauri IPC login response for the desktop Control Center.
/// HTTP endpoints MUST serialize `HttpAdminLoginResponse` instead so the raw token
/// is delivered exclusively via the HttpOnly `Set-Cookie` response header.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformAdminLoginResponse {
    pub token: String,
    pub admin: PlatformAdmin,
    pub session: PlatformAdminSession,
}

/// Public HTTP login response DTO: omits the raw session token (sent only via HttpOnly
/// `Set-Cookie` header) and omits `session_token_hash`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpAdminLoginResponse {
    pub admin: PlatformAdmin,
    pub session: PlatformAdminPublicSessionDto,
}

impl From<PlatformAdminLoginResponse> for HttpAdminLoginResponse {
    fn from(res: PlatformAdminLoginResponse) -> Self {
        Self {
            admin: res.admin,
            session: PlatformAdminPublicSessionDto::from(res.session),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlCenterDashboardDto {
    pub total_merchant_accounts: usize,
    pub active_merchant_accounts: usize,
    pub suspended_merchant_accounts: usize,
    pub total_businesses: usize,
    pub total_users: usize,
    pub active_devices: usize,
    pub revoked_devices: usize,
    pub active_subscriptions: usize,
    pub expired_subscriptions: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MerchantDirectoryItemDto {
    pub merchant_account_id: String,
    pub business_name: String,
    pub account_status: CloudMerchantAccountStatus,
    pub subscription_plan: String,
    pub subscription_status: String,
    pub users_count: usize,
    pub devices_count: usize,
    pub last_activity: Option<String>,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mobile_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shop_address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscription_started_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscription_expires_at: Option<String>,
    #[serde(default)]
    pub is_trial: bool,
    #[serde(default)]
    pub is_legacy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MerchantDirectoryQueryInput {
    pub search: Option<String>,
    pub status: Option<CloudMerchantAccountStatus>,
    pub subscription_status: Option<String>,
    pub sort_by: Option<String>,
    pub sort_order: Option<String>,
    pub page: Option<usize>,
    pub page_size: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MerchantDirectoryResponse {
    pub items: Vec<MerchantDirectoryItemDto>,
    pub total_count: usize,
    pub page: usize,
    pub page_size: usize,
    pub total_pages: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MerchantDetailDto {
    pub account: CloudMerchantAccount,
    pub businesses: Vec<CloudBusiness>,
    pub users: Vec<CloudBusinessUser>,
    pub devices: Vec<CloudDevice>,
    pub subscription: Option<CloudSubscription>,
    pub recent_activity: Vec<CloudAuditLog>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shop_info: Option<PlatformShopInfoDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateMerchantAccountStatusInput {
    pub status: String, // 'ACTIVE' | 'SUSPENDED'
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ControlCenterAuditQueryInput {
    pub merchant_account_id: Option<String>,
    pub action: Option<String>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlCenterAuditResponse {
    pub logs: Vec<CloudAuditLog>,
    pub total_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvisionMerchantAccountInput {
    pub merchant_name: String,
    pub business_name: Option<String>,
    pub merchant_account_id: Option<String>,
    pub business_id: Option<String>,
    pub owner_user_id: Option<String>,
    #[serde(default)]
    pub owner_password: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProvisionMerchantAccountResponse {
    pub merchant_account: CloudMerchantAccount,
    pub business: CloudBusiness,
    pub owner: CloudBusinessUser,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bootstrap_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bootstrap_challenge: Option<CloudBootstrapChallenge>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueBootstrapChallengeInput {
    pub duration_seconds: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IssueBootstrapChallengeResponse {
    pub challenge: CloudBootstrapChallenge,
    pub bootstrap_token: String,
}

// ================================================================================================
// 4. WEBAUTHN & TOTP ENTITIES & DTOs (PHASE B)
// ================================================================================================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlatformAdminPasskey {
    pub id: String,
    pub admin_id: String,
    pub credential_id: String,
    pub public_key: String,
    pub algorithm: String,
    pub sign_count: u32,
    pub device_name: String,
    pub created_at: String,
    pub last_used_at: Option<String>,
    #[serde(default)]
    pub is_revoked: bool,
    pub revoked_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlatformAdminTotp {
    pub id: String,
    pub admin_id: String,
    #[serde(skip_serializing, default)]
    pub secret_encrypted: String,
    pub algorithm: String,
    pub digits: u32,
    pub period: u32,
    pub is_confirmed: bool,
    pub last_used_timestep: u64,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub is_revoked: bool,
    pub revoked_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlatformAdminPendingTotp {
    pub id: String,
    pub admin_id: String,
    pub recovery_mfa_token_hash: Option<String>,
    #[serde(skip_serializing, default)]
    pub secret_encrypted: String,
    pub algorithm: String,
    pub digits: u32,
    pub period: u32,
    pub created_at: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlatformAdminAuthChallenge {
    pub id: String,
    pub admin_id: Option<String>,
    #[serde(skip_serializing, default)]
    pub challenge_token: String,
    pub challenge_type: String,
    pub rp_id: String,
    pub origin: String,
    pub expires_at: String,
    pub is_used: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlatformAdminRecoveryMfaChallenge {
    pub id: String,
    pub admin_id: String,
    #[serde(skip_serializing, default)]
    pub challenge_token_hash: String,
    pub expires_at: String,
    pub is_used: bool,
    pub used_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebauthnRelyingParty {
    pub name: String,
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebauthnUser {
    pub id: String,
    pub name: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PubKeyCredParam {
    pub r#type: String,
    pub alg: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebauthnRegisterChallengeResponse {
    pub challenge: String,
    pub rp: WebauthnRelyingParty,
    pub user: WebauthnUser,
    pub pub_key_cred_params: Vec<PubKeyCredParam>,
    pub timeout: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebauthnRegisterVerifyInput {
    pub challenge: String,
    #[serde(default)]
    pub credential_id: String,
    pub client_data_json: String,
    #[serde(default)]
    pub attestation_object: Option<String>,
    #[serde(default)]
    pub public_key: Option<String>,
    #[serde(default = "default_algorithm")]
    pub algorithm: String,
    #[serde(default = "default_device_name")]
    pub device_name: String,
}

fn default_algorithm() -> String {
    "ES256".to_string()
}

fn default_device_name() -> String {
    "Passkey Authenticator".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebauthnAllowCredential {
    pub id: String,
    pub r#type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebauthnLoginChallengeInput {
    #[serde(default)]
    pub preauth_token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebauthnLoginChallengeResponse {
    pub challenge: String,
    pub rp_id: String,
    pub allow_credentials: Vec<WebauthnAllowCredential>,
    pub timeout: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebauthnLoginVerifyInput {
    #[serde(default)]
    pub preauth_token: Option<String>,
    pub challenge: String,
    pub credential_id: String,
    pub client_data_json: String,
    pub authenticator_data: String,
    pub signature: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TotpEnrollResponse {
    pub secret: String,
    pub otpauth_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TotpVerifyInput {
    pub code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TotpLoginInput {
    pub username: Option<String>,
    pub password: Option<String>,
    pub preauth_token: Option<String>,
    pub code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryVerifyInput {
    pub username: String,
    pub recovery_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryVerifyResponse {
    pub recovery_token: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryCompleteInput {
    pub recovery_token: Option<String>,
    pub new_password: String,
}

/// Restricted recovery state returned after password reset via recovery code.
/// NEVER issues a full administrator session; requires MFA re-enrollment and confirmation first.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryCompleteResponse {
    pub auth_status: String, // "MFA_ENROLLMENT_REQUIRED"
    pub recovery_mfa_token: String,
    pub expires_in_seconds: u64,
    pub allowed_enrollment_methods: Vec<String>, // ["totp", "webauthn"]
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryTotpEnrollInput {
    pub recovery_mfa_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryTotpConfirmInput {
    pub recovery_mfa_token: String,
    pub code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryWebauthnRegisterChallengeInput {
    pub recovery_mfa_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryWebauthnRegisterVerifyInput {
    pub recovery_mfa_token: String,
    pub challenge: String,
    #[serde(default)]
    pub credential_id: String,
    pub client_data_json: String,
    #[serde(default)]
    pub attestation_object: Option<String>,
    #[serde(default)]
    pub public_key: Option<String>,
    #[serde(default = "default_algorithm")]
    pub algorithm: String,
    #[serde(default = "default_device_name")]
    pub device_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformAdminAuthenticatorDto {
    pub id: String,
    pub auth_type: String, // "passkey" | "totp"
    pub name: String,
    pub algorithm: Option<String>,
    pub created_at: String,
    pub last_used_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformAdminAuthenticatorsResponse {
    pub passkeys: Vec<PlatformAdminAuthenticatorDto>,
    pub totp_enabled: bool,
    pub totp_confirmed: bool,
    pub totp_updated_at: Option<String>,
    pub remaining_recovery_codes: usize,
}
