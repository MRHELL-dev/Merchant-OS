/**
 * Device Pairing & Authorization IPC Service
 *
 * Provides typed operations for initiating device pairing, approving or consuming
 * cryptographic pairing challenges, inspecting entitlements, and revoking authorizations via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  CreatePairingRequestInput,
  PairingRequestCreatedDto,
  PairingRequestDto,
  ApprovePairingRequestInput,
  ConsumePairingRequestInput,
  RevokePairingRequestInput,
  DeviceAccessEntitlementDto,
  DeviceWithEntitlementDto,
  RevokeDeviceInput,
  CheckDeviceEntitlementInput,
  ListMerchantDevicesInput,
} from "@merchant-os/shared";

/**
 * Initiates a new cryptographic device pairing challenge with a PIN and QR payload.
 */
export async function createPairingRequest(
  input: CreatePairingRequestInput
): Promise<PairingRequestCreatedDto> {
  return invoke<PairingRequestCreatedDto>("device_create_pairing_request", { input });
}

/**
 * Retrieves the status and metadata of an existing pairing request.
 */
export async function getPairingRequest(
  pairingRequestId: string
): Promise<PairingRequestDto> {
  return invoke<PairingRequestDto>("device_get_pairing_request", { pairingRequestId });
}

/**
 * Approves a pending device pairing request using an administrative session token and PIN.
 */
export async function approvePairingRequest(
  input: ApprovePairingRequestInput
): Promise<PairingRequestDto> {
  return invoke<PairingRequestDto>("device_approve_pairing_request", { input });
}

/**
 * Consumes an approved pairing request on the target device to establish session entitlement.
 */
export async function consumePairingRequest(
  input: ConsumePairingRequestInput
): Promise<DeviceAccessEntitlementDto> {
  return invoke<DeviceAccessEntitlementDto>("device_consume_pairing_request", { input });
}

/**
 * Revokes an unconsumed pairing request before it expires.
 */
export async function revokePairingRequest(
  input: RevokePairingRequestInput
): Promise<void> {
  return invoke<void>("device_revoke_pairing_request", { input });
}

/**
 * Revokes device authorization, terminating active access entitlements on the device.
 */
export async function revokeDevice(input: RevokeDeviceInput): Promise<void> {
  return invoke<void>("device_revoke_device", { input });
}

/**
 * Validates active device authorization entitlement for a given merchant account.
 */
export async function checkDeviceEntitlement(
  input: CheckDeviceEntitlementInput
): Promise<DeviceAccessEntitlementDto> {
  return invoke<DeviceAccessEntitlementDto>("device_check_entitlement", { input });
}

/**
 * Lists all devices and their authorization entitlement statuses for a merchant account.
 */
export async function listMerchantDevices(
  input: ListMerchantDevicesInput
): Promise<DeviceWithEntitlementDto[]> {
  return invoke<DeviceWithEntitlementDto[]>("device_list_merchant_devices", { input });
}

export const devicePairingService = {
  createPairingRequest,
  getPairingRequest,
  approvePairingRequest,
  consumePairingRequest,
  revokePairingRequest,
  revokeDevice,
  checkDeviceEntitlement,
  listMerchantDevices,
};

