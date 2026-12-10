import { sqliteTable, text, integer, index, uniqueIndex } from "drizzle-orm/sqlite-core";

export const cloudMerchantAccounts = sqliteTable("cloud_merchant_accounts", {
  id: text("id").primaryKey(),
  name: text("name"),
  status: text("status").notNull().default("ACTIVE"), // 'ACTIVE' | 'SUSPENDED' | 'CLOSED'
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  index("idx_cloud_merchant_accounts_status").on(table.status),
]);

export const cloudBusinesses = sqliteTable("cloud_businesses", {
  id: text("id").primaryKey(),
  merchantAccountId: text("merchant_account_id").notNull().references(() => cloudMerchantAccounts.id, { onDelete: "cascade" }),
  name: text("name").notNull(),
  status: text("status").notNull().default("ACTIVE"), // 'ACTIVE' | 'INACTIVE'
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  index("idx_cloud_businesses_merchant").on(table.merchantAccountId),
  index("idx_cloud_businesses_status").on(table.status),
]);

export const cloudBusinessUsers = sqliteTable("cloud_business_users", {
  id: text("id").primaryKey(),
  merchantAccountId: text("merchant_account_id").notNull().references(() => cloudMerchantAccounts.id, { onDelete: "cascade" }),
  businessId: text("business_id").notNull().references(() => cloudBusinesses.id, { onDelete: "cascade" }),
  userId: text("user_id").notNull(),
  role: text("role").notNull().default("EMPLOYEE"), // 'OWNER' | 'EMPLOYEE'
  status: text("status").notNull().default("ACTIVE"), // 'ACTIVE' | 'DISABLED'
  passwordHash: text("password_hash"),
  failedAuthAttempts: integer("failed_auth_attempts").notNull().default(0),
  lockedUntil: text("locked_until"),
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  uniqueIndex("idx_cloud_business_users_membership").on(table.businessId, table.userId),
  index("idx_cloud_business_users_merchant").on(table.merchantAccountId),
  index("idx_cloud_business_users_lookup").on(table.merchantAccountId, table.userId),
  index("idx_cloud_business_users_role").on(table.role),
]);

export const cloudDevices = sqliteTable("cloud_devices", {
  id: text("id").primaryKey(),
  merchantAccountId: text("merchant_account_id").notNull().references(() => cloudMerchantAccounts.id, { onDelete: "cascade" }),
  deviceType: text("device_type").notNull().default("DESKTOP"), // 'DESKTOP' | 'TABLET' | 'MOBILE' | 'TERMINAL'
  deviceName: text("device_name").notNull(),
  status: text("status").notNull().default("ACTIVE"), // 'ACTIVE' | 'REVOKED'
  lastAuthenticatedAt: text("last_authenticated_at"),
  lastSeenAt: text("last_seen_at"),
  publicKey: text("public_key"),
  deviceRole: text("device_role"), // 'OWNER' | 'EMPLOYEE'
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  index("idx_cloud_devices_merchant").on(table.merchantAccountId),
  index("idx_cloud_devices_status").on(table.status),
  index("idx_cloud_devices_public_key").on(table.publicKey),
  index("idx_cloud_devices_role").on(table.deviceRole),
]);

export const cloudSessions = sqliteTable("cloud_sessions", {
  id: text("id").primaryKey(),
  sessionTokenHash: text("session_token_hash").notNull().unique(),
  merchantAccountId: text("merchant_account_id").notNull().references(() => cloudMerchantAccounts.id, { onDelete: "cascade" }),
  businessId: text("business_id").notNull().references(() => cloudBusinesses.id, { onDelete: "cascade" }),
  businessUserId: text("business_user_id").notNull().references(() => cloudBusinessUsers.id, { onDelete: "cascade" }),
  deviceId: text("device_id").notNull().references(() => cloudDevices.id, { onDelete: "cascade" }),
  role: text("role").notNull(), // 'OWNER' | 'EMPLOYEE'
  status: text("status").notNull().default("ACTIVE"), // 'ACTIVE' | 'EXPIRED' | 'REVOKED'
  expiresAt: text("expires_at").notNull(),
  revokedAt: text("revoked_at"),
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  index("idx_cloud_sessions_token_hash").on(table.sessionTokenHash),
  index("idx_cloud_sessions_merchant").on(table.merchantAccountId),
  index("idx_cloud_sessions_status").on(table.status),
  index("idx_cloud_sessions_device").on(table.deviceId),
]);

export const cloudSubscriptions = sqliteTable("cloud_subscriptions", {
  id: text("id").primaryKey(),
  merchantAccountId: text("merchant_account_id").notNull().references(() => cloudMerchantAccounts.id, { onDelete: "cascade" }),
  planCode: text("plan_code").notNull().default("PRO"),
  status: text("status").notNull().default("ACTIVE"), // 'ACTIVE' | 'TRIAL' | 'EXPIRED' | 'CANCELLED'
  startedAt: text("started_at").notNull(),
  expiresAt: text("expires_at"),
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  index("idx_cloud_subscriptions_merchant").on(table.merchantAccountId),
  index("idx_cloud_subscriptions_status").on(table.status),
]);

export const cloudAuditLogs = sqliteTable("cloud_audit_logs", {
  id: text("id").primaryKey(),
  merchantAccountId: text("merchant_account_id").notNull(),
  actorUserId: text("actor_user_id"),
  deviceId: text("device_id"),
  action: text("action").notNull(),
  entityType: text("entity_type").notNull(),
  entityId: text("entity_id"),
  details: text("details"),
  ipAddress: text("ip_address"),
  createdAt: text("created_at").notNull(),
}, (table) => [
  index("idx_cloud_audit_logs_merchant").on(table.merchantAccountId),
  index("idx_cloud_audit_logs_action").on(table.action),
  index("idx_cloud_audit_logs_created").on(table.createdAt),
]);

export const cloudBootstrapChallenges = sqliteTable("cloud_bootstrap_challenges", {
  id: text("id").primaryKey(),
  merchantAccountId: text("merchant_account_id").notNull().references(() => cloudMerchantAccounts.id, { onDelete: "cascade" }),
  businessId: text("business_id").notNull().references(() => cloudBusinesses.id, { onDelete: "cascade" }),
  ownerUserId: text("owner_user_id").notNull(),
  tokenHash: text("token_hash").notNull().unique(),
  salt: text("salt").notNull(),
  status: text("status").notNull().default("PENDING"), // 'PENDING' | 'CONSUMED' | 'EXPIRED' | 'REVOKED'
  expiresAt: text("expires_at").notNull(),
  consumedAt: text("consumed_at"),
  consumedDeviceId: text("consumed_device_id"),
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  index("idx_cloud_bootstrap_merchant").on(table.merchantAccountId),
  index("idx_cloud_bootstrap_status").on(table.status),
]);

export const cloudDevicePairingChallenges = sqliteTable("cloud_device_pairing_challenges", {
  id: text("id").primaryKey(),
  merchantAccountId: text("merchant_account_id").notNull().references(() => cloudMerchantAccounts.id, { onDelete: "cascade" }),
  pairingPinHash: text("pairing_pin_hash").notNull(),
  pairingTokenHash: text("pairing_token_hash").notNull().unique(),
  salt: text("salt").notNull(),
  targetDeviceName: text("target_device_name").notNull(),
  targetDeviceType: text("target_device_type").notNull().default("DESKTOP"), // 'DESKTOP' | 'TABLET' | 'MOBILE' | 'TERMINAL'
  status: text("status").notNull().default("PENDING"), // 'PENDING' | 'APPROVED' | 'CONSUMED' | 'EXPIRED' | 'REVOKED'
  attempts: integer("attempts").notNull().default(0),
  maxAttempts: integer("max_attempts").notNull().default(5),
  expiresAt: text("expires_at").notNull(),
  approvedByUserId: text("approved_by_user_id"),
  approvedAt: text("approved_at"),
  consumedDeviceId: text("consumed_device_id"),
  consumedAt: text("consumed_at"),
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  index("idx_cloud_pairing_merchant").on(table.merchantAccountId),
  index("idx_cloud_pairing_status").on(table.status),
]);

export const cloudAuthChallenges = sqliteTable("cloud_auth_challenges", {
  id: text("id").primaryKey(),
  challenge: text("challenge").notNull().unique(),
  merchantAccountId: text("merchant_account_id").notNull().references(() => cloudMerchantAccounts.id, { onDelete: "cascade" }),
  deviceId: text("device_id").notNull().references(() => cloudDevices.id, { onDelete: "cascade" }),
  userId: text("user_id").notNull().references(() => cloudBusinessUsers.id, { onDelete: "cascade" }),
  status: text("status").notNull().default("PENDING"), // 'PENDING' | 'CONSUMED' | 'EXPIRED'
  expiresAt: text("expires_at").notNull(),
  consumedAt: text("consumed_at"),
  createdAt: text("created_at").notNull(),
}, (table) => [
  index("idx_cloud_auth_challenges_lookup").on(table.challenge, table.deviceId),
  index("idx_cloud_auth_challenges_status").on(table.status),
  index("idx_cloud_auth_challenges_user").on(table.userId),
]);

export type CloudMerchantAccount = typeof cloudMerchantAccounts.$inferSelect;
export type NewCloudMerchantAccount = typeof cloudMerchantAccounts.$inferInsert;

export type CloudBusiness = typeof cloudBusinesses.$inferSelect;
export type NewCloudBusiness = typeof cloudBusinesses.$inferInsert;

export type CloudBusinessUser = typeof cloudBusinessUsers.$inferSelect;
export type NewCloudBusinessUser = typeof cloudBusinessUsers.$inferInsert;

export type CloudDevice = typeof cloudDevices.$inferSelect;
export type NewCloudDevice = typeof cloudDevices.$inferInsert;

export type CloudSession = typeof cloudSessions.$inferSelect;
export type NewCloudSession = typeof cloudSessions.$inferInsert;

export type CloudSubscription = typeof cloudSubscriptions.$inferSelect;
export type NewCloudSubscription = typeof cloudSubscriptions.$inferInsert;

export type CloudAuditLog = typeof cloudAuditLogs.$inferSelect;
export type NewCloudAuditLog = typeof cloudAuditLogs.$inferInsert;

export type CloudBootstrapChallenge = typeof cloudBootstrapChallenges.$inferSelect;
export type NewCloudBootstrapChallenge = typeof cloudBootstrapChallenges.$inferInsert;

export type CloudDevicePairingChallenge = typeof cloudDevicePairingChallenges.$inferSelect;
export type NewCloudDevicePairingChallenge = typeof cloudDevicePairingChallenges.$inferInsert;

export type CloudAuthChallenge = typeof cloudAuthChallenges.$inferSelect;
export type NewCloudAuthChallenge = typeof cloudAuthChallenges.$inferInsert;
