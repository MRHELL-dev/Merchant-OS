/**
 * Device Identity IPC Service
 *
 * Provides typed operations for registering local devices, retrieving device identities,
 * listing devices bound to a merchant account, and updating device status via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  DeviceDto,
  RegisterDeviceInput,
  UpdateDeviceStatusInput,
} from "@merchant-os/shared";

/**
 * Registers a new physical device under the given merchant account.
 */
export async function registerDevice(input: RegisterDeviceInput): Promise<DeviceDto> {
  return invoke<DeviceDto>("identity_register_device", { input });
}

/**
 * Retrieves a registered device by its unique device ID.
 */
export async function getDevice(deviceId: string): Promise<DeviceDto> {
  return invoke<DeviceDto>("identity_get_device", { deviceId });
}

/**
 * Lists all registered devices associated with a merchant account.
 */
export async function listDevices(merchantAccountId: string): Promise<DeviceDto[]> {
  return invoke<DeviceDto[]>("identity_list_devices", { merchantAccountId });
}

/**
 * Updates the operational status (ACTIVE or REVOKED) of a registered device.
 */
export async function updateDeviceStatus(
  input: UpdateDeviceStatusInput
): Promise<DeviceDto> {
  return invoke<DeviceDto>("identity_update_device_status", { input });
}

export const deviceIdentityService = {
  registerDevice,
  getDevice,
  listDevices,
  updateDeviceStatus,
};

