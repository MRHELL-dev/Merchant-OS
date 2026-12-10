/**
 * Merchant OS 2.0 - Cryptographic License Key & Offline Activation Contracts
 */

// --- MERCHANT OS 2.0 — BUILD 05: LICENSE KEY & OFFLINE ACTIVATION CONTRACTS ---

export type LicenseStatus = "ACTIVE" | "EXPIRED" | "REVOKED";
export type DeviceBindingMode = "ACCOUNT_LEVEL" | "DEVICE_BOUND";
export type LicenseActivationStatus = "ACTIVE" | "REVOKED";

export interface LicenseGrantDto {
  id: string;
  merchantAccountId: string;
  subscriptionId: string;
  planCode: string;
  issuedAt: string;
  validFrom: string;
  expiresAt: string | null;
  deviceLimit: number;
  deviceBindingMode: DeviceBindingMode;
  status: LicenseStatus;
  payload: string;
  signature: string;
  licenseVersion: number;
  createdAt: string;
  updatedAt: string;
}

export interface LicenseActivationDto {
  id: string;
  licenseGrantId: string;
  merchantAccountId: string;
  deviceId: string;
  activatedAt: string;
  lastVerifiedAt: string;
  status: LicenseActivationStatus;
  createdAt: string;
  updatedAt: string;
}

export interface LicenseOverviewDto {
  merchantAccountId: string;
  hasLicense: boolean;
  license: LicenseGrantDto | null;
  activationsCount: number;
  deviceLimit: number;
  isExpired: boolean;
  isValid: boolean;
  currentDeviceActivated: boolean;
}

export interface ImportLicenseInput {
  sessionToken?: string;
  licenseTokenOrJson: string;
}

export interface ActivateLicenseInput {
  sessionToken?: string;
  licenseGrantId?: string;
  deviceId?: string;
}

export interface RevokeLicenseInput {
  sessionToken?: string;
  licenseGrantId: string;
  reason?: string;
}

export interface VerifyLicenseAccessInput {
  sessionToken?: string;
  deviceId?: string;
}

export interface LicenseAccessDecisionDto {
  allowed: boolean;
  reason?: string;
  merchantAccountId: string;
  deviceId?: string;
  licenseStatus?: LicenseStatus;
  seatsUsed: number;
  seatLimit: number;
}

