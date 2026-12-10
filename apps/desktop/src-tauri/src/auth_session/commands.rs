use serde::{Deserialize, Serialize};

use crate::commands::AuthSession;
use crate::db::DatabaseManager;
use super::models::{AuthenticatedIdentityContext, OtpRequestResult};
use super::service::AuthSessionService;

// ==============================================================================================
// INPUT DTOs (Matched with TypeScript contracts in @merchant-os/shared)
// ==============================================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OtpRequestInput {
    pub mobile_number: String,
    pub device_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyOtpInput {
    pub mobile_number: String,
    pub otp: String,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidateSessionInput {
    pub session_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevokeSessionInput {
    pub session_id: String,
}

// ==============================================================================================
// INNER LOGIC FUNCTIONS (Testable with &DatabaseManager and &AuthSession)
// ==============================================================================================

pub fn auth_request_otp_with_service_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    service: &AuthSessionService,
    input: OtpRequestInput,
) -> Result<OtpRequestResult, String> {
    let actor_id = session.get_identity().ok().map(|i| i.user_id().to_string());
    db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let res = service.request_otp(
            conn,
            &input.mobile_number,
            actor_id.as_deref(),
            input.device_id.as_deref(),
        )?;
        Ok(res)
    })
    .map_err(|e| e.to_string())
}

pub fn auth_request_otp_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    input: OtpRequestInput,
) -> Result<OtpRequestResult, String> {
    let service = AuthSessionService::new();
    auth_request_otp_with_service_inner(db, session, &service, input)
}

pub fn auth_verify_otp_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    input: VerifyOtpInput,
) -> Result<AuthenticatedIdentityContext, String> {
    auth_verify_otp_with_keystore_inner(db, session, None, input)
}

pub fn auth_verify_otp_with_service_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    service: &AuthSessionService,
    input: VerifyOtpInput,
) -> Result<AuthenticatedIdentityContext, String> {
    let actor_id = session.get_identity().ok().map(|i| i.user_id().to_string());
    let context = db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let ctx = service.verify_otp(
            conn,
            &input.mobile_number,
            &input.otp,
            &input.device_id,
            actor_id.as_deref(),
        )?;
        Ok(ctx)
    })
    .map_err(|e| e.to_string())?;

    // Bridge with existing V1 AuthSession in memory if resolvable
    if let Some(ref v1_id) = context.v1_identity {
        session.set_identity(Some(v1_id.clone()));
    }

    Ok(context)
}

pub fn auth_verify_otp_with_keystore_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    keystore: Option<std::sync::Arc<crate::keystore::DeviceKeystore>>,
    input: VerifyOtpInput,
) -> Result<AuthenticatedIdentityContext, String> {
    let service = match keystore {
        Some(ks) => AuthSessionService::with_keystore(ks),
        None => AuthSessionService::new(),
    };
    auth_verify_otp_with_service_inner(db, session, &service, input)
}

pub fn auth_validate_session_with_service_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    service: &AuthSessionService,
    input: ValidateSessionInput,
) -> Result<AuthenticatedIdentityContext, String> {
    let context = db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let ctx = service.validate_session(conn, &input.session_token)?;
        Ok(ctx)
    })
    .map_err(|e| e.to_string())?;

    if let Some(ref v1_id) = context.v1_identity {
        session.set_identity(Some(v1_id.clone()));
    }

    Ok(context)
}

pub fn auth_validate_session_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    input: ValidateSessionInput,
) -> Result<AuthenticatedIdentityContext, String> {
    let service = AuthSessionService::new();
    auth_validate_session_with_service_inner(db, session, &service, input)
}

pub fn auth_revoke_session_with_service_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    service: &AuthSessionService,
    input: RevokeSessionInput,
) -> Result<(), String> {
    let actor_id = session.get_identity().ok().map(|i| i.user_id().to_string());
    db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        service.revoke_session(conn, &input.session_id, actor_id.as_deref())?;
        Ok(())
    })
    .map_err(|e| e.to_string())?;

    // Invalidate in-memory V1 identity
    session.set_identity(None);

    Ok(())
}

pub fn auth_revoke_session_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    input: RevokeSessionInput,
) -> Result<(), String> {
    let service = AuthSessionService::new();
    auth_revoke_session_with_service_inner(db, session, &service, input)
}

pub fn auth_get_session_context_with_service_inner(
    db: &DatabaseManager,
    _session: &AuthSession,
    service: &AuthSessionService,
    session_token: &str,
) -> Result<AuthenticatedIdentityContext, String> {
    db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let ctx = service.validate_session(conn, session_token)?;
        Ok(ctx)
    })
    .map_err(|e| e.to_string())
}

pub fn auth_get_session_context_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    session_token: &str,
) -> Result<AuthenticatedIdentityContext, String> {
    let service = AuthSessionService::new();
    auth_get_session_context_with_service_inner(db, session, &service, session_token)
}

// ==============================================================================================
// TAURI COMMAND ENDPOINTS
// ==============================================================================================

#[tauri::command]
pub fn auth_request_otp(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    auth_service: tauri::State<AuthSessionService>,
    input: OtpRequestInput,
) -> Result<OtpRequestResult, String> {
    auth_request_otp_with_service_inner(&db, &session, &auth_service, input)
}

#[tauri::command]
pub fn auth_verify_otp(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    auth_service: tauri::State<AuthSessionService>,
    input: VerifyOtpInput,
) -> Result<AuthenticatedIdentityContext, String> {
    auth_verify_otp_with_service_inner(&db, &session, &auth_service, input)
}

#[tauri::command]
pub fn auth_validate_session(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    auth_service: tauri::State<AuthSessionService>,
    input: ValidateSessionInput,
) -> Result<AuthenticatedIdentityContext, String> {
    auth_validate_session_with_service_inner(&db, &session, &auth_service, input)
}

#[tauri::command]
pub fn auth_revoke_session(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    auth_service: tauri::State<AuthSessionService>,
    input: RevokeSessionInput,
) -> Result<(), String> {
    auth_revoke_session_with_service_inner(&db, &session, &auth_service, input)
}

#[tauri::command]
pub fn auth_get_session_context(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    auth_service: tauri::State<AuthSessionService>,
    session_token: String,
) -> Result<AuthenticatedIdentityContext, String> {
    auth_get_session_context_with_service_inner(&db, &session, &auth_service, &session_token)
}
