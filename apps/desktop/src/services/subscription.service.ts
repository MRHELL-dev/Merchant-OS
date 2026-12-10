/**
 * Subscription & Entitlement IPC Service
 *
 * Provides typed operations for inspecting subscription plans and overview,
 * creating and activating subscriptions, starting trials, cancelling subscriptions,
 * and evaluating account entitlements via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  SubscriptionOverviewDto,
  SubscriptionPlanDto,
  SubscriptionDto,
  CreateSubscriptionInput,
  ActivateSubscriptionInput,
  StartTrialInput,
  CancelSubscriptionInput,
  EvaluateAccessInput,
  AccessEvaluationResultDto,
} from "@merchant-os/shared";

/**
 * Retrieves the comprehensive subscription and entitlement overview for a merchant account.
 */
export async function getSubscriptionOverview(
  merchantAccountId: string = ""
): Promise<SubscriptionOverviewDto> {
  return invoke<SubscriptionOverviewDto>("subscription_get_overview", {
    merchantAccountId,
  });
}

/**
 * Retrieves the list of available subscription plans.
 */
export async function listSubscriptionPlans(
  onlyActive: boolean = true
): Promise<SubscriptionPlanDto[]> {
  return invoke<SubscriptionPlanDto[]>("subscription_list_plans", {
    onlyActive,
  });
}

/**
 * Creates a subscription for a merchant account.
 */
export async function createSubscription(
  input: CreateSubscriptionInput
): Promise<SubscriptionDto> {
  return invoke<SubscriptionDto>("subscription_create", { input });
}

/**
 * Activates a subscription plan for a merchant account.
 */
export async function activateSubscription(
  input: ActivateSubscriptionInput
): Promise<SubscriptionDto> {
  return invoke<SubscriptionDto>("subscription_activate", { input });
}

/**
 * Activates an evaluation trial period for a merchant account.
 */
export async function startSubscriptionTrial(
  input: StartTrialInput
): Promise<SubscriptionDto> {
  return invoke<SubscriptionDto>("subscription_start_trial", { input });
}

/**
 * Cancels the active subscription for a merchant account, revoking entitlement.
 */
export async function cancelSubscription(
  input: CancelSubscriptionInput
): Promise<SubscriptionDto> {
  return invoke<SubscriptionDto>("subscription_cancel", { input });
}

/**
 * Evaluates operational access entitlements for a given session and device.
 */
export async function evaluateSubscriptionAccess(
  input: EvaluateAccessInput
): Promise<AccessEvaluationResultDto> {
  return invoke<AccessEvaluationResultDto>("subscription_evaluate_access", { input });
}

/** Alias for evaluateSubscriptionAccess */
export const checkSubscriptionEntitlement = evaluateSubscriptionAccess;

export const subscriptionService = {
  getSubscriptionOverview,
  listSubscriptionPlans,
  createSubscription,
  activateSubscription,
  startSubscriptionTrial,
  cancelSubscription,
  evaluateSubscriptionAccess,
  checkSubscriptionEntitlement,
};

