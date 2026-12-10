use std::sync::Arc;
use tauri::State;

use crate::keystore::models::DeviceKeystoreStatusDto;
use crate::keystore::service::DeviceKeystore;

// ================================================================================================
// TESTABLE INNER FUNCTIONS
// ================================================================================================

pub fn keystore_get_status_inner(keystore: &DeviceKeystore) -> DeviceKeystoreStatusDto {
    keystore.get_status()
}

pub fn keystore_has_device_identity_inner(keystore: &DeviceKeystore) -> bool {
    keystore.has_enrolled_identity()
}

pub fn keystore_get_device_public_key_inner(keystore: &DeviceKeystore) -> Option<String> {
    keystore
        .get_device_identity_info()
        .ok()
        .flatten()
        .map(|m| m.public_key_hex)
}

// ================================================================================================
// TAURI IPC COMMANDS (Strict Boundary: NEVER expose private signing key to frontend)
// ================================================================================================

#[tauri::command]
pub fn keystore_get_status(
    keystore: State<'_, Arc<DeviceKeystore>>,
) -> Result<DeviceKeystoreStatusDto, String> {
    Ok(keystore_get_status_inner(&keystore))
}

#[tauri::command]
pub fn keystore_has_device_identity(
    keystore: State<'_, Arc<DeviceKeystore>>,
) -> Result<bool, String> {
    Ok(keystore_has_device_identity_inner(&keystore))
}

#[tauri::command]
pub fn keystore_get_device_public_key(
    keystore: State<'_, Arc<DeviceKeystore>>,
) -> Result<Option<String>, String> {
    Ok(keystore_get_device_public_key_inner(&keystore))
}

