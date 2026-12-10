use crate::auth::{AuthorizationService, PermissionKey};
use crate::commands::{AuthSession, CustomerOrderDetail};
use crate::db::DatabaseManager;
use crate::whatsapp::models::*;
use crate::whatsapp::service::WhatsAppService;

pub fn whatsapp_get_config_inner(
    db: &DatabaseManager,
    session: &AuthSession,
) -> Result<WhatsAppConfigDto, String> {
    let identity = session.get_identity()?;
    db.with_connection(|conn| {
        AuthorizationService::authorize(conn, &identity, PermissionKey::CustomerOrders.as_str())
            .map_err(|e| crate::db::operations::BusinessError::DatabaseError(e.to_string()))?;

        WhatsAppService::new()
            .get_config(conn)
            .map_err(|e| crate::db::operations::BusinessError::DatabaseError(e.to_string()))
    })
    .map_err(|e| e.to_string())
}

pub fn whatsapp_save_config_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    input: SaveWhatsAppConfigInput,
) -> Result<WhatsAppConfigDto, String> {
    let identity = session.get_identity()?;
    if !identity.is_admin() {
        return Err("Unauthorized: Only an Administrator can update WhatsApp settings".to_string());
    }

    db.with_connection(|conn| {
        WhatsAppService::new()
            .save_config(conn, input)
            .map_err(|e| crate::db::operations::BusinessError::DatabaseError(e.to_string()))
    })
    .map_err(|e| e.to_string())
}

pub fn whatsapp_generate_ordering_link_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    req: WhatsAppOrderingLinkRequest,
) -> Result<WhatsAppOrderingLinkResponse, String> {
    let identity = session.get_identity()?;
    db.with_connection(|conn| {
        AuthorizationService::authorize(conn, &identity, PermissionKey::CustomerOrders.as_str())
            .map_err(|e| crate::db::operations::BusinessError::DatabaseError(e.to_string()))?;

        WhatsAppService::new()
            .generate_ordering_link(conn, req)
            .map_err(|e| crate::db::operations::BusinessError::DatabaseError(e.to_string()))
    })
    .map_err(|e| e.to_string())
}

pub fn whatsapp_parse_message_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    input: ParseWhatsAppMessageInput,
) -> Result<WhatsAppOrderParseResult, String> {
    let identity = session.get_identity()?;
    db.with_connection(|conn| {
        AuthorizationService::authorize(conn, &identity, PermissionKey::CustomerOrders.as_str())
            .map_err(|e| crate::db::operations::BusinessError::DatabaseError(e.to_string()))?;

        WhatsAppService::new()
            .parse_order_text(
                conn,
                &input.message_text,
                input.sender_phone.as_deref(),
                input.sender_name.as_deref(),
            )
            .map_err(|e| crate::db::operations::BusinessError::DatabaseError(e.to_string()))
    })
    .map_err(|e| e.to_string())
}

pub fn whatsapp_create_order_from_message_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    input: CreateOrderFromWhatsAppInput,
) -> Result<CustomerOrderDetail, String> {
    let identity = session.get_identity()?;
    db.with_connection(|conn| {
        AuthorizationService::authorize(conn, &identity, PermissionKey::CustomerOrders.as_str())
            .map_err(|e| crate::db::operations::BusinessError::DatabaseError(e.to_string()))?;

        WhatsAppService::new()
            .create_order_from_whatsapp(conn, identity.user_id(), input)
            .map_err(|e| crate::db::operations::BusinessError::DatabaseError(e.to_string()))
    })
    .map_err(|e| e.to_string())
}

// ================================================================================================
// TAURI IPC COMMANDS
// ================================================================================================

#[tauri::command]
pub fn whatsapp_get_config(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
) -> Result<WhatsAppConfigDto, String> {
    whatsapp_get_config_inner(&db, &session)
}

#[tauri::command]
pub fn whatsapp_save_config(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    input: SaveWhatsAppConfigInput,
) -> Result<WhatsAppConfigDto, String> {
    whatsapp_save_config_inner(&db, &session, input)
}

#[tauri::command]
pub fn whatsapp_generate_ordering_link(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    req: WhatsAppOrderingLinkRequest,
) -> Result<WhatsAppOrderingLinkResponse, String> {
    whatsapp_generate_ordering_link_inner(&db, &session, req)
}

#[tauri::command]
pub fn whatsapp_parse_message(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    input: ParseWhatsAppMessageInput,
) -> Result<WhatsAppOrderParseResult, String> {
    whatsapp_parse_message_inner(&db, &session, input)
}

#[tauri::command]
pub fn whatsapp_create_order_from_message(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    input: CreateOrderFromWhatsAppInput,
) -> Result<CustomerOrderDetail, String> {
    whatsapp_create_order_from_message_inner(&db, &session, input)
}

