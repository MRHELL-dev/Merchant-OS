use crate::cloud::api::CloudApiRouter;
use crate::cloud::error::CloudError;
use crate::cloud::models::*;
use crate::cloud::service::CloudService;
use crate::db::DatabaseManager;
use tauri::State;

// ================================================================================================
// TESTABLE INNER FUNCTIONS
// ================================================================================================

pub fn cloud_dispatch_api_inner(
    db: &DatabaseManager,
    req: CloudApiRequest,
) -> CloudApiResponse {
    let service = CloudService::new();
    let mut resp: Option<CloudApiResponse> = None;
    let _ = db.with_connection(|conn| {
        resp = Some(CloudApiRouter::dispatch(conn, &service, &req));
        Ok(())
    });
    resp.unwrap_or_else(|| CloudApiResponse::err(500, "DATABASE_ERROR", "Failed to access database"))
}

pub fn cloud_authenticate_session_inner(
    db: &DatabaseManager,
    input: CreateCloudSessionInput,
) -> Result<CloudSessionAuthResponse, CloudError> {
    let service = CloudService::new();
    let mut res: Result<CloudSessionAuthResponse, CloudError> = Err(CloudError::Internal("Database error".to_string()));
    let _ = db.with_connection(|conn| {
        res = service.authenticate_session(conn, input, None);
        Ok(())
    });
    res
}

pub fn cloud_logout_inner(
    db: &DatabaseManager,
    token: &str,
) -> Result<CloudLogoutResponse, CloudError> {
    let service = CloudService::new();
    let mut res: Result<CloudLogoutResponse, CloudError> = Err(CloudError::Internal("Database error".to_string()));
    let _ = db.with_connection(|conn| {
        res = service.logout(conn, token, None);
        Ok(())
    });
    res
}

pub fn cloud_get_me_inner(
    db: &DatabaseManager,
    token: &str,
) -> Result<CloudMeResponse, CloudError> {
    let service = CloudService::new();
    let mut res: Result<CloudMeResponse, CloudError> = Err(CloudError::Internal("Database error".to_string()));
    let _ = db.with_connection(|conn| {
        let ctx = match service.validate_session(conn, token) {
            Ok(c) => c,
            Err(e) => {
                res = Err(e);
                return Ok(());
            }
        };
        res = service.get_me(conn, &ctx);
        Ok(())
    });
    res
}

pub fn cloud_get_account_overview_inner(
    db: &DatabaseManager,
    token: &str,
) -> Result<CloudAccountOverviewDto, CloudError> {
    let service = CloudService::new();
    let mut res: Result<CloudAccountOverviewDto, CloudError> = Err(CloudError::Internal("Database error".to_string()));
    let _ = db.with_connection(|conn| {
        let ctx = match service.validate_session(conn, token) {
            Ok(c) => c,
            Err(e) => {
                res = Err(e);
                return Ok(());
            }
        };
        res = service.get_account_overview(conn, &ctx);
        Ok(())
    });
    res
}

// ================================================================================================
// TAURI IPC COMMANDS
// ================================================================================================

#[tauri::command]
pub fn cloud_dispatch_api(
    db: State<'_, DatabaseManager>,
    req: CloudApiRequest,
) -> Result<CloudApiResponse, String> {
    Ok(cloud_dispatch_api_inner(&db, req))
}

#[tauri::command]
pub fn cloud_authenticate(
    db: State<'_, DatabaseManager>,
    input: CreateCloudSessionInput,
) -> Result<CloudSessionAuthResponse, String> {
    cloud_authenticate_session_inner(&db, input).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn cloud_logout(
    db: State<'_, DatabaseManager>,
    token: String,
) -> Result<CloudLogoutResponse, String> {
    cloud_logout_inner(&db, &token).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn cloud_get_me(
    db: State<'_, DatabaseManager>,
    token: String,
) -> Result<CloudMeResponse, String> {
    cloud_get_me_inner(&db, &token).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn cloud_get_account_overview(
    db: State<'_, DatabaseManager>,
    token: String,
) -> Result<CloudAccountOverviewDto, String> {
    cloud_get_account_overview_inner(&db, &token).map_err(|e| e.to_string())
}
