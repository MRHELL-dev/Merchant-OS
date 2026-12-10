/**
 * Platform Administration & Merchant Control Center IPC Service
 *
 * Provides typed operations for platform admin authentication, global dashboard telemetry,
 * merchant directory querying, detailed account inspection, status management (activation/suspension),
 * and platform audit log retrieval via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  PlatformAdminLoginInput,
  PlatformAdminPreAuthResponse,
  TotpLoginInput,
  PlatformAdminLoginResponse,
  ControlCenterDashboardDto,
  MerchantDirectoryQueryInput,
  MerchantDirectoryResponse,
  MerchantDetailDto,
  UpdateMerchantAccountStatusInput,
  CloudMerchantAccountDto,
  ControlCenterAuditQueryInput,
  ControlCenterAuditResponse,
} from "@merchant-os/shared";

/**
 * Checks whether any platform administrator exists in the database.
 */
export async function hasAdmin(): Promise<boolean> {
  return invoke<boolean>("control_center_has_admin");
}

/**
 * Stage A: Verifies platform administrator username and password, returning a restricted
 * pre-authentication challenge token. Never issues a full session on password alone.
 */
export async function login(
  input: PlatformAdminLoginInput
): Promise<PlatformAdminPreAuthResponse> {
  return invoke<PlatformAdminPreAuthResponse>("control_center_login", { input });
}

/**
 * Stage B: Completes mandatory TOTP MFA verification using a password-authenticated
 * pre-authentication challenge token and 6-digit OTP code.
 */
export async function totpLogin(
  input: TotpLoginInput
): Promise<PlatformAdminLoginResponse> {
  return invoke<PlatformAdminLoginResponse>("control_center_totp_login", { input });
}

/**
 * Terminates the active platform administrator session.
 */
export async function logout(token: string): Promise<void> {
  return invoke<void>("control_center_logout", { token });
}

/**
 * Retrieves aggregate platform metrics (merchants, businesses, users, devices, subscriptions).
 */
export async function getDashboard(
  token: string
): Promise<ControlCenterDashboardDto> {
  return invoke<ControlCenterDashboardDto>("control_center_get_dashboard", {
    token,
  });
}

/**
 * Retrieves a paginated, filterable, and searchable list of registered merchant accounts.
 */
export async function listMerchants(
  token: string,
  query: MerchantDirectoryQueryInput
): Promise<MerchantDirectoryResponse> {
  return invoke<MerchantDirectoryResponse>("control_center_list_merchants", {
    token,
    query,
  });
}

/**
 * Retrieves detailed profile, businesses, staff, devices, subscription, and recent activity
 * for a specific merchant account.
 */
export async function getMerchantDetail(
  token: string,
  merchantAccountId: string
): Promise<MerchantDetailDto> {
  return invoke<MerchantDetailDto>("control_center_get_merchant_detail", {
    token,
    merchantAccountId,
  });
}

/**
 * Updates the operational status (ACTIVE or SUSPENDED) of a merchant account.
 * Requires PLATFORM_ADMIN role permissions.
 */
export async function updateMerchantStatus(
  token: string,
  merchantAccountId: string,
  input: UpdateMerchantAccountStatusInput
): Promise<CloudMerchantAccountDto> {
  return invoke<CloudMerchantAccountDto>(
    "control_center_update_merchant_status",
    {
      token,
      merchantAccountId,
      input,
    }
  );
}

/**
 * Retrieves paginated platform audit logs recording administrative and lifecycle events.
 */
export async function listAuditLogs(
  token: string,
  query: ControlCenterAuditQueryInput
): Promise<ControlCenterAuditResponse> {
  return invoke<ControlCenterAuditResponse>("control_center_list_audit_logs", {
    token,
    query,
  });
}

export const controlCenterService = {
  hasAdmin,
  login,
  totpLogin,
  logout,
  getDashboard,
  listMerchants,
  getMerchantDetail,
  updateMerchantStatus,
  listAuditLogs,
};

