/**
 * Core Authentication & User Session IPC Service
 *
 * Provides typed operations for local user authentication, first-run administrator
 * bootstrapping, session termination, and active permission inspection via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  AuthStateDto,
  AuthenticatedIdentity,
  CreateInitialAdminInput,
  LoginInput,
  OtpRequestInput,
  OtpRequestResultDto,
  VerifyOtpInput,
  AuthenticatedIdentityContextDto,
  ValidateSessionInput,
  RevokeSessionInput,
} from "@merchant-os/shared";

/**
 * Retrieves the current authentication lifecycle state and the authenticated session,
 * identifying whether first-run administrator setup is required.
 */
export async function getAuthState(): Promise<AuthStateDto> {
  return invoke<AuthStateDto>("get_auth_state");
}

/**
 * Retrieves the list of permission keys granted to the currently authenticated session user.
 */
export async function getCurrentUserPermissions(): Promise<string[]> {
  return invoke<string[]>("get_current_user_permissions");
}

/**
 * Bootstraps the initial administrator account during the first-run onboarding sequence.
 */
export async function createInitialAdmin(
  input: CreateInitialAdminInput
): Promise<AuthenticatedIdentity> {
  return invoke<AuthenticatedIdentity>("create_initial_admin", { input });
}

/**
 * Authenticates an existing merchant employee or administrator account with credentials.
 */
export async function login(input: LoginInput): Promise<AuthenticatedIdentity> {
  return invoke<AuthenticatedIdentity>("login", { input });
}

/**
 * Terminates the active local session and invalidates in-memory identity tokens.
 */
export async function logout(): Promise<void> {
  return invoke<void>("logout");
}

/**
 * Requests a one-time password (OTP) sent to the merchant's mobile number.
 */
export async function requestOtp(input: OtpRequestInput): Promise<OtpRequestResultDto> {
  return invoke<OtpRequestResultDto>("auth_request_otp", { input });
}

/**
 * Verifies a 6-digit OTP code, resolving the merchant device and establishing an authenticated session.
 */
export async function verifyOtp(input: VerifyOtpInput): Promise<AuthenticatedIdentityContextDto> {
  return invoke<AuthenticatedIdentityContextDto>("auth_verify_otp", { input });
}

/**
 * Validates an active session token and refreshes the authenticated identity context.
 */
export async function validateSession(input: ValidateSessionInput): Promise<AuthenticatedIdentityContextDto> {
  return invoke<AuthenticatedIdentityContextDto>("auth_validate_session", { input });
}

/**
 * Revokes an authenticated session non-destructively.
 */
export async function revokeSession(input: RevokeSessionInput): Promise<void> {
  return invoke<void>("auth_revoke_session", { input });
}

export const authService = {
  getAuthState,
  getCurrentUserPermissions,
  createInitialAdmin,
  login,
  logout,
  requestOtp,
  verifyOtp,
  validateSession,
  revokeSession,
};

