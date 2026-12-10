/**
 * Merchant OS 2.0 - Merchant Control Center & Platform Administration
 */

import type {
  CloudMerchantAccountStatus,
  CloudSubscriptionStatus,
  CloudMerchantAccountDto,
  CloudBusinessDto,
  CloudBusinessUserDto,
  CloudDeviceDto,
  CloudSubscriptionDto,
  CloudAuditLogDto,
} from "./cloud.js";

// ============================================================================
// BUILD 06B — Merchant Control Center Platform Administration Contracts
// ============================================================================

export type PlatformAdminRole = "PLATFORM_ADMIN" | "PLATFORM_SUPPORT";
export type PlatformAdminStatus = "ACTIVE" | "SUSPENDED";
export type PlatformAdminSessionStatus = "ACTIVE" | "EXPIRED" | "REVOKED";

export interface PlatformAdminDto {
  id: string;
  username: string;
  fullName: string;
  role: PlatformAdminRole;
  status: PlatformAdminStatus;
  createdAt: string;
  updatedAt: string;
}

export type PlatformAdmin = PlatformAdminDto;

export interface PlatformAdminSessionDto {
  id: string;
  adminId: string;
  role: PlatformAdminRole;
  status: PlatformAdminSessionStatus;
  expiresAt: string;
  revokedAt?: string | null;
  createdAt: string;
  updatedAt: string;
}

export type PlatformAdminSession = PlatformAdminSessionDto;

export interface BootstrapPlatformAdminInput {
  username: string;
  password: string;
  fullName?: string;
}

export interface PlatformShopInfoDto {
  id: string;
  merchantAccountId: string;
  name: string;
  address?: string | null;
  phone?: string | null;
  status: string;
  createdAt: string;
  updatedAt: string;
}

export interface PlatformAdminLoginInput {
  username: string;
  password: string;
}

export interface PlatformAdminPreAuthResponse {
  authStatus: "MFA_REQUIRED";
  preauthToken: string;
  expiresInSeconds: number;
  allowedMethods: string[];
}

export interface TotpLoginInput {
  preauthToken: string;
  code: string;
}

export interface RecoveryCompleteResponse {
  authStatus: "MFA_ENROLLMENT_REQUIRED";
  recoveryMfaToken: string;
  expiresInSeconds: number;
  allowedEnrollmentMethods: string[];
  message: string;
}

export interface PlatformAdminLoginResponse {
  token: string;
  admin: PlatformAdminDto;
  session: PlatformAdminSessionDto;
}

export interface PlatformAdminMeResponse {
  admin: PlatformAdminDto;
  session: PlatformAdminSessionDto;
}

export interface ControlCenterDashboardDto {
  totalMerchantAccounts: number;
  activeMerchantAccounts: number;
  suspendedMerchantAccounts: number;
  totalBusinesses: number;
  totalUsers: number;
  activeDevices: number;
  revokedDevices: number;
  activeSubscriptions: number;
  expiredSubscriptions: number;
}

export interface MerchantDirectoryItemDto {
  merchantAccountId: string;
  businessName: string;
  accountStatus: CloudMerchantAccountStatus;
  subscriptionPlan: string;
  subscriptionStatus: CloudSubscriptionStatus | "NONE";
  usersCount: number;
  devicesCount: number;
  lastActivity: string | null;
  createdAt: string;
  ownerName?: string | null;
  mobileNumber?: string | null;
  shopAddress?: string | null;
  subscriptionStartedAt?: string | null;
  subscriptionExpiresAt?: string | null;
  isTrial?: boolean;
  isLegacy?: boolean;
}

export interface MerchantDirectoryQueryInput {
  search?: string | null;
  status?: CloudMerchantAccountStatus | null;
  subscriptionStatus?: string | null;
  sortBy?: "createdAt" | "businessName" | "accountStatus" | null;
  sortOrder?: "asc" | "desc" | null;
  page?: number;
  pageSize?: number;
}

export interface MerchantDirectoryResponse {
  items: MerchantDirectoryItemDto[];
  totalCount: number;
  page: number;
  pageSize: number;
  totalPages: number;
}

export interface MerchantDetailDto {
  account: CloudMerchantAccountDto;
  businesses: CloudBusinessDto[];
  users: CloudBusinessUserDto[];
  devices: CloudDeviceDto[];
  subscription: CloudSubscriptionDto | null;
  recentActivity: CloudAuditLogDto[];
  shopInfo?: PlatformShopInfoDto | null;
}

export interface UpdateMerchantAccountStatusInput {
  status: "ACTIVE" | "SUSPENDED";
  reason?: string;
}

export interface ControlCenterAuditQueryInput {
  merchantAccountId?: string | null;
  action?: string | null;
  limit?: number;
  offset?: number;
}

export interface ControlCenterAuditResponse {
  logs: CloudAuditLogDto[];
  totalCount: number;
}

