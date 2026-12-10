use rusqlite::{Connection, OptionalExtension};
use tauri::State;

use crate::auth_session::service::AuthSessionService;
use crate::commands::AuthSession;
use crate::db::DatabaseManager;
use crate::engine::EngineError;

use super::error::LicenseError;
use super::models::{
    ActivateLicenseInput, ImportLicenseInput, LicenseAccessDecision, LicenseActivationDto,
    LicenseGrantDto, LicenseOverviewDto, RevokeLicenseInput, VerifyLicenseAccessInput,
};
use super::service::LicenseService;

// ================================================================================================
// AUTHENTICATION & ROLE ENFORCEMENT HELPER
// ================================================================================================

pub fn require_owner_or_admin_session(
    conn: &Connection,
    auth_service: &AuthSessionService,
    session_token: Option<&str>,
    target_account_id: Option<&str>,
) -> Result<(String, Option<String>), LicenseError> {
    let token = session_token.unwrap_or("").trim();
    if token.is_empty() {
        return Err(LicenseError::LicenseUnauthorized);
    }

    let ctx = match auth_service.validate_session(conn, token) {
        Ok(c) => c,
        Err(crate::auth_session::error::AuthSessionError::DeviceRevoked(_)) => {
            return Err(LicenseError::DeviceRevoked);
        }
        Err(crate::auth_session::error::AuthSessionError::EntitlementRevoked(_)) => {
            return Err(LicenseError::DeviceEntitlementRevoked);
        }
        Err(_) => return Err(LicenseError::LicenseUnauthorized),
    };

    let role = ctx.role.as_deref().unwrap_or("");
    if role != "OWNER" && role != "ADMIN" {
        return Err(LicenseError::LicenseUnauthorized);
    }

    let account_id = match target_account_id {
        Some(target) if !target.trim().is_empty() => {
            if target != ctx.merchant_account_id {
                return Err(LicenseError::MerchantAccountMismatch);
            }
            target.to_string()
        }
        _ => ctx.merchant_account_id,
    };

    Ok((account_id, ctx.user_id))
}

/// Explicit trusted execution context for an authenticated desktop Tauri V1 `AuthSession`
/// when `session_token` is omitted (`None` or exact `""`) before OTP session creation.
/// Strictly requires an active verified DB `ADMIN` identity; never falls back to a DB scan.
pub fn require_trusted_desktop_admin_license_context(
    conn: &Connection,
    session: &AuthSession,
) -> Result<(String, Option<String>), LicenseError> {
    let identity = session
        .get_identity()
        .map_err(|_| LicenseError::LicenseUnauthorized)?;
    if !identity.is_admin() {
        return Err(LicenseError::LicenseUnauthorized);
    }

    let db_user: Option<(String, i64)> = conn
        .query_row(
            "SELECT role, is_active FROM users WHERE id = ?1",
            rusqlite::params![identity.user_id()],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()
        .map_err(|e| LicenseError::Database(e.to_string()))?;

    match db_user {
        Some((role, 1)) if role == "ADMIN" => {}
        _ => return Err(LicenseError::LicenseUnauthorized),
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
        .optional()
        .map_err(|e| LicenseError::Database(e.to_string()))?;

    let resolved_acct = match account_id {
        Some(acct) if !acct.trim().is_empty() => acct,
        _ => conn
            .query_row(
                "SELECT id FROM merchant_accounts WHERE status = 'ACTIVE' LIMIT 1",
                [],
                |r| r.get::<_, String>(0),
            )
            .map_err(|_| LicenseError::MerchantAccountMismatch)?,
    };

    Ok((resolved_acct, Some(identity.user_id().to_string())))
}

// ================================================================================================
// INNER FUNCTIONS (DIRECT & TESTABLE)
// ================================================================================================

pub fn license_get_overview_inner(
    conn: &Connection,
    merchant_account_id: Option<&str>,
    device_id: Option<&str>,
) -> Result<LicenseOverviewDto, LicenseError> {
    let service = LicenseService::new();
    let acct_id = match merchant_account_id {
        Some(id) if !id.trim().is_empty() => id.to_string(),
        _ => conn
            .query_row(
                "SELECT id FROM merchant_accounts WHERE status = 'ACTIVE' LIMIT 1",
                [],
                |r| r.get::<_, String>(0),
            )
            .unwrap_or_default(),
    };

    if acct_id.is_empty() {
        return Ok(LicenseOverviewDto {
            merchant_account_id: String::new(),
            has_license: false,
            license: None,
            activations_count: 0,
            device_limit: 0,
            is_expired: false,
            is_valid: false,
            current_device_activated: false,
        });
    }

    service.get_overview(conn, &acct_id, device_id)
}

pub fn license_import_inner(
    conn: &Connection,
    service: &LicenseService,
    auth_service: &AuthSessionService,
    input: ImportLicenseInput,
) -> Result<LicenseGrantDto, LicenseError> {
    let (account_id, user_id) = require_owner_or_admin_session(
        conn,
        auth_service,
        input.session_token.as_deref(),
        None,
    )?;

    service.import_license(conn, &account_id, &input.license_token_or_json, user_id.as_deref())
}

pub fn license_activate_device_inner(
    conn: &Connection,
    service: &LicenseService,
    auth_service: &AuthSessionService,
    input: ActivateLicenseInput,
) -> Result<LicenseActivationDto, LicenseError> {
    let (account_id, user_id) = require_owner_or_admin_session(
        conn,
        auth_service,
        input.session_token.as_deref(),
        None,
    )?;

    let dev_id = match input.device_id {
        Some(d) if !d.trim().is_empty() => d,
        _ => conn
            .query_row(
                "SELECT id FROM devices WHERE merchant_account_id = ?1 AND status = 'ACTIVE' LIMIT 1",
                rusqlite::params![account_id],
                |r| r.get::<_, String>(0),
            )
            .map_err(|_| LicenseError::DeviceNotAuthorized)?,
    };

    service.activate_device(
        conn,
        &account_id,
        input.license_grant_id.as_deref(),
        &dev_id,
        user_id.as_deref(),
    )
}

pub fn license_revoke_inner(
    conn: &Connection,
    service: &LicenseService,
    auth_service: &AuthSessionService,
    input: RevokeLicenseInput,
) -> Result<LicenseGrantDto, LicenseError> {
    let (account_id, user_id) = require_owner_or_admin_session(
        conn,
        auth_service,
        input.session_token.as_deref(),
        None,
    )?;

    service.revoke_license(
        conn,
        &account_id,
        &input.license_grant_id,
        input.reason.as_deref(),
        user_id.as_deref(),
    )
}

pub fn license_evaluate_access_inner(
    conn: &Connection,
    service: &LicenseService,
    _auth_service: &AuthSessionService,
    input: VerifyLicenseAccessInput,
) -> Result<LicenseAccessDecision, LicenseError> {
    let (account_id, session_device_id, user_id) = if let Some(tok) = input.session_token.as_deref() {
        if !tok.trim().is_empty() {
            let token_hash = crate::auth_session::models::hash_session_token(tok);
            let row = conn.query_row(
                "SELECT merchant_account_id, device_id, user_id FROM auth_sessions WHERE session_token_hash = ?1 OR id = ?1",
                rusqlite::params![token_hash],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)),
            ).or_else(|_| {
                conn.query_row(
                    "SELECT merchant_account_id, device_id, user_id FROM auth_sessions WHERE id = ?1",
                    rusqlite::params![tok],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)),
                )
            });

            match row {
                Ok((acct, dev, uid)) => (acct, Some(dev), uid),
                Err(_) => {
                    return Ok(LicenseAccessDecision {
                        allowed: false,
                        reason: Some("Invalid session token".to_string()),
                        merchant_account_id: String::new(),
                        device_id: input.device_id,
                        license_status: None,
                        seats_used: 0,
                        seat_limit: 0,
                    });
                }
            }
        } else {
            let acct: String = conn.query_row(
                "SELECT id FROM merchant_accounts WHERE status = 'ACTIVE' LIMIT 1",
                [],
                |r| r.get(0),
            ).unwrap_or_default();
            (acct, None, None)
        }
    } else {
        let acct: String = conn.query_row(
            "SELECT id FROM merchant_accounts WHERE status = 'ACTIVE' LIMIT 1",
            [],
            |r| r.get(0),
        ).unwrap_or_default();
        (acct, None, None)
    };

    if account_id.is_empty() {
        return Ok(LicenseAccessDecision {
            allowed: false,
            reason: Some("Merchant account not found".to_string()),
            merchant_account_id: String::new(),
            device_id: input.device_id,
            license_status: None,
            seats_used: 0,
            seat_limit: 0,
        });
    }

    let dev_id = match input.device_id {
        Some(ref d) if !d.trim().is_empty() => d.clone(),
        _ => match session_device_id {
            Some(ref d) => d.clone(),
            None => conn
                .query_row(
                    "SELECT id FROM devices WHERE merchant_account_id = ?1 AND status = 'ACTIVE' LIMIT 1",
                    rusqlite::params![account_id],
                    |r| r.get::<_, String>(0),
                )
                .unwrap_or_default(),
        },
    };

    if dev_id.is_empty() {
        return Ok(LicenseAccessDecision {
            allowed: false,
            reason: Some("No authorized device specified".to_string()),
            merchant_account_id: account_id,
            device_id: None,
            license_status: None,
            seats_used: 0,
            seat_limit: 0,
        });
    }

    Ok(service.can_access_merchant_os(conn, &account_id, &dev_id, user_id.as_deref()))
}

// ================================================================================================
// TAURI IPC COMMANDS
// ================================================================================================

#[tauri::command]
pub fn license_get_overview(
    db: State<'_, DatabaseManager>,
    merchant_account_id: Option<String>,
    device_id: Option<String>,
) -> Result<LicenseOverviewDto, String> {
    db.with_connection(|conn| {
        license_get_overview_inner(conn, merchant_account_id.as_deref(), device_id.as_deref())
            .map_err(EngineError::from)
    })
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn license_import(
    db: State<'_, DatabaseManager>,
    session: State<'_, AuthSession>,
    auth_service: State<'_, AuthSessionService>,
    input: ImportLicenseInput,
) -> Result<LicenseGrantDto, String> {
    let service = LicenseService::new();
    db.with_connection(|conn| {
        if matches!(input.session_token.as_deref(), None | Some("")) {
            let (account_id, user_id) = require_trusted_desktop_admin_license_context(conn, &session)
                .map_err(EngineError::from)?;
            service
                .import_license(
                    conn,
                    &account_id,
                    &input.license_token_or_json,
                    user_id.as_deref(),
                )
                .map_err(EngineError::from)
        } else {
            license_import_inner(conn, &service, &auth_service, input).map_err(EngineError::from)
        }
    })
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn license_activate_device(
    db: State<'_, DatabaseManager>,
    session: State<'_, AuthSession>,
    auth_service: State<'_, AuthSessionService>,
    input: ActivateLicenseInput,
) -> Result<LicenseActivationDto, String> {
    let service = LicenseService::new();
    db.with_connection(|conn| {
        if matches!(input.session_token.as_deref(), None | Some("")) {
            let (account_id, user_id) = require_trusted_desktop_admin_license_context(conn, &session)
                .map_err(EngineError::from)?;
            let dev_id = match input.device_id {
                Some(d) if !d.trim().is_empty() => d,
                _ => conn
                    .query_row(
                        "SELECT id FROM devices WHERE merchant_account_id = ?1 AND status = 'ACTIVE' LIMIT 1",
                        rusqlite::params![account_id],
                        |r| r.get::<_, String>(0),
                    )
                    .map_err(|_| EngineError::from(LicenseError::DeviceNotAuthorized))?,
            };
            service
                .activate_device(
                    conn,
                    &account_id,
                    input.license_grant_id.as_deref(),
                    &dev_id,
                    user_id.as_deref(),
                )
                .map_err(EngineError::from)
        } else {
            license_activate_device_inner(conn, &service, &auth_service, input)
                .map_err(EngineError::from)
        }
    })
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn license_revoke(
    db: State<'_, DatabaseManager>,
    session: State<'_, AuthSession>,
    auth_service: State<'_, AuthSessionService>,
    input: RevokeLicenseInput,
) -> Result<LicenseGrantDto, String> {
    let service = LicenseService::new();
    db.with_connection(|conn| {
        if matches!(input.session_token.as_deref(), None | Some("")) {
            let (account_id, user_id) = require_trusted_desktop_admin_license_context(conn, &session)
                .map_err(EngineError::from)?;
            service
                .revoke_license(
                    conn,
                    &account_id,
                    &input.license_grant_id,
                    input.reason.as_deref(),
                    user_id.as_deref(),
                )
                .map_err(EngineError::from)
        } else {
            license_revoke_inner(conn, &service, &auth_service, input).map_err(EngineError::from)
        }
    })
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn license_evaluate_access(
    db: State<'_, DatabaseManager>,
    auth_service: State<'_, AuthSessionService>,
    input: VerifyLicenseAccessInput,
) -> Result<LicenseAccessDecision, String> {
    let service = LicenseService::new();
    db.with_connection(|conn| {
        license_evaluate_access_inner(conn, &service, &auth_service, input)
            .map_err(EngineError::from)
    })
    .map_err(|e| e.to_string())
}
