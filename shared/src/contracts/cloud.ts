/**
 * Merchant OS 2.0 - Cloud Account, Production Infrastructure, & Device Enrollment
 */

// ============================================================================
// BUILD 06A — Cloud Account Backend Foundation Contracts
// ============================================================================

export type CloudMerchantAccountStatus = "ACTIVE" | "SUSPENDED" | "CLOSED";
export type CloudBusinessStatus = "ACTIVE" | "INACTIVE";
export type CloudUserRole = "OWNER" | "EMPLOYEE";
export type CloudBusinessUserStatus = "ACTIVE" | "DISABLED";
export type CloudDeviceType = "DESKTOP" | "TABLET" | "MOBILE" | "TERMINAL";
export type CloudDeviceStatus = "ACTIVE" | "REVOKED";
export type CloudSessionStatus = "ACTIVE" | "EXPIRED" | "REVOKED";
export type CloudSubscriptionStatus = "ACTIVE" | "TRIAL" | "EXPIRED" | "CANCELLED";

export interface CloudMerchantAccountDto {
  id: string;
  name?: string | null;
  status: CloudMerchantAccountStatus;
  createdAt: string;
  updatedAt: string;
}

export interface CloudBusinessDto {
  id: string;
  merchantAccountId: string;
  name: string;
  status: CloudBusinessStatus;
  createdAt: string;
  updatedAt: string;
}

export interface CloudBusinessUserDto {
  id: string;
  merchantAccountId: string;
  businessId: string;
  userId: string;
  role: CloudUserRole;
  status: CloudBusinessUserStatus;
  createdAt: string;
  updatedAt: string;
}

export interface CloudDeviceDto {
  id: string;
  merchantAccountId: string;
  deviceType: CloudDeviceType;
  deviceName: string;
  status: CloudDeviceStatus;
  lastAuthenticatedAt?: string | null;
  lastSeenAt?: string | null;
  publicKey?: string | null;
  deviceRole?: CloudUserRole | null;
  createdAt: string;
  updatedAt: string;
}

export interface CloudSessionDto {
  id: string;
  merchantAccountId: string;
  businessId: string;
  businessUserId: string;
  deviceId: string;
  role: CloudUserRole;
  status: CloudSessionStatus;
  expiresAt: string;
  revokedAt?: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface CloudSubscriptionDto {
  id: string;
  merchantAccountId: string;
  planCode: string;
  status: CloudSubscriptionStatus;
  startedAt: string;
  expiresAt?: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface CloudAuditLogDto {
  id: string;
  merchantAccountId: string;
  actorUserId?: string | null;
  deviceId?: string | null;
  action: string;
  entityType: string;
  entityId?: string | null;
  details?: string | null;
  ipAddress?: string | null;
  createdAt: string;
}

export interface CreateCloudSessionInput {
  merchantAccountId: string;
  businessId: string;
  userId: string;
  deviceId: string;
}

export interface CloudSessionAuthResponse {
  token: string;
  session: CloudSessionDto;
  user: CloudBusinessUserDto;
  device: CloudDeviceDto;
}

export interface CloudLogoutInput {
  token: string;
}

export interface CloudLogoutResponse {
  success: boolean;
  revokedAt: string;
}

export interface CloudMeResponse {
  merchantAccount: CloudMerchantAccountDto;
  business: CloudBusinessDto;
  businessUser: CloudBusinessUserDto;
  device: CloudDeviceDto;
  role: CloudUserRole;
}

export interface CloudAccountOverviewDto {
  merchantAccount: CloudMerchantAccountDto;
  businessesCount: number;
  devicesCount: number;
  usersCount: number;
}


// ================================================================================================
// MERCHANT OS 2.0 — BUILD 07: PRODUCTION CLOUD INFRASTRUCTURE CONTRACTS
// ================================================================================================

export type CloudEnvironment = "development" | "test" | "production";

export interface CloudServiceHealthDto {
  status: "LIVE" | "DEAD";
  uptimeSeconds: number;
  environment: CloudEnvironment;
  timestamp: string;
}

export interface CloudServiceReadinessDto {
  status: "READY" | "NOT_READY";
  database: "CONNECTED" | "DISCONNECTED";
  uptimeSeconds: number;
  timestamp: string;
  error?: string;
}

export interface CloudServiceVersionDto {
  status: "HEALTHY" | "DEGRADED";
  service: string;
  version: string;
  build: string;
  environment: CloudEnvironment;
  uptimeSeconds: number;
}

export interface CloudConfigSummaryDto {
  environment: CloudEnvironment;
  host: string;
  port: number;
  databasePath: string;
  allowedOrigins: string[];
  maxRequestBodySizeBytes: number;
  requestTimeoutMs: number;
  logLevel: string;
}


// ================================================================================================
// MERCHANT OS 2.0 — STAGE 2.3A: CLOUD DEVICE ENROLLMENT & PAIRING FOUNDATION CONTRACTS
// ================================================================================================

export type CloudBootstrapChallengeStatus = "PENDING" | "CONSUMED" | "EXPIRED" | "REVOKED";
export type CloudPairingChallengeStatus = "PENDING" | "APPROVED" | "CONSUMED" | "EXPIRED" | "REVOKED";
export type CloudAuthChallengeStatus = "PENDING" | "CONSUMED" | "EXPIRED";

export interface CloudBootstrapChallengeDto {
  id: string;
  merchantAccountId: string;
  businessId: string;
  ownerUserId: string;
  tokenHash: string;
  salt: string;
  status: CloudBootstrapChallengeStatus;
  expiresAt: string;
  consumedAt?: string | null;
  consumedDeviceId?: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface CloudPairingChallengeDto {
  id: string;
  merchantAccountId: string;
  pairingPinHash: string;
  pairingTokenHash: string;
  salt: string;
  targetDeviceName: string;
  targetDeviceType: CloudDeviceType;
  status: CloudPairingChallengeStatus;
  attempts: number;
  maxAttempts: number;
  expiresAt: string;
  approvedByUserId?: string | null;
  approvedAt?: string | null;
  consumedDeviceId?: string | null;
  consumedAt?: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface CloudAuthChallengeDto {
  id: string;
  challenge: string;
  merchantAccountId: string;
  deviceId: string;
  userId: string;
  status: CloudAuthChallengeStatus;
  expiresAt: string;
  consumedAt?: string | null;
  createdAt: string;
}

export interface ClaimBootstrapInput {
  token: string;
  merchantAccountId?: string | null;
  deviceName: string;
  deviceType: CloudDeviceType;
  publicKey: string;
}

export interface ClaimBootstrapResponse {
  device: CloudDeviceDto;
  merchantAccount: CloudMerchantAccountDto;
  business: CloudBusinessDto;
  ownerUserId: string;
}

export interface IssueBootstrapChallengeInput {
  durationSeconds?: number | null;
}

export interface IssueBootstrapChallengeResponse {
  challenge: CloudBootstrapChallengeDto;
  bootstrapToken: string;
}

export interface CloudPairingRequestInput {
  merchantAccountId: string;
  deviceName: string;
  deviceType?: CloudDeviceType;
}

export interface CloudPairingRequestResponse {
  pairingChallengeId: string;
  pairingPin: string;
  pairingToken: string;
  expiresAt: string;
}

export interface CloudPairingApproveInput {
  pairingChallengeId: string;
  pairingPin: string;
}

export interface CloudPairingApproveResponse {
  success: boolean;
  pairingChallengeId: string;
  status: CloudPairingChallengeStatus;
  approvedAt: string;
}

export interface CloudPairingClaimInput {
  pairingChallengeId: string;
  pairingToken: string;
  publicKey: string;
}

export interface CloudPairingClaimResponse {
  device: CloudDeviceDto;
  merchantAccount: CloudMerchantAccountDto;
  business: CloudBusinessDto;
}

export interface CloudAuthChallengeRequestInput {
  merchantAccountId: string;
  deviceId: string;
  userId: string;
}

export interface CloudAuthChallengeResponse {
  challenge: string;
  expiresAt: string;
}

export interface CloudVerifyChallengeInput {
  merchantAccountId: string;
  deviceId: string;
  challenge: string;
  timestamp: string;
  signature: string;
  userId: string;
}

export interface CloudRevokeDeviceInput {
  deviceId: string;
  reason?: string | null;
}

export interface CloudRevokeDeviceResponse {
  success: boolean;
  deviceId: string;
  revokedAt: string;
}
