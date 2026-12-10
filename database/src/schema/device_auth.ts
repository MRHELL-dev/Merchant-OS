import { sqliteTable, text, integer, index } from "drizzle-orm/sqlite-core";
import { merchantAccounts, devices } from "./identity.js";
import { users } from "./business.js";

export const pairingRequests = sqliteTable("pairing_requests", {
  id: text("id").primaryKey(),
  merchantAccountId: text("merchant_account_id").notNull().references(() => merchantAccounts.id, { onDelete: "restrict" }),
  pairingPinHash: text("pairing_pin_hash").notNull(),
  pairingTokenHash: text("pairing_token_hash").notNull().unique(),
  salt: text("salt").notNull(),
  targetDeviceName: text("target_device_name").notNull(),
  targetDeviceType: text("target_device_type").notNull(), // 'DESKTOP' | 'MOBILE' | 'TABLET'
  targetDeviceFingerprint: text("target_device_fingerprint"),
  status: text("status").notNull().default("PENDING"), // 'PENDING' | 'APPROVED' | 'CONSUMED' | 'EXPIRED' | 'REVOKED'
  attempts: integer("attempts").notNull().default(0),
  maxAttempts: integer("max_attempts").notNull().default(5),
  expiresAt: text("expires_at").notNull(),
  approvedByUserId: text("approved_by_user_id").references(() => users.id, { onDelete: "restrict" }),
  approvedAt: text("approved_at"),
  consumedDeviceId: text("consumed_device_id").references(() => devices.id, { onDelete: "restrict" }),
  consumedAt: text("consumed_at"),
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  index("idx_pairing_requests_account").on(table.merchantAccountId, table.status),
  index("idx_pairing_requests_token_hash").on(table.pairingTokenHash),
  index("idx_pairing_requests_status_expires").on(table.status, table.expiresAt),
]);

export const deviceAccessEntitlements = sqliteTable("device_access_entitlements", {
  id: text("id").primaryKey(),
  merchantAccountId: text("merchant_account_id").notNull().references(() => merchantAccounts.id, { onDelete: "restrict" }),
  deviceId: text("device_id").notNull().references(() => devices.id, { onDelete: "restrict" }),
  state: text("state").notNull().default("ACTIVE"), // 'ACTIVE' | 'REVOKED' | 'EXPIRED'
  source: text("source").notNull().default("DEVICE_AUTHORIZATION"), // 'DEVICE_AUTHORIZATION' (future: 'SUBSCRIPTION' | 'TRIAL' | 'LICENSE' | 'ADMIN_GRANT')
  issuedAt: text("issued_at").notNull(),
  expiresAt: text("expires_at"),
  revokedAt: text("revoked_at"),
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  index("idx_entitlements_account_device").on(table.merchantAccountId, table.deviceId),
  index("idx_entitlements_state").on(table.state),
  index("idx_entitlements_device").on(table.deviceId),
]);

export type PairingRequestRecord = typeof pairingRequests.$inferSelect;
export type NewPairingRequestRecord = typeof pairingRequests.$inferInsert;
export type DeviceAccessEntitlementRecord = typeof deviceAccessEntitlements.$inferSelect;
export type NewDeviceAccessEntitlementRecord = typeof deviceAccessEntitlements.$inferInsert;
