use crate::commands::AuthSession;
use crate::db::DatabaseManager;
use crate::engine::EngineError;
use super::models::{DismissNotificationInput, MarkNotificationReadInput, NotificationSummaryResponse};
use super::service::NotificationService;

// ================================================================================================
// INNER FUNCTIONS (Callable directly from unit and integration tests)
// ================================================================================================

pub fn get_notifications_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    limit: Option<usize>,
) -> Result<NotificationSummaryResponse, String> {
    let identity = session.get_identity()?;
    db.with_connection(|conn| {
        NotificationService::get_notifications(conn, &identity, limit.unwrap_or(50))
            .map_err(EngineError::DatabaseError)
    })
    .map_err(|e| e.to_string())
}

pub fn mark_notification_as_read_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    input: MarkNotificationReadInput,
) -> Result<bool, String> {
    let identity = session.get_identity()?;
    db.with_connection(|conn| {
        NotificationService::mark_as_read(conn, &identity, &input.notification_id)
            .map_err(EngineError::DatabaseError)
    })
    .map_err(|e| e.to_string())
}

pub fn mark_all_notifications_as_read_inner(
    db: &DatabaseManager,
    session: &AuthSession,
) -> Result<usize, String> {
    let identity = session.get_identity()?;
    db.with_connection(|conn| {
        NotificationService::mark_all_as_read(conn, &identity)
            .map_err(EngineError::DatabaseError)
    })
    .map_err(|e| e.to_string())
}

pub fn dismiss_notification_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    input: DismissNotificationInput,
) -> Result<bool, String> {
    let identity = session.get_identity()?;
    db.with_connection(|conn| {
        NotificationService::dismiss_notification(conn, &identity, &input.notification_id)
            .map_err(EngineError::DatabaseError)
    })
    .map_err(|e| e.to_string())
}

// ================================================================================================
// TAURI IPC COMMAND HANDLERS
// ================================================================================================

#[cfg(feature = "desktop")]
#[tauri::command]
pub fn get_notifications(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    limit: Option<usize>,
) -> Result<NotificationSummaryResponse, String> {
    get_notifications_inner(&db, &session, limit)
}

#[cfg(feature = "desktop")]
#[tauri::command]
pub fn mark_notification_as_read(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    input: MarkNotificationReadInput,
) -> Result<bool, String> {
    mark_notification_as_read_inner(&db, &session, input)
}

#[cfg(feature = "desktop")]
#[tauri::command]
pub fn mark_all_notifications_as_read(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
) -> Result<usize, String> {
    mark_all_notifications_as_read_inner(&db, &session)
}

#[cfg(feature = "desktop")]
#[tauri::command]
pub fn dismiss_notification(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    input: DismissNotificationInput,
) -> Result<bool, String> {
    dismiss_notification_inner(&db, &session, input)
}

