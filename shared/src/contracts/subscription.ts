/**
 * Merchant OS 2.0 - Subscription Plans & Account Entitlements
 */

import type { DeviceStatus } from "./identity.js";
import type { DeviceEntitlementState } from "./device_auth.js";

// --- MERCHANT OS 2.0 — BUILD 04: SUBSCRIPTION & ENTITLEMENT FOUNDATION CONTRACTS ---

export type SubscriptionPlanCode = "FREE" | "TRIAL" | "BASIC" | "PRO" | "BUSINESS" | "LEGACY_ACCESS" | string;
export type SubscriptionStatus = "TRIAL" | "ACTIVE" | "EXPIRED" | "CANCELLED";
export type AccountEntitlementState = "ACTIVE" | "EXPIRED" | "REVOKED";
export type AccountEntitlementSource = "SUBSCRIPTION" | "LEGACY_ACCESS" | "ADMIN_GRANT";

export interface SubscriptionPlanDto {
  id: string;
  code: SubscriptionPlanCode;
  name: string;
  description: string | null;
  isActive: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface SubscriptionDto {
  id: string;
  merchantAccountId: string;
  planId: string;
  planCode?: SubscriptionPlanCode;
  planName?: string;
  status: SubscriptionStatus;
  startedAt: string;
  expiresAt: string | null;
  cancelledAt: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface MerchantAccountEntitlementDto {
  id: string;
  merchantAccountId: string;
  subscriptionId: string | null;
  state: AccountEntitlementState;
  source: AccountEntitlementSource;
  grantedAt: string;
  expiresAt: string | null;
  revokedAt: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface SubscriptionOverviewDto {
  merchantAccountId: string;
  plan: SubscriptionPlanDto | null;
  subscription: SubscriptionDto | null;
  accountEntitlement: MerchantAccountEntitlementDto | null;
  effectiveSubscriptionStatus: SubscriptionStatus | "NONE";
  effectiveEntitlementState: AccountEntitlementState | "INACTIVE";
  canAccess: boolean;
  isTrialEligible?: boolean;
}

export interface CreateSubscriptionPlanInput {
  code: string;
  name: string;
  description?: string;
  isActive?: boolean;
}

export interface CreateSubscriptionInput {
  sessionToken: string;
  merchantAccountId?: string;
  planCodeOrId: string;
  durationDays?: number;
}

export interface ActivateSubscriptionInput {
  sessionToken: string;
  merchantAccountId?: string;
  planCodeOrId: string;
  durationDays?: number;
}

export interface StartTrialInput {
  sessionToken: string;
  merchantAccountId?: string;
  durationDays?: number; // defaults to e.g. 14 days
}

export interface CancelSubscriptionInput {
  sessionToken: string;
  merchantAccountId?: string;
  reason?: string;
}

export interface EvaluateAccessInput {
  sessionToken: string;
  deviceId?: string;
}

export interface AccessEvaluationResultDto {
  allowed: boolean;
  reason?: string;
  merchantAccountId: string;
  deviceId?: string;
  subscriptionStatus?: SubscriptionStatus;
  accountEntitlementState?: AccountEntitlementState;
  deviceStatus?: DeviceStatus;
  deviceEntitlementState?: DeviceEntitlementState;
  clockWarning?: string;
}

