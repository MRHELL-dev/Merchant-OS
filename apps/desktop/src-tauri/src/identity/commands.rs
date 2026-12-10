use serde::{Deserialize, Serialize};

use crate::commands::AuthSession;
use crate::db::DatabaseManager;
use super::models::{
    AccountStatus, Business, BusinessStatus, BusinessUser, BusinessUserRole, BusinessUserStatus,
    Device, DeviceStatus, DeviceType, MerchantAccount,
};
use super::service::IdentityService;

// ==============================================================================================
// INPUT DTOs (Matched with TypeScript contracts in @merchant-os/shared)
// ==============================================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateMerchantAccountInput {
    pub mobile_number: String,
    pub account_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAccountStatusInput {
    pub account_id: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateBusinessIdentityInput {
    pub merchant_account_id: String,
    pub name: String,
    pub phone: String,
    pub address: String,
    pub business_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBusinessStatusInput {
    pub business_id: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignBusinessUserInput {
    pub business_id: String,
    pub user_id: String,
    pub role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBusinessUserStatusInput {
    pub business_id: String,
    pub user_id: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterDeviceInput {
    pub merchant_account_id: String,
    pub device_type: String,
    pub device_name: String,
    pub device_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDeviceStatusInput {
    pub device_id: String,
    pub status: String,
}

// ==============================================================================================
// INNER FUNCTION IMPLEMENTATIONS (Directly testable without Tauri runtime)
// ==============================================================================================

pub fn create_merchant_account_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    input: CreateMerchantAccountInput,
) -> Result<MerchantAccount, String> {
    let service = IdentityService::new();
    let actor_id = session.get_identity().ok().map(|i| i.user_id().to_string());
    db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let acct = service.create_merchant_account(
            conn,
            actor_id.as_deref(),
            &input.mobile_number,
            input.account_id.as_deref(),
        )?;
        Ok(acct)
    })
    .map_err(|e| e.to_string())
}

pub fn get_merchant_account_inner(
    db: &DatabaseManager,
    account_id: &str,
) -> Result<MerchantAccount, String> {
    let service = IdentityService::new();
    db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let acct = service.get_merchant_account(conn, account_id)?;
        Ok(acct)
    })
    .map_err(|e| e.to_string())
}

pub fn update_merchant_account_status_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    input: UpdateAccountStatusInput,
) -> Result<MerchantAccount, String> {
    let service = IdentityService::new();
    let actor_id = session.get_identity().ok().map(|i| i.user_id().to_string());
    let status = AccountStatus::from_str(&input.status).map_err(|e| e.to_string())?;
    db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let acct = service.update_account_status(conn, actor_id.as_deref(), &input.account_id, status)?;
        Ok(acct)
    })
    .map_err(|e| e.to_string())
}

pub fn create_business_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    input: CreateBusinessIdentityInput,
) -> Result<Business, String> {
    let service = IdentityService::new();
    let actor_id = session.get_identity().ok().map(|i| i.user_id().to_string());
    db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let biz = service.create_business(
            conn,
            actor_id.as_deref(),
            &input.merchant_account_id,
            &input.name,
            &input.phone,
            &input.address,
            input.business_id.as_deref(),
        )?;
        Ok(biz)
    })
    .map_err(|e| e.to_string())
}

pub fn get_business_inner(
    db: &DatabaseManager,
    business_id: &str,
) -> Result<Business, String> {
    let service = IdentityService::new();
    db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let biz = service.get_business(conn, business_id)?;
        Ok(biz)
    })
    .map_err(|e| e.to_string())
}

pub fn list_businesses_inner(
    db: &DatabaseManager,
    merchant_account_id: &str,
) -> Result<Vec<Business>, String> {
    let service = IdentityService::new();
    db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let list = service.list_businesses_for_account(conn, merchant_account_id)?;
        Ok(list)
    })
    .map_err(|e| e.to_string())
}

pub fn update_business_status_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    input: UpdateBusinessStatusInput,
) -> Result<Business, String> {
    let service = IdentityService::new();
    let actor_id = session.get_identity().ok().map(|i| i.user_id().to_string());
    let status = BusinessStatus::from_str(&input.status).map_err(|e| e.to_string())?;
    db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let biz = service.update_business_status(conn, actor_id.as_deref(), &input.business_id, status)?;
        Ok(biz)
    })
    .map_err(|e| e.to_string())
}

pub fn assign_business_user_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    input: AssignBusinessUserInput,
) -> Result<BusinessUser, String> {
    let service = IdentityService::new();
    let actor_id = session.get_identity().ok().map(|i| i.user_id().to_string());
    let role = BusinessUserRole::from_str(&input.role).map_err(|e| e.to_string())?;
    db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let bu = service.assign_business_user(
            conn,
            actor_id.as_deref(),
            &input.business_id,
            &input.user_id,
            role,
        )?;
        Ok(bu)
    })
    .map_err(|e| e.to_string())
}

pub fn get_business_user_inner(
    db: &DatabaseManager,
    business_id: &str,
    user_id: &str,
) -> Result<BusinessUser, String> {
    let service = IdentityService::new();
    db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let bu = service.get_business_user(conn, business_id, user_id)?;
        Ok(bu)
    })
    .map_err(|e| e.to_string())
}

pub fn list_business_users_inner(
    db: &DatabaseManager,
    business_id: &str,
) -> Result<Vec<BusinessUser>, String> {
    let service = IdentityService::new();
    db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let list = service.list_business_users(conn, business_id)?;
        Ok(list)
    })
    .map_err(|e| e.to_string())
}

pub fn update_business_user_status_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    input: UpdateBusinessUserStatusInput,
) -> Result<BusinessUser, String> {
    let service = IdentityService::new();
    let actor_id = session.get_identity().ok().map(|i| i.user_id().to_string());
    let status = BusinessUserStatus::from_str(&input.status).map_err(|e| e.to_string())?;
    db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let bu = service.update_business_user_status(
            conn,
            actor_id.as_deref(),
            &input.business_id,
            &input.user_id,
            status,
        )?;
        Ok(bu)
    })
    .map_err(|e| e.to_string())
}

pub fn register_device_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    input: RegisterDeviceInput,
) -> Result<Device, String> {
    let service = IdentityService::new();
    let actor_id = session.get_identity().ok().map(|i| i.user_id().to_string());
    let device_type = DeviceType::from_str(&input.device_type).map_err(|e| e.to_string())?;
    db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let dev = service.register_device(
            conn,
            actor_id.as_deref(),
            &input.merchant_account_id,
            device_type,
            &input.device_name,
            input.device_id.as_deref(),
        )?;
        Ok(dev)
    })
    .map_err(|e| e.to_string())
}

pub fn get_device_inner(
    db: &DatabaseManager,
    device_id: &str,
) -> Result<Device, String> {
    let service = IdentityService::new();
    db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let dev = service.get_device(conn, device_id)?;
        Ok(dev)
    })
    .map_err(|e| e.to_string())
}

pub fn list_devices_inner(
    db: &DatabaseManager,
    merchant_account_id: &str,
) -> Result<Vec<Device>, String> {
    let service = IdentityService::new();
    db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let list = service.list_devices_for_account(conn, merchant_account_id)?;
        Ok(list)
    })
    .map_err(|e| e.to_string())
}

pub fn update_device_status_inner(
    db: &DatabaseManager,
    session: &AuthSession,
    input: UpdateDeviceStatusInput,
) -> Result<Device, String> {
    let service = IdentityService::new();
    let actor_id = session.get_identity().ok().map(|i| i.user_id().to_string());
    let status = DeviceStatus::from_str(&input.status).map_err(|e| e.to_string())?;
    db.with_connection(|conn| {
        service.ensure_schema(conn)?;
        let dev = service.update_device_status(conn, actor_id.as_deref(), &input.device_id, status)?;
        Ok(dev)
    })
    .map_err(|e| e.to_string())
}

// ==============================================================================================
// TAURI COMMANDS
// ==============================================================================================

#[tauri::command]
pub fn identity_create_merchant_account(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    input: CreateMerchantAccountInput,
) -> Result<MerchantAccount, String> {
    create_merchant_account_inner(&db, &session, input)
}

#[tauri::command]
pub fn identity_get_merchant_account(
    db: tauri::State<DatabaseManager>,
    account_id: String,
) -> Result<MerchantAccount, String> {
    get_merchant_account_inner(&db, &account_id)
}

#[tauri::command]
pub fn identity_update_account_status(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    input: UpdateAccountStatusInput,
) -> Result<MerchantAccount, String> {
    update_merchant_account_status_inner(&db, &session, input)
}

#[tauri::command]
pub fn identity_create_business(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    input: CreateBusinessIdentityInput,
) -> Result<Business, String> {
    create_business_inner(&db, &session, input)
}

#[tauri::command]
pub fn identity_get_business(
    db: tauri::State<DatabaseManager>,
    business_id: String,
) -> Result<Business, String> {
    get_business_inner(&db, &business_id)
}

#[tauri::command]
pub fn identity_list_businesses(
    db: tauri::State<DatabaseManager>,
    merchant_account_id: String,
) -> Result<Vec<Business>, String> {
    list_businesses_inner(&db, &merchant_account_id)
}

#[tauri::command]
pub fn identity_update_business_status(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    input: UpdateBusinessStatusInput,
) -> Result<Business, String> {
    update_business_status_inner(&db, &session, input)
}

#[tauri::command]
pub fn identity_assign_business_user(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    input: AssignBusinessUserInput,
) -> Result<BusinessUser, String> {
    assign_business_user_inner(&db, &session, input)
}

#[tauri::command]
pub fn identity_get_business_user(
    db: tauri::State<DatabaseManager>,
    business_id: String,
    user_id: String,
) -> Result<BusinessUser, String> {
    get_business_user_inner(&db, &business_id, &user_id)
}

#[tauri::command]
pub fn identity_list_business_users(
    db: tauri::State<DatabaseManager>,
    business_id: String,
) -> Result<Vec<BusinessUser>, String> {
    list_business_users_inner(&db, &business_id)
}

#[tauri::command]
pub fn identity_update_business_user_status(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    input: UpdateBusinessUserStatusInput,
) -> Result<BusinessUser, String> {
    update_business_user_status_inner(&db, &session, input)
}

#[tauri::command]
pub fn identity_register_device(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    input: RegisterDeviceInput,
) -> Result<Device, String> {
    register_device_inner(&db, &session, input)
}

#[tauri::command]
pub fn identity_get_device(
    db: tauri::State<DatabaseManager>,
    device_id: String,
) -> Result<Device, String> {
    get_device_inner(&db, &device_id)
}

#[tauri::command]
pub fn identity_list_devices(
    db: tauri::State<DatabaseManager>,
    merchant_account_id: String,
) -> Result<Vec<Device>, String> {
    list_devices_inner(&db, &merchant_account_id)
}

#[tauri::command]
pub fn identity_update_device_status(
    db: tauri::State<DatabaseManager>,
    session: tauri::State<AuthSession>,
    input: UpdateDeviceStatusInput,
) -> Result<Device, String> {
    update_device_status_inner(&db, &session, input)
}
