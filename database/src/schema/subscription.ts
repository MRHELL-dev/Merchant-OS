import { sqliteTable, text, integer, index } from "drizzle-orm/sqlite-core";
import { merchantAccounts } from "./identity.js";

export const subscriptionPlans = sqliteTable("subscription_plans", {
  id: text("id").primaryKey(),
  code: text("code").notNull().unique(), // 'FREE' | 'TRIAL' | 'BASIC' | 'PRO' | 'BUSINESS' | 'LEGACY_ACCESS'
  name: text("name").notNull(),
  description: text("description"),
  isActive: integer("is_active").notNull().default(1),
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  index("idx_subscription_plans_code").on(table.code),
  index("idx_subscription_plans_active").on(table.isActive),
]);

export const subscriptions = sqliteTable("subscriptions", {
  id: text("id").primaryKey(),
  merchantAccountId: text("merchant_account_id").notNull().references(() => merchantAccounts.id, { onDelete: "restrict" }),
  planId: text("plan_id").notNull().references(() => subscriptionPlans.id, { onDelete: "restrict" }),
  status: text("status").notNull().default("ACTIVE"), // 'TRIAL' | 'ACTIVE' | 'EXPIRED' | 'CANCELLED'
  startedAt: text("started_at").notNull(),
  expiresAt: text("expires_at"),
  cancelledAt: text("cancelled_at"),
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  index("idx_subscriptions_account").on(table.merchantAccountId, table.status),
  index("idx_subscriptions_plan").on(table.planId),
  index("idx_subscriptions_status_expires").on(table.status, table.expiresAt),
]);

export const merchantAccountEntitlements = sqliteTable("merchant_account_entitlements", {
  id: text("id").primaryKey(),
  merchantAccountId: text("merchant_account_id").notNull().references(() => merchantAccounts.id, { onDelete: "restrict" }),
  subscriptionId: text("subscription_id").references(() => subscriptions.id, { onDelete: "restrict" }),
  state: text("state").notNull().default("ACTIVE"), // 'ACTIVE' | 'EXPIRED' | 'REVOKED'
  source: text("source").notNull().default("SUBSCRIPTION"), // 'SUBSCRIPTION' | 'LEGACY_ACCESS' | 'ADMIN_GRANT'
  grantedAt: text("granted_at").notNull(),
  expiresAt: text("expires_at"),
  revokedAt: text("revoked_at"),
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  index("idx_acct_entitlements_account_state").on(table.merchantAccountId, table.state),
  index("idx_acct_entitlements_state").on(table.state),
  index("idx_acct_entitlements_subscription").on(table.subscriptionId),
]);

export type SubscriptionPlanRecord = typeof subscriptionPlans.$inferSelect;
export type NewSubscriptionPlanRecord = typeof subscriptionPlans.$inferInsert;
export type SubscriptionRecord = typeof subscriptions.$inferSelect;
export type NewSubscriptionRecord = typeof subscriptions.$inferInsert;
export type MerchantAccountEntitlementRecord = typeof merchantAccountEntitlements.$inferSelect;
export type NewMerchantAccountEntitlementRecord = typeof merchantAccountEntitlements.$inferInsert;
