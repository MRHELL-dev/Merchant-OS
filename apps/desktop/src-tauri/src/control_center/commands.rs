use crate::cloud::models::CloudMerchantAccount;
use crate::control_center::error::ControlCenterError;
use crate::control_center::models::*;
use crate::control_center::service::ControlCenterService;
use crate::db::DatabaseManager;
use tauri::State;

// ================================================================================================
// TESTABLE INNER FUNCTIONS
// ================================================================================================

pub fn control_center_has_admin_inner(
    db: &DatabaseManager,
) -> Result<bool, ControlCenterError> {
    let service = ControlCenterService::new();
    let mut has_admin = false;
    let _ = db.with_connection(|conn| {
        has_admin = service.has_platform_admin(conn).unwrap_or(false);
        Ok(())
    });
    Ok(has_admin)
}

pub fn control_center_login_inner(
    db: &DatabaseManager,
    input: PlatformAdminLoginInput,
) -> Result<PlatformAdminPreAuthResponse, ControlCenterError> {
    let service = ControlCenterService::new();
    let mut res: Result<PlatformAdminPreAuthResponse, ControlCenterError> =
        Err(ControlCenterError::Internal("Database error".to_string()));
    let _ = db.with_connection(|conn| {
        res = service.login(conn, input, None);
        Ok(())
    });
    res
}

pub fn control_center_totp_login_inner(
    db: &DatabaseManager,
    input: TotpLoginInput,
) -> Result<PlatformAdminLoginResponse, ControlCenterError> {
    let service = ControlCenterService::new();
    let mut res: Result<PlatformAdminLoginResponse, ControlCenterError> =
        Err(ControlCenterError::Internal("Database error".to_string()));
    let _ = db.with_connection(|conn| {
        res = service.totp_login(conn, input, None);
        Ok(())
    });
    res
}

pub fn control_center_logout_inner(
    db: &DatabaseManager,
    token: &str,
) -> Result<(), ControlCenterError> {
    let service = ControlCenterService::new();
    let mut res: Result<(), ControlCenterError> =
        Err(ControlCenterError::Internal("Database error".to_string()));
    let _ = db.with_connection(|conn| {
        res = service.logout(conn, token, None);
        Ok(())
    });
    res
}

pub fn control_center_get_dashboard_inner(
    db: &DatabaseManager,
    token: &str,
) -> Result<ControlCenterDashboardDto, ControlCenterError> {
    let service = ControlCenterService::new();
    let mut res: Result<ControlCenterDashboardDto, ControlCenterError> =
        Err(ControlCenterError::Internal("Database error".to_string()));
    let _ = db.with_connection(|conn| {
        let ctx = match service.validate_session(conn, token) {
            Ok(c) => c,
            Err(e) => {
                res = Err(e);
                return Ok(());
            }
        };
        res = service.get_dashboard(conn, &ctx);
        Ok(())
    });
    res
}

pub fn control_center_list_merchants_inner(
    db: &DatabaseManager,
    token: &str,
    query: MerchantDirectoryQueryInput,
) -> Result<MerchantDirectoryResponse, ControlCenterError> {
    let service = ControlCenterService::new();
    let mut res: Result<MerchantDirectoryResponse, ControlCenterError> =
        Err(ControlCenterError::Internal("Database error".to_string()));
    let _ = db.with_connection(|conn| {
        let ctx = match service.validate_session(conn, token) {
            Ok(c) => c,
            Err(e) => {
                res = Err(e);
                return Ok(());
            }
        };
        res = service.list_merchants(conn, &ctx, &query);
        Ok(())
    });
    res
}

pub fn control_center_get_merchant_detail_inner(
    db: &DatabaseManager,
    token: &str,
    merchant_account_id: &str,
) -> Result<MerchantDetailDto, ControlCenterError> {
    let service = ControlCenterService::new();
    let mut res: Result<MerchantDetailDto, ControlCenterError> =
        Err(ControlCenterError::Internal("Database error".to_string()));
    let _ = db.with_connection(|conn| {
        let ctx = match service.validate_session(conn, token) {
            Ok(c) => c,
            Err(e) => {
                res = Err(e);
                return Ok(());
            }
        };
        res = service.get_merchant_detail(conn, &ctx, merchant_account_id);
        Ok(())
    });
    res
}

pub fn control_center_update_merchant_status_inner(
    db: &DatabaseManager,
    token: &str,
    merchant_account_id: &str,
    input: UpdateMerchantAccountStatusInput,
) -> Result<CloudMerchantAccount, ControlCenterError> {
    let service = ControlCenterService::new();
    let mut res: Result<CloudMerchantAccount, ControlCenterError> =
        Err(ControlCenterError::Internal("Database error".to_string()));
    let _ = db.with_connection(|conn| {
        let ctx = match service.validate_session(conn, token) {
            Ok(c) => c,
            Err(e) => {
                res = Err(e);
                return Ok(());
            }
        };
        res = service.update_merchant_account_status(conn, &ctx, merchant_account_id, input, None);
        Ok(())
    });
    res
}

pub fn control_center_list_audit_logs_inner(
    db: &DatabaseManager,
    token: &str,
    query: ControlCenterAuditQueryInput,
) -> Result<ControlCenterAuditResponse, ControlCenterError> {
    let service = ControlCenterService::new();
    let mut res: Result<ControlCenterAuditResponse, ControlCenterError> =
        Err(ControlCenterError::Internal("Database error".to_string()));
    let _ = db.with_connection(|conn| {
        let ctx = match service.validate_session(conn, token) {
            Ok(c) => c,
            Err(e) => {
                res = Err(e);
                return Ok(());
            }
        };
        res = service.list_audit_logs(conn, &ctx, &query);
        Ok(())
    });
    res
}

// ================================================================================================
// TAURI IPC COMMANDS
// ================================================================================================

#[tauri::command]
pub fn control_center_has_admin(
    db: State<'_, DatabaseManager>,
) -> Result<bool, String> {
    control_center_has_admin_inner(&db).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn control_center_login(
    db: State<'_, DatabaseManager>,
    input: PlatformAdminLoginInput,
) -> Result<PlatformAdminPreAuthResponse, String> {
    control_center_login_inner(&db, input).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn control_center_totp_login(
    db: State<'_, DatabaseManager>,
    input: TotpLoginInput,
) -> Result<PlatformAdminLoginResponse, String> {
    control_center_totp_login_inner(&db, input).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn control_center_logout(
    db: State<'_, DatabaseManager>,
    token: String,
) -> Result<(), String> {
    control_center_logout_inner(&db, &token).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn control_center_get_dashboard(
    db: State<'_, DatabaseManager>,
    token: String,
) -> Result<ControlCenterDashboardDto, String> {
    control_center_get_dashboard_inner(&db, &token).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn control_center_list_merchants(
    db: State<'_, DatabaseManager>,
    token: String,
    query: MerchantDirectoryQueryInput,
) -> Result<MerchantDirectoryResponse, String> {
    control_center_list_merchants_inner(&db, &token, query).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn control_center_get_merchant_detail(
    db: State<'_, DatabaseManager>,
    token: String,
    merchant_account_id: String,
) -> Result<MerchantDetailDto, String> {
    control_center_get_merchant_detail_inner(&db, &token, &merchant_account_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn control_center_update_merchant_status(
    db: State<'_, DatabaseManager>,
    token: String,
    merchant_account_id: String,
    input: UpdateMerchantAccountStatusInput,
) -> Result<CloudMerchantAccount, String> {
    control_center_update_merchant_status_inner(&db, &token, &merchant_account_id, input).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn control_center_list_audit_logs(
    db: State<'_, DatabaseManager>,
    token: String,
    query: ControlCenterAuditQueryInput,
) -> Result<ControlCenterAuditResponse, String> {
    control_center_list_audit_logs_inner(&db, &token, query).map_err(|e| e.to_string())
}
