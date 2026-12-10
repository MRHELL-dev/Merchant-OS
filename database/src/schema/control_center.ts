import { sqliteTable, text, integer, index } from "drizzle-orm/sqlite-core";

export const platformAdmins = sqliteTable("platform_admins", {
  id: text("id").primaryKey(),
  username: text("username").notNull().unique(),
  passwordHash: text("password_hash").notNull(),
  fullName: text("full_name").notNull(),
  role: text("role").notNull().default("PLATFORM_ADMIN"), // 'PLATFORM_ADMIN' | 'PLATFORM_SUPPORT'
  status: text("status").notNull().default("ACTIVE"), // 'ACTIVE' | 'SUSPENDED'
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  index("idx_platform_admins_username").on(table.username),
  index("idx_platform_admins_status").on(table.status),
  index("idx_platform_admins_role").on(table.role),
]);

export const platformAdminSessions = sqliteTable("platform_admin_sessions", {
  id: text("id").primaryKey(),
  adminId: text("admin_id").notNull().references(() => platformAdmins.id, { onDelete: "cascade" }),
  sessionTokenHash: text("session_token_hash").notNull().unique(),
  role: text("role").notNull(), // 'PLATFORM_ADMIN' | 'PLATFORM_SUPPORT'
  status: text("status").notNull().default("ACTIVE"), // 'ACTIVE' | 'EXPIRED' | 'REVOKED'
  expiresAt: text("expires_at").notNull(),
  revokedAt: text("revoked_at"),
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  index("idx_platform_admin_sessions_token_hash").on(table.sessionTokenHash),
  index("idx_platform_admin_sessions_admin").on(table.adminId),
  index("idx_platform_admin_sessions_status").on(table.status),
]);

export type PlatformAdmin = typeof platformAdmins.$inferSelect;
export type NewPlatformAdmin = typeof platformAdmins.$inferInsert;

export type PlatformAdminSession = typeof platformAdminSessions.$inferSelect;
export type NewPlatformAdminSession = typeof platformAdminSessions.$inferInsert;

export const platformAdminRecoveryCodes = sqliteTable("platform_admin_recovery_codes", {
  id: text("id").primaryKey(),
  adminId: text("admin_id").notNull().references(() => platformAdmins.id, { onDelete: "cascade" }),
  codeHash: text("code_hash").notNull().unique(),
  isUsed: integer("is_used").notNull().default(0), // 0 or 1
  usedAt: text("used_at"),
  createdAt: text("created_at").notNull(),
}, (table) => [
  index("idx_platform_admin_recovery_codes_admin_id").on(table.adminId),
  index("idx_platform_admin_recovery_codes_is_used").on(table.isUsed),
  index("idx_platform_admin_recovery_codes_hash").on(table.codeHash),
]);

export type PlatformAdminRecoveryCode = typeof platformAdminRecoveryCodes.$inferSelect;
export type NewPlatformAdminRecoveryCode = typeof platformAdminRecoveryCodes.$inferInsert;

export const platformAdminPasskeys = sqliteTable("platform_admin_passkeys", {
  id: text("id").primaryKey(),
  adminId: text("admin_id").notNull().references(() => platformAdmins.id, { onDelete: "cascade" }),
  credentialId: text("credential_id").notNull().unique(),
  publicKey: text("public_key").notNull(),
  algorithm: text("algorithm").notNull().default("ES256"),
  signCount: integer("sign_count").notNull().default(0),
  deviceName: text("device_name").notNull(),
  createdAt: text("created_at").notNull(),
  lastUsedAt: text("last_used_at"),
  isRevoked: integer("is_revoked").notNull().default(0),
  revokedAt: text("revoked_at"),
}, (table) => [
  index("idx_platform_admin_passkeys_admin_id").on(table.adminId),
  index("idx_platform_admin_passkeys_cred_id").on(table.credentialId),
  index("idx_platform_admin_passkeys_revoked").on(table.adminId, table.isRevoked),
]);

export type PlatformAdminPasskey = typeof platformAdminPasskeys.$inferSelect;
export type NewPlatformAdminPasskey = typeof platformAdminPasskeys.$inferInsert;

export const platformAdminTotp = sqliteTable("platform_admin_totp", {
  id: text("id").primaryKey(),
  adminId: text("admin_id").notNull().unique().references(() => platformAdmins.id, { onDelete: "cascade" }),
  secretEncrypted: text("secret_encrypted").notNull(),
  algorithm: text("algorithm").notNull().default("SHA1"),
  digits: integer("digits").notNull().default(6),
  period: integer("period").notNull().default(30),
  isConfirmed: integer("is_confirmed").notNull().default(0),
  lastUsedTimestep: integer("last_used_timestep").notNull().default(0),
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
  isRevoked: integer("is_revoked").notNull().default(0),
  revokedAt: text("revoked_at"),
}, (table) => [
  index("idx_platform_admin_totp_admin_id").on(table.adminId),
  index("idx_platform_admin_totp_revoked").on(table.adminId, table.isRevoked),
]);

export type PlatformAdminTotp = typeof platformAdminTotp.$inferSelect;
export type NewPlatformAdminTotp = typeof platformAdminTotp.$inferInsert;

export const platformAdminPendingTotp = sqliteTable("platform_admin_pending_totp", {
  id: text("id").primaryKey(),
  adminId: text("admin_id").notNull().unique().references(() => platformAdmins.id, { onDelete: "cascade" }),
  recoveryMfaTokenHash: text("recovery_mfa_token_hash"),
  secretEncrypted: text("secret_encrypted").notNull(),
  algorithm: text("algorithm").notNull().default("SHA1"),
  digits: integer("digits").notNull().default(6),
  period: integer("period").notNull().default(30),
  createdAt: text("created_at").notNull(),
  expiresAt: text("expires_at").notNull(),
}, (table) => [
  index("idx_platform_admin_pending_totp_admin").on(table.adminId),
]);

export type PlatformAdminPendingTotp = typeof platformAdminPendingTotp.$inferSelect;
export type NewPlatformAdminPendingTotp = typeof platformAdminPendingTotp.$inferInsert;

export const platformAdminAuthChallenges = sqliteTable("platform_admin_auth_challenges", {
  id: text("id").primaryKey(),
  adminId: text("admin_id").references(() => platformAdmins.id, { onDelete: "cascade" }),
  challengeToken: text("challenge_token").notNull().unique(),
  challengeType: text("challenge_type").notNull(),
  rpId: text("rp_id").notNull(),
  origin: text("origin").notNull(),
  expiresAt: text("expires_at").notNull(),
  isUsed: integer("is_used").notNull().default(0),
  createdAt: text("created_at").notNull(),
}, (table) => [
  index("idx_platform_admin_auth_challenges_token").on(table.challengeToken),
  index("idx_platform_admin_auth_challenges_admin").on(table.adminId),
  index("idx_platform_admin_auth_challenges_expires").on(table.expiresAt),
]);

export type PlatformAdminAuthChallenge = typeof platformAdminAuthChallenges.$inferSelect;
export type NewPlatformAdminAuthChallenge = typeof platformAdminAuthChallenges.$inferInsert;

export const platformAdminRecoveryMfaChallenges = sqliteTable("platform_admin_recovery_mfa_challenges", {
  id: text("id").primaryKey(),
  adminId: text("admin_id").notNull().references(() => platformAdmins.id, { onDelete: "cascade" }),
  challengeTokenHash: text("challenge_token_hash").notNull().unique(),
  expiresAt: text("expires_at").notNull(),
  isUsed: integer("is_used").notNull().default(0),
  usedAt: text("used_at"),
  createdAt: text("created_at").notNull(),
}, (table) => [
  index("idx_pa_recov_mfa_admin").on(table.adminId),
  index("idx_pa_recov_mfa_hash").on(table.challengeTokenHash),
  index("idx_pa_recov_mfa_expires").on(table.expiresAt),
]);

export type PlatformAdminRecoveryMfaChallenge = typeof platformAdminRecoveryMfaChallenges.$inferSelect;
export type NewPlatformAdminRecoveryMfaChallenge = typeof platformAdminRecoveryMfaChallenges.$inferInsert;

export const platformAdminRateLimits = sqliteTable("platform_admin_rate_limits", {
  id: text("id").primaryKey(),
  actionKey: text("action_key").notNull().unique(),
  attemptCount: integer("attempt_count").notNull().default(1),
  firstAttemptAt: text("first_attempt_at").notNull(),
  lastAttemptAt: text("last_attempt_at").notNull(),
  lockedUntil: text("locked_until"),
}, (table) => [
  index("idx_platform_admin_rate_limits_key").on(table.actionKey),
]);

export type PlatformAdminRateLimit = typeof platformAdminRateLimits.$inferSelect;
export type NewPlatformAdminRateLimit = typeof platformAdminRateLimits.$inferInsert;

