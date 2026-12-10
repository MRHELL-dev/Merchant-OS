/**
 * Merchant OS 2.0 - Identity Foundation (Merchant Accounts, Businesses, Devices)
 */

// --- MERCHANT OS 2.0 — BUILD 01: IDENTITY FOUNDATION CONTRACTS ---

export type AccountStatus = "ACTIVE" | "SUSPENDED" | "CLOSED";
export type BusinessStatus = "ACTIVE" | "ARCHIVED";
export type BusinessUserRole = "OWNER" | "EMPLOYEE";
export type BusinessUserStatus = "ACTIVE" | "DISABLED";
export type DeviceType = "DESKTOP" | "MOBILE" | "TABLET";
export type DeviceStatus = "ACTIVE" | "REVOKED";

export interface MerchantAccountDto {
  id: string;
  mobileNumber: string;
  mobileVerified: boolean;
  status: AccountStatus;
  createdAt: string;
  updatedAt: string;
}

export interface CreateMerchantAccountInput {
  mobileNumber: string;
  accountId?: string;
}

export interface UpdateAccountStatusInput {
  accountId: string;
  status: AccountStatus;
}

export interface BusinessIdentityDto {
  id: string;
  merchantAccountId: string;
  name: string;
  phone: string;
  address: string;
  status: BusinessStatus;
  createdAt: string;
  updatedAt: string;
}

export interface CreateBusinessIdentityInput {
  merchantAccountId: string;
  name: string;
  phone: string;
  address: string;
  businessId?: string;
}

export interface UpdateBusinessStatusInput {
  businessId: string;
  status: BusinessStatus;
}

export interface BusinessUserDto {
  id: string;
  userId: string;
  businessId: string;
  role: BusinessUserRole;
  status: BusinessUserStatus;
  createdAt: string;
  updatedAt: string;
}

export interface AssignBusinessUserInput {
  businessId: string;
  userId: string;
  role: BusinessUserRole;
}

export interface UpdateBusinessUserStatusInput {
  businessId: string;
  userId: string;
  status: BusinessUserStatus;
}

export interface DeviceDto {
  id: string;
  merchantAccountId: string;
  deviceType: DeviceType;
  deviceName: string;
  status: DeviceStatus;
  registeredAt: string;
  lastSeenAt: string;
}

export interface RegisterDeviceInput {
  merchantAccountId: string;
  deviceType: DeviceType;
  deviceName: string;
  deviceId?: string;
}

export interface UpdateDeviceStatusInput {
  deviceId: string;
  status: DeviceStatus;
}

export interface UpdateDeviceLastSeenInput {
  deviceId: string;
}

