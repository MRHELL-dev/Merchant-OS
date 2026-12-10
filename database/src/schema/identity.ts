import { sqliteTable, text, integer, index, uniqueIndex } from "drizzle-orm/sqlite-core";
import { businesses, users } from "./business.js";

export const merchantAccounts = sqliteTable("merchant_accounts", {
  id: text("id").primaryKey(),
  mobileNumber: text("mobile_number").notNull().unique(),
  mobileVerified: integer("mobile_verified").notNull().default(0),
  status: text("status").notNull().default("ACTIVE"), // 'ACTIVE' | 'SUSPENDED' | 'CLOSED'
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  index("idx_merchant_accounts_status").on(table.status),
]);

export const devices = sqliteTable("devices", {
  id: text("id").primaryKey(),
  merchantAccountId: text("merchant_account_id").notNull().references(() => merchantAccounts.id, { onDelete: "restrict" }),
  deviceType: text("device_type").notNull(), // 'DESKTOP' | 'MOBILE' | 'TABLET'
  deviceName: text("device_name").notNull(),
  status: text("status").notNull().default("ACTIVE"), // 'ACTIVE' | 'REVOKED'
  registeredAt: text("registered_at").notNull(),
  lastSeenAt: text("last_seen_at").notNull(),
}, (table) => [
  index("idx_devices_merchant_account").on(table.merchantAccountId),
  index("idx_devices_status").on(table.status),
]);

export const businessUsers = sqliteTable("business_users", {
  id: text("id").primaryKey(),
  userId: text("user_id").notNull().references(() => users.id, { onDelete: "cascade" }),
  businessId: text("business_id").notNull().references(() => businesses.id, { onDelete: "restrict" }),
  role: text("role").notNull(), // 'OWNER' | 'EMPLOYEE'
  status: text("status").notNull().default("ACTIVE"), // 'ACTIVE' | 'DISABLED'
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  uniqueIndex("idx_business_users_membership").on(table.businessId, table.userId),
  index("idx_business_users_user").on(table.userId),
  index("idx_business_users_business").on(table.businessId),
  index("idx_business_users_role").on(table.role),
]);

export type MerchantAccount = typeof merchantAccounts.$inferSelect;
export type NewMerchantAccount = typeof merchantAccounts.$inferInsert;

export type Device = typeof devices.$inferSelect;
export type NewDevice = typeof devices.$inferInsert;

export type BusinessUser = typeof businessUsers.$inferSelect;
export type NewBusinessUser = typeof businessUsers.$inferInsert;
