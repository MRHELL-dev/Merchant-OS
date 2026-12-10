/**
 * Merchant OS 2.0 - Device Authorization, Pairing, & Entitlements
 */

import type { DeviceType, DeviceStatus } from "./identity.js";

// --- MERCHANT OS 2.0 — BUILD 03: DEVICE AUTHORIZATION & ENTITLEMENT FOUNDATION CONTRACTS ---

export type PairingRequestStatus = "PENDING" | "APPROVED" | "CONSUMED" | "EXPIRED" | "REVOKED";
export type DeviceEntitlementState = "ACTIVE" | "REVOKED" | "EXPIRED";
export type DeviceEntitlementSource = "DEVICE_AUTHORIZATION";

export interface CreatePairingRequestInput {
  merchantAccountId: string;
  targetDeviceName: string;
  targetDeviceType: DeviceType;
  targetDeviceFingerprint?: string;
}

export interface PairingRequestCreatedDto {
  pairingRequestId: string;
  merchantAccountId: string;
  pairingPin: string;
  pairingToken: string;
  qrPayload: string;
  expiresAt: string;
  targetDeviceName: string;
  targetDeviceType: DeviceType;
}

export interface PairingRequestDto {
  id: string;
  merchantAccountId: string;
  targetDeviceName: string;
  targetDeviceType: DeviceType;
  targetDeviceFingerprint: string | null;
  status: PairingRequestStatus;
  attempts: number;
  maxAttempts: number;
  expiresAt: string;
  approvedByUserId: string | null;
  approvedAt: string | null;
  consumedDeviceId: string | null;
  consumedAt: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface ApprovePairingRequestInput {
  sessionToken: string;
  pairingRequestId: string;
  pairingPin?: string;
}

export interface ConsumePairingRequestInput {
  pairingRequestId: string;
  pairingToken: string;
}

export interface RevokePairingRequestInput {
  sessionToken: string;
  pairingRequestId: string;
}

export interface DeviceAccessEntitlementDto {
  id: string;
  merchantAccountId: string;
  deviceId: string;
  state: DeviceEntitlementState;
  source: DeviceEntitlementSource;
  issuedAt: string;
  expiresAt: string | null;
  revokedAt: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface DeviceWithEntitlementDto {
  id: string;
  merchantAccountId: string;
  deviceType: DeviceType;
  deviceName: string;
  status: DeviceStatus;
  registeredAt: string;
  lastSeenAt: string;
  entitlementState: DeviceEntitlementState;
  entitlementSource: DeviceEntitlementSource;
}

export interface RevokeDeviceInput {
  sessionToken: string;
  deviceId: string;
}

export interface CheckDeviceEntitlementInput {
  merchantAccountId: string;
  deviceId: string;
}

export interface ListMerchantDevicesInput {
  merchantAccountId: string;
}


