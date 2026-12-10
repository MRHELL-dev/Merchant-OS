/**
 * Cryptographic Licensing & Offline Activation IPC Service
 *
 * Provides typed operations for inspecting cryptographic license overview,
 * importing signed license tokens/grants, activating device seats offline,
 * revoking licenses, and verifying access decisions via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  LicenseOverviewDto,
  LicenseGrantDto,
  LicenseActivationDto,
  ImportLicenseInput,
  ActivateLicenseInput,
  RevokeLicenseInput,
  VerifyLicenseAccessInput,
  LicenseAccessDecisionDto,
} from "@merchant-os/shared";

/**
 * Parameters for querying license overview.
 */
export interface GetLicenseOverviewParams {
  merchantAccountId?: string | null;
  deviceId?: string | null;
}

/**
 * Retrieves cryptographic license overview, device seat usage, and activation state.
 */
export async function getLicenseOverview(
  merchantAccountId?: string | null,
  deviceId?: string | null
): Promise<LicenseOverviewDto>;
export async function getLicenseOverview(
  params?: GetLicenseOverviewParams
): Promise<LicenseOverviewDto>;
export async function getLicenseOverview(
  arg1?: string | null | GetLicenseOverviewParams,
  arg2?: string | null
): Promise<LicenseOverviewDto> {
  let merchantAccountId: string | null = null;
  let deviceId: string | null = null;

  if (arg1 && typeof arg1 === "object") {
    merchantAccountId = arg1.merchantAccountId ?? null;
    deviceId = arg1.deviceId ?? null;
  } else {
    merchantAccountId = arg1 ?? null;
    deviceId = arg2 ?? null;
  }

  return invoke<LicenseOverviewDto>("license_get_overview", {
    merchantAccountId,
    deviceId,
  });
}

/**
 * Imports and verifies a cryptographically signed license key or token.
 */
export async function importLicense(
  input: ImportLicenseInput
): Promise<LicenseGrantDto> {
  return invoke<LicenseGrantDto>("license_import", { input });
}

/**
 * Activates an authorized physical device seat against an imported license grant.
 */
export async function activateLicenseDevice(
  input: ActivateLicenseInput
): Promise<LicenseActivationDto> {
  return invoke<LicenseActivationDto>("license_activate_device", { input });
}

/**
 * Revokes an existing license grant.
 */
export async function revokeLicense(
  input: RevokeLicenseInput
): Promise<LicenseGrantDto> {
  return invoke<LicenseGrantDto>("license_revoke", { input });
}

/** Alias for revokeLicense */
export const revokeLicenseGrant = revokeLicense;

/**
 * Verifies whether the given device has valid, authorized cryptographic license access.
 */
export async function evaluateLicenseAccess(
  input: VerifyLicenseAccessInput
): Promise<LicenseAccessDecisionDto> {
  return invoke<LicenseAccessDecisionDto>("license_evaluate_access", { input });
}

/** Alias for evaluateLicenseAccess */
export const checkLicenseEntitlement = evaluateLicenseAccess;

export const licenseService = {
  getLicenseOverview,
  importLicense,
  activateLicenseDevice,
  revokeLicense,
  revokeLicenseGrant,
  evaluateLicenseAccess,
  checkLicenseEntitlement,
};

