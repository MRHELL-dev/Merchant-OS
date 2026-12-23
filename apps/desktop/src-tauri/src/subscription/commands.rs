use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::auth_session::service::AuthSessionService;
use crate::commands::AuthSession;
use crate::db::DatabaseManager;

use super::error::SubscriptionError;
use super::models::{
    AccessEvaluationResult, SubscriptionDto, SubscriptionOverviewDto, SubscriptionPlanDto,
};
use super::service::SubscriptionService;

// ================================================================================================
// IPC INPUT DTOs
// ================================================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateSubscriptionPlanInput {
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    #[serde(alias = "is_active")]
    pub is_active: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateSubscriptionInput {
    #[serde(alias = "session_token")]
    pub session_token: String,
    #[serde(alias = "merchant_account_id")]
    pub merchant_account_id: Option<String>,
    #[serde(alias = "plan_code_or_id")]
    pub plan_code_or_id: String,
    #[serde(alias = "duration_days")]
    pub duration_days: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivateSubscriptionInput {
    #[serde(alias = "session_token")]
    pub session_token: String,
    #[serde(alias = "merchant_account_id")]
    pub merchant_account_id: Option<String>,
    #[serde(alias = "plan_code_or_id")]
    pub plan_code_or_id: String,
    #[serde(alias = "duration_days")]
    pub duration_days: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartTrialInput {
    #[serde(alias = "session_token")]
    pub session_token: String,
    #[serde(alias = "merchant_account_id")]
    pub merchant_account_id: Option<String>,
    #[serde(alias = "duration_days")]
    pub duration_days: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelSubscriptionInput {
    #[serde(alias = "session_token")]
    pub session_token: String,
    #[serde(alias = "merchant_account_id")]
    pub merchant_account_id: Option<String>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvaluateAccessInput {
    #[serde(alias = "session_token")]
    pub session_token: String,
    #[serde(alias = "device_id")]
    pub device_id: Option<String>,
}

// ================================================================================================
// AUTHENTICATION & ROLE ENFORCEMENT HELPER
// ================================================================================================

pub fn require_owner_or_admin_session(
    conn: &Connection,
    auth_service: &AuthSessionService,
    session_token: &str,
    target_account_id: Option<&str>,
) -> Result<(String, Option<String>), SubscriptionError> {
    let token = session_token.trim();
    if token.is_empty() {
        return Err(SubscriptionError::SubscriptionUnauthorized(
            "Authenticated administrator session token is required".to_string(),
        ));
    }

    let ctx = auth_service.validate_session(conn, token).map_err(|e| match e {
        crate::auth_session::error::AuthSessionError::SessionNotFound(_) => {
            SubscriptionError::SubscriptionUnauthorized(
                "Invalid or inactive session".to_string(),
            )
        }
        other => SubscriptionError::from(other),
    })?;

    // Role check: Only OWNER or ADMIN
    let role = ctx.role.as_deref().unwrap_or("");
    if role != "OWNER" && role != "ADMIN" {
        return Err(SubscriptionError::UnauthorizedRole(role.to_string()));
    }

    // Account isolation: Ensure target account matches session
    let account_id = match target_account_id {
        Some(target) if !target.trim().is_empty() => {
            if target != ctx.merchant_account_id {
                return Err(SubscriptionError::MerchantAccountMismatch);
            }
            target.to_string()
        }
        _ => ctx.merchant_account_id,
    };

    Ok((account_id, ctx.user_id))
}

/// Explicit trusted execution context for an authenticated desktop Tauri V1 `AuthSession`
/// (e.g., first-run admin setup or username/password login prior to OTP session creation).
/// Strictly verifies `session.get_identity()` + active DB `ADMIN` row; never falls back to an
/// unauthenticated or employee session.
pub fn require_trusted_desktop_admin_context(
    conn: &Connection,
    session: &AuthSession,
    target_account_id: Option<&str>,
) -> Result<(String, Option<String>), SubscriptionError> {
    let identity = session.get_identity().map_err(|_| {
        SubscriptionError::SubscriptionUnauthorized(
            "Authenticated administrator session required".to_string(),
        )
    })?;

    if !identity.is_admin() {
        return Err(SubscriptionError::UnauthorizedRole(
            identity.role().as_str().to_string(),
        ));
    }

    let db_user: Option<(String, i64)> = conn
        .query_row(
            "SELECT role, is_active FROM users WHERE id = ?1",
            rusqlite::params![identity.user_id()],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()?;

    match db_user {
        Some((role, 1)) if role == "ADMIN" => {}
        Some((role, _)) if role != "ADMIN" => {
            return Err(SubscriptionError::UnauthorizedRole(role));
        }
        _ => {
            return Err(SubscriptionError::UserInactive(
                identity.user_id().to_string(),
            ));
        }
    }

    let account_id: Option<String> = conn
        .query_row(
            "SELECT b.merchant_account_id FROM businesses b
             JOIN business_users bu ON b.id = bu.business_id
             WHERE bu.user_id = ?1 AND bu.status = 'ACTIVE' AND b.merchant_account_id IS NOT NULL
             LIMIT 1",
            rusqlite::params![identity.user_id()],
            |r| r.get::<_, String>(0),
        )
        .optional()?;

    let resolved_acct = match account_id {
        Some(acct) if !acct.trim().is_empty() => acct,
        _ => conn
            .query_row(
                "SELECT id FROM merchant_accounts WHERE status = 'ACTIVE' LIMIT 1",
                [],
                |r| r.get::<_, String>(0),
            )
            .map_err(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => {
                    SubscriptionError::MerchantAccountNotFound(
                        "No active merchant account".to_string(),
                    )
                }
                other => SubscriptionError::DatabaseError(other.to_string()),
            })?,
    };

    if let Some(target) = target_account_id {
        if !target.trim().is_empty() && target != resolved_acct {
            return Err(SubscriptionError::MerchantAccountMismatch);
        }
    }

    Ok((resolved_acct, Some(identity.user_id().to_string())))
}

// ================================================================================================
// TESTABLE INNER COMMAND FUNCTIONS
// ================================================================================================

pub fn subscription_list_plans_inner(
    conn: &Connection,
    only_active: bool,
) -> Result<Vec<SubscriptionPlanDto>, SubscriptionError> {
    let service = SubscriptionService::new();
    service.list_plans(conn, only_active)
}

pub fn subscription_get_overview_inner(
    conn: &Connection,
    merchant_account_id: &str,
) -> Result<SubscriptionOverviewDto, SubscriptionError> {
    let resolved_account_id = if merchant_account_id.trim().is_empty() {
        conn.query_row(
            "SELECT id FROM merchant_accounts WHERE status = 'ACTIVE' LIMIT 1",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .unwrap_or_default()
    } else {
        merchant_account_id.to_string()
    };

    let service = SubscriptionService::new();
    service.get_subscription_overview(conn, &resolved_account_id)
}

pub fn subscription_create_inner(
    conn: &Connection,
    auth_service: &AuthSessionService,
    input: CreateSubscriptionInput,
) -> Result<SubscriptionDto, SubscriptionError> {
    let (account_id, actor_id) = require_owner_or_admin_session(
        conn,
        auth_service,
        &input.session_token,
        input.merchant_account_id.as_deref(),
    )?;

    let service = SubscriptionService::new();
    service.create_subscription(
        conn,
        &account_id,
        &input.plan_code_or_id,
        input.duration_days,
        actor_id.as_deref(),
    )
}

pub fn subscription_activate_inner(
    conn: &Connection,
    auth_service: &AuthSessionService,
    input: ActivateSubscriptionInput,
) -> Result<SubscriptionDto, SubscriptionError> {
    let (account_id, actor_id) = require_owner_or_admin_session(
        conn,
        auth_service,
        &input.session_token,
        input.merchant_account_id.as_deref(),
    )?;

    let service = SubscriptionService::new();
    service.activate_subscription(
        conn,
        &account_id,
        &input.plan_code_or_id,
        input.duration_days,
        actor_id.as_deref(),
    )
}

pub fn subscription_start_trial_inner(
    conn: &Connection,
    auth_service: &AuthSessionService,
    input: StartTrialInput,
) -> Result<SubscriptionDto, SubscriptionError> {
    let (account_id, actor_id) = require_owner_or_admin_session(
        conn,
        auth_service,
        &input.session_token,
        input.merchant_account_id.as_deref(),
    )?;

    let service = SubscriptionService::new();
    service.start_trial(
        conn,
        &account_id,
        input.duration_days,
        actor_id.as_deref(),
    )
}

pub fn subscription_cancel_inner(
    conn: &Connection,
    auth_service: &AuthSessionService,
    input: CancelSubscriptionInput,
) -> Result<SubscriptionDto, SubscriptionError> {
    let (account_id, actor_id) = require_owner_or_admin_session(
        conn,
        auth_service,
        &input.session_token,
        input.merchant_account_id.as_deref(),
    )?;

    let service = SubscriptionService::new();
    service.cancel_subscription(
        conn,
        &account_id,
        input.reason.as_deref(),
        actor_id.as_deref(),
    )
}

pub fn subscription_evaluate_access_inner(
    conn: &Connection,
    auth_service: &AuthSessionService,
    input: EvaluateAccessInput,
) -> Result<AccessEvaluationResult, SubscriptionError> {
    let token = input.session_token.trim();
    if token.is_empty() {
        return Err(SubscriptionError::SubscriptionUnauthorized(
            "Authenticated session token is required".to_string(),
        ));
    }

    let ctx = auth_service.validate_session(conn, token)?;
    let service = SubscriptionService::new();
    let device_id = input.device_id.as_deref().or(Some(&ctx.device_id));
    service.can_access_merchant_os(conn, &ctx.merchant_account_id, device_id)
}

// ================================================================================================
// TAURI IPC COMMAND HANDLERS
// ================================================================================================

#[tauri::command]
pub fn subscription_list_plans(
    db: State<DatabaseManager>,
    only_active: Option<bool>,
) -> Result<Vec<SubscriptionPlanDto>, String> {
    db.with_connection(|conn| {
        subscription_list_plans_inner(conn, only_active.unwrap_or(true))
            .map_err(crate::engine::EngineError::from)
    })
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn subscription_get_overview(
    db: State<DatabaseManager>,
    merchant_account_id: String,
) -> Result<SubscriptionOverviewDto, String> {
    db.with_connection(|conn| {
        subscription_get_overview_inner(conn, &merchant_account_id)
            .map_err(crate::engine::EngineError::from)
    })
    .map_err(|e| e.to_string())
}

pub fn subscription_create_desktop_inner(
    conn: &Connection,
    session: &AuthSession,
    input: CreateSubscriptionInput,
) -> Result<SubscriptionDto, SubscriptionError> {
    let (account_id, actor_id) = require_trusted_desktop_admin_context(
        conn,
        session,
        input.merchant_account_id.as_deref(),
    )?;
    SubscriptionService::new().create_subscription(
        conn,
        &account_id,
        &input.plan_code_or_id,
        input.duration_days,
        actor_id.as_deref(),
    )
}

pub fn subscription_activate_desktop_inner(
    conn: &Connection,
    session: &AuthSession,
    input: ActivateSubscriptionInput,
) -> Result<SubscriptionDto, SubscriptionError> {
    let (account_id, actor_id) = require_trusted_desktop_admin_context(
        conn,
        session,
        input.merchant_account_id.as_deref(),
    )?;
    SubscriptionService::new().activate_subscription(
        conn,
        &account_id,
        &input.plan_code_or_id,
        input.duration_days,
        actor_id.as_deref(),
    )
}

pub fn subscription_start_trial_desktop_inner(
    conn: &Connection,
    session: &AuthSession,
    input: StartTrialInput,
) -> Result<SubscriptionDto, SubscriptionError> {
    let (account_id, actor_id) = require_trusted_desktop_admin_context(
        conn,
        session,
        input.merchant_account_id.as_deref(),
    )?;
    SubscriptionService::new().start_trial(
        conn,
        &account_id,
        input.duration_days,
        actor_id.as_deref(),
    )
}

pub fn subscription_cancel_desktop_inner(
    conn: &Connection,
    session: &AuthSession,
    input: CancelSubscriptionInput,
) -> Result<SubscriptionDto, SubscriptionError> {
    let (account_id, actor_id) = require_trusted_desktop_admin_context(
        conn,
        session,
        input.merchant_account_id.as_deref(),
    )?;
    SubscriptionService::new().cancel_subscription(
        conn,
        &account_id,
        input.reason.as_deref(),
        actor_id.as_deref(),
    )
}

#[tauri::command]
pub fn subscription_create(
    db: State<DatabaseManager>,
    session: State<AuthSession>,
    auth_service: State<AuthSessionService>,
    input: CreateSubscriptionInput,
) -> Result<SubscriptionDto, String> {
    db.with_connection(|conn| {
        if input.session_token.is_empty() {
            subscription_create_desktop_inner(conn, &session, input)
                .map_err(crate::engine::EngineError::from)
        } else {
            subscription_create_inner(conn, &auth_service, input)
                .map_err(crate::engine::EngineError::from)
        }
    })
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn subscription_activate(
    db: State<DatabaseManager>,
    session: State<AuthSession>,
    auth_service: State<AuthSessionService>,
    input: ActivateSubscriptionInput,
) -> Result<SubscriptionDto, String> {
    db.with_connection(|conn| {
        if input.session_token.is_empty() {
            subscription_activate_desktop_inner(conn, &session, input)
                .map_err(crate::engine::EngineError::from)
        } else {
            subscription_activate_inner(conn, &auth_service, input)
                .map_err(crate::engine::EngineError::from)
        }
    })
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn subscription_start_trial(
    db: State<DatabaseManager>,
    session: State<AuthSession>,
    auth_service: State<AuthSessionService>,
    input: StartTrialInput,
) -> Result<SubscriptionDto, String> {
    db.with_connection(|conn| {
        if input.session_token.is_empty() {
            subscription_start_trial_desktop_inner(conn, &session, input)
                .map_err(crate::engine::EngineError::from)
        } else {
            subscription_start_trial_inner(conn, &auth_service, input)
                .map_err(crate::engine::EngineError::from)
        }
    })
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn subscription_cancel(
    db: State<DatabaseManager>,
    session: State<AuthSession>,
    auth_service: State<AuthSessionService>,
    input: CancelSubscriptionInput,
) -> Result<SubscriptionDto, String> {
    db.with_connection(|conn| {
        if input.session_token.is_empty() {
            subscription_cancel_desktop_inner(conn, &session, input)
                .map_err(crate::engine::EngineError::from)
        } else {
            subscription_cancel_inner(conn, &auth_service, input)
                .map_err(crate::engine::EngineError::from)
        }
    })
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn subscription_evaluate_access(
    db: State<DatabaseManager>,
    auth_service: State<AuthSessionService>,
    input: EvaluateAccessInput,
) -> Result<AccessEvaluationResult, String> {
    db.with_connection(|conn| {
        subscription_evaluate_access_inner(conn, &auth_service, input)
            .map_err(crate::engine::EngineError::from)
    })
    .map_err(|e| e.to_string())
}
