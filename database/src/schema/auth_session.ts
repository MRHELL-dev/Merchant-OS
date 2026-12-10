import { sqliteTable, text, integer, index } from "drizzle-orm/sqlite-core";
import { merchantAccounts, devices, businessUsers } from "./identity.js";
import { users } from "./business.js";

export const otpChallenges = sqliteTable("otp_challenges", {
  id: text("id").primaryKey(),
  mobileNumber: text("mobile_number").notNull(),
  otpHash: text("otp_hash").notNull(),
  salt: text("salt").notNull(),
  status: text("status").notNull().default("PENDING"),
  attempts: integer("attempts").notNull().default(0),
  maxAttempts: integer("max_attempts").notNull().default(3),
  expiresAt: text("expires_at").notNull(),
  createdAt: text("created_at").notNull(),
  verifiedAt: text("verified_at"),
}, (table) => [
  index("idx_otp_challenges_mobile").on(table.mobileNumber, table.status),
  index("idx_otp_challenges_created").on(table.createdAt),
]);

export const authSessions = sqliteTable("auth_sessions", {
  id: text("id").primaryKey(),
  sessionTokenHash: text("session_token_hash").notNull().unique(),
  merchantAccountId: text("merchant_account_id").notNull().references(() => merchantAccounts.id, { onDelete: "restrict" }),
  deviceId: text("device_id").notNull().references(() => devices.id, { onDelete: "restrict" }),
  businessUserId: text("business_user_id").references(() => businessUsers.id, { onDelete: "restrict" }),
  userId: text("user_id").references(() => users.id, { onDelete: "restrict" }),
  status: text("status").notNull().default("ACTIVE"),
  createdAt: text("created_at").notNull(),
  expiresAt: text("expires_at").notNull(),
  lastActivityAt: text("last_activity_at").notNull(),
}, (table) => [
  index("idx_auth_sessions_merchant_account").on(table.merchantAccountId),
  index("idx_auth_sessions_device").on(table.deviceId),
  index("idx_auth_sessions_token_hash").on(table.sessionTokenHash),
  index("idx_auth_sessions_status").on(table.status, table.expiresAt),
]);

export type OtpChallenge = typeof otpChallenges.$inferSelect;
export type NewOtpChallenge = typeof otpChallenges.$inferInsert;
export type AuthSessionRecord = typeof authSessions.$inferSelect;
export type NewAuthSessionRecord = typeof authSessions.$inferInsert;
