use serde::{Deserialize, Serialize};
use tauri::State;

use crate::db::DatabaseManager;
use crate::device_auth::models::{
    DeviceAccessEntitlementDto, DeviceWithEntitlementDto, PairingRequestCreatedDto,
    PairingRequestDto,
};
use crate::device_auth::service::DeviceAuthService;
use crate::identity::models::DeviceType;

// ================================================================================================
// IPC INPUT CONTRACTS
// ================================================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePairingRequestInput {
    pub merchant_account_id: String,
    pub target_device_name: String,
    pub target_device_type: DeviceType,
    pub target_device_fingerprint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovePairingRequestInput {
    pub session_token: String,
    pub pairing_request_id: String,
    pub pairing_pin: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsumePairingRequestInput {
    pub pairing_request_id: String,
    pub pairing_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevokePairingRequestInput {
    pub session_token: String,
    pub pairing_request_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevokeDeviceInput {
    pub session_token: String,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceDeviceInput {
    pub session_token: String,
    pub old_device_id: String,
    pub new_device_name: String,
    pub new_device_type: DeviceType,
    pub new_device_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckDeviceEntitlementInput {
    pub merchant_account_id: String,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListMerchantDevicesInput {
    pub merchant_account_id: String,
}

// ================================================================================================
// INNER FUNCTIONS (Testable with &DatabaseManager)
// ================================================================================================

pub fn device_create_pairing_request_inner(
    db: &DatabaseManager,
    mut input: CreatePairingRequestInput,
) -> Result<PairingRequestCreatedDto, String> {
    db.with_connection(|conn| {
        let service = DeviceAuthService::new();
        service.ensure_schema(conn)?;
        if input.merchant_account_id.trim().is_empty() {
            if let Ok(id) = conn.query_row("SELECT id FROM merchant_accounts WHERE status = 'ACTIVE' LIMIT 1", [], |r| r.get::<_, String>(0)) {
                input.merchant_account_id = id;
            }
        }
        let res = service.create_pairing_request(
            conn,
            &input.merchant_account_id,
            &input.target_device_name,
            input.target_device_type,
            input.target_device_fingerprint,
            None,
        )?;
        Ok(res)
    })
    .map_err(|e| e.to_string())
}

pub fn device_get_pairing_request_inner(
    db: &DatabaseManager,
    pairing_request_id: &str,
) -> Result<PairingRequestDto, String> {
    db.with_connection(|conn| {
        let service = DeviceAuthService::new();
        service.ensure_schema(conn)?;
        let res = service.get_pairing_request(conn, pairing_request_id)?;
        Ok(res)
    })
    .map_err(|e| e.to_string())
}

pub fn device_approve_pairing_request_inner(
    db: &DatabaseManager,
    input: ApprovePairingRequestInput,
) -> Result<PairingRequestDto, String> {
    db.with_connection(|conn| {
        let service = DeviceAuthService::new();
        service.ensure_schema(conn)?;
        let res = service.approve_pairing_request(
            conn,
            &input.session_token,
            &input.pairing_request_id,
            input.pairing_pin.as_deref(),
        )?;
        Ok(res)
    })
    .map_err(|e| e.to_string())
}

pub fn device_consume_pairing_request_inner(
    db: &DatabaseManager,
    input: ConsumePairingRequestInput,
) -> Result<DeviceAccessEntitlementDto, String> {
    db.with_connection(|conn| {
        let service = DeviceAuthService::new();
        service.ensure_schema(conn)?;
        let (_device, ent) = service.consume_pairing_request(
            conn,
            &input.pairing_request_id,
            &input.pairing_token,
            None,
        )?;

        Ok(DeviceAccessEntitlementDto {
            id: ent.id,
            merchant_account_id: ent.merchant_account_id,
            device_id: ent.device_id,
            state: ent.state,
            source: ent.source,
            issued_at: ent.issued_at,
            expires_at: ent.expires_at,
            revoked_at: ent.revoked_at,
            created_at: ent.created_at,
            updated_at: ent.updated_at,
        })
    })
    .map_err(|e| e.to_string())
}

pub fn device_revoke_pairing_request_inner(
    db: &DatabaseManager,
    input: RevokePairingRequestInput,
) -> Result<(), String> {
    db.with_connection(|conn| {
        let service = DeviceAuthService::new();
        service.ensure_schema(conn)?;
        service.revoke_pairing_request(conn, &input.session_token, &input.pairing_request_id)?;
        Ok(())
    })
    .map_err(|e| e.to_string())
}

pub fn device_revoke_device_inner(
    db: &DatabaseManager,
    input: RevokeDeviceInput,
) -> Result<(), String> {
    db.with_connection(|conn| {
        let service = DeviceAuthService::new();
        service.ensure_schema(conn)?;
        service.revoke_device(conn, &input.session_token, &input.device_id)?;
        Ok(())
    })
    .map_err(|e| e.to_string())
}

pub fn device_replace_device_inner(
    db: &DatabaseManager,
    input: ReplaceDeviceInput,
) -> Result<DeviceAccessEntitlementDto, String> {
    db.with_connection(|conn| {
        let service = DeviceAuthService::new();
        service.ensure_schema(conn)?;
        let (_dev, ent) = service.replace_device(
            conn,
            &input.session_token,
            &input.old_device_id,
            &input.new_device_name,
            input.new_device_type,
            input.new_device_id.as_deref(),
        )?;
        Ok(DeviceAccessEntitlementDto {
            id: ent.id,
            merchant_account_id: ent.merchant_account_id,
            device_id: ent.device_id,
            state: ent.state,
            source: ent.source,
            issued_at: ent.issued_at,
            expires_at: ent.expires_at,
            revoked_at: ent.revoked_at,
            created_at: ent.created_at,
            updated_at: ent.updated_at,
        })
    })
    .map_err(|e| e.to_string())
}

pub fn device_check_entitlement_inner(
    db: &DatabaseManager,
    input: CheckDeviceEntitlementInput,
) -> Result<DeviceAccessEntitlementDto, String> {
    db.with_connection(|conn| {
        let service = DeviceAuthService::new();
        service.ensure_schema(conn)?;
        let ent = service.check_device_entitlement(conn, &input.merchant_account_id, &input.device_id)?;

        Ok(DeviceAccessEntitlementDto {
            id: ent.id,
            merchant_account_id: ent.merchant_account_id,
            device_id: ent.device_id,
            state: ent.state,
            source: ent.source,
            issued_at: ent.issued_at,
            expires_at: ent.expires_at,
            revoked_at: ent.revoked_at,
            created_at: ent.created_at,
            updated_at: ent.updated_at,
        })
    })
    .map_err(|e| e.to_string())
}

pub fn device_list_merchant_devices_inner(
    db: &DatabaseManager,
    mut input: ListMerchantDevicesInput,
) -> Result<Vec<DeviceWithEntitlementDto>, String> {
    db.with_connection(|conn| {
        let service = DeviceAuthService::new();
        service.ensure_schema(conn)?;
        if input.merchant_account_id.trim().is_empty() {
            if let Ok(id) = conn.query_row("SELECT id FROM merchant_accounts WHERE status = 'ACTIVE' LIMIT 1", [], |r| r.get::<_, String>(0)) {
                input.merchant_account_id = id;
            }
        }
        let res = service.list_merchant_devices(conn, &input.merchant_account_id)?;
        Ok(res)
    })
    .map_err(|e| e.to_string())
}

// ================================================================================================
// TAURI COMMANDS
// ================================================================================================

#[tauri::command]
pub fn device_create_pairing_request(
    db: State<DatabaseManager>,
    input: CreatePairingRequestInput,
) -> Result<PairingRequestCreatedDto, String> {
    device_create_pairing_request_inner(&db, input)
}

#[tauri::command]
pub fn device_get_pairing_request(
    db: State<DatabaseManager>,
    pairing_request_id: String,
) -> Result<PairingRequestDto, String> {
    device_get_pairing_request_inner(&db, &pairing_request_id)
}

#[tauri::command]
pub fn device_approve_pairing_request(
    db: State<DatabaseManager>,
    input: ApprovePairingRequestInput,
) -> Result<PairingRequestDto, String> {
    device_approve_pairing_request_inner(&db, input)
}

#[tauri::command]
pub fn device_consume_pairing_request(
    db: State<DatabaseManager>,
    input: ConsumePairingRequestInput,
) -> Result<DeviceAccessEntitlementDto, String> {
    device_consume_pairing_request_inner(&db, input)
}

#[tauri::command]
pub fn device_revoke_pairing_request(
    db: State<DatabaseManager>,
    input: RevokePairingRequestInput,
) -> Result<(), String> {
    device_revoke_pairing_request_inner(&db, input)
}

#[tauri::command]
pub fn device_revoke_device(
    db: State<DatabaseManager>,
    input: RevokeDeviceInput,
) -> Result<(), String> {
    device_revoke_device_inner(&db, input)
}

#[tauri::command]
pub fn device_replace_device(
    db: State<DatabaseManager>,
    input: ReplaceDeviceInput,
) -> Result<DeviceAccessEntitlementDto, String> {
    device_replace_device_inner(&db, input)
}

#[tauri::command]
pub fn device_check_entitlement(
    db: State<DatabaseManager>,
    input: CheckDeviceEntitlementInput,
) -> Result<DeviceAccessEntitlementDto, String> {
    device_check_entitlement_inner(&db, input)
}

#[tauri::command]
pub fn device_list_merchant_devices(
    db: State<DatabaseManager>,
    input: ListMerchantDevicesInput,
) -> Result<Vec<DeviceWithEntitlementDto>, String> {
    device_list_merchant_devices_inner(&db, input)
}
