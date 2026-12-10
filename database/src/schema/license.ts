import { sqliteTable, text, integer, index, unique } from "drizzle-orm/sqlite-core";
import { merchantAccounts, devices } from "./identity.js";
import { subscriptions } from "./subscription.js";

export const licenseGrants = sqliteTable("license_grants", {
  id: text("id").primaryKey(),
  merchantAccountId: text("merchant_account_id").notNull().references(() => merchantAccounts.id, { onDelete: "restrict" }),
  subscriptionId: text("subscription_id").notNull().references(() => subscriptions.id, { onDelete: "restrict" }),
  planCode: text("plan_code").notNull(),
  issuedAt: text("issued_at").notNull(),
  validFrom: text("valid_from").notNull(),
  expiresAt: text("expires_at"),
  deviceLimit: integer("device_limit").notNull().default(1),
  deviceBindingMode: text("device_binding_mode").notNull().default("ACCOUNT_LEVEL"), // 'ACCOUNT_LEVEL' | 'DEVICE_BOUND'
  status: text("status").notNull().default("ACTIVE"), // 'ACTIVE' | 'EXPIRED' | 'REVOKED'
  payload: text("payload").notNull(),
  signature: text("signature").notNull(),
  licenseVersion: integer("license_version").notNull().default(1),
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  index("idx_license_grants_account_status").on(table.merchantAccountId, table.status),
  index("idx_license_grants_subscription").on(table.subscriptionId),
  index("idx_license_grants_status_expires").on(table.status, table.expiresAt),
]);

export const licenseActivations = sqliteTable("license_activations", {
  id: text("id").primaryKey(),
  licenseGrantId: text("license_grant_id").notNull().references(() => licenseGrants.id, { onDelete: "restrict" }),
  merchantAccountId: text("merchant_account_id").notNull().references(() => merchantAccounts.id, { onDelete: "restrict" }),
  deviceId: text("device_id").notNull().references(() => devices.id, { onDelete: "restrict" }),
  activatedAt: text("activated_at").notNull(),
  lastVerifiedAt: text("last_verified_at").notNull(),
  status: text("status").notNull().default("ACTIVE"), // 'ACTIVE' | 'REVOKED'
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  unique("unique_license_device").on(table.licenseGrantId, table.deviceId),
  index("idx_license_activations_grant").on(table.licenseGrantId, table.status),
  index("idx_license_activations_device").on(table.deviceId),
  index("idx_license_activations_account").on(table.merchantAccountId),
]);

export type LicenseGrantRecord = typeof licenseGrants.$inferSelect;
export type NewLicenseGrantRecord = typeof licenseGrants.$inferInsert;
export type LicenseActivationRecord = typeof licenseActivations.$inferSelect;
export type NewLicenseActivationRecord = typeof licenseActivations.$inferInsert;
