import { sqliteTable, text, integer, index, uniqueIndex, primaryKey } from "drizzle-orm/sqlite-core";
import { cloudMerchantAccounts, cloudBusinesses, cloudDevices } from "./cloud.js";

export const syncOutbox = sqliteTable("sync_outbox", {
  id: text("id").primaryKey(),
  eventId: text("event_id").notNull().unique(),
  merchantAccountId: text("merchant_account_id").notNull(),
  businessId: text("business_id").notNull(),
  deviceId: text("device_id").notNull(),
  entityType: text("entity_type").notNull(),
  entityId: text("entity_id").notNull(),
  operation: text("operation").notNull(), // 'CREATE' | 'UPDATE' | 'DELETE'
  payload: text("payload").notNull(),
  status: text("status").notNull().default("PENDING"), // 'PENDING' | 'IN_FLIGHT' | 'ACKNOWLEDGED' | 'FAILED'
  retryCount: integer("retry_count").notNull().default(0),
  lastError: text("last_error"),
  nextRetryAt: text("next_retry_at"),
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  index("idx_sync_outbox_status").on(table.status),
  index("idx_sync_outbox_entity").on(table.entityType, table.entityId),
  index("idx_sync_outbox_merchant").on(table.merchantAccountId, table.businessId),
  index("idx_sync_outbox_retry").on(table.status, table.nextRetryAt),
]);

export const cloudSyncEvents = sqliteTable("cloud_sync_events", {
  cloudSequence: integer("cloud_sequence").primaryKey({ autoIncrement: true }),
  eventId: text("event_id").notNull().unique(),
  merchantAccountId: text("merchant_account_id").notNull().references(() => cloudMerchantAccounts.id, { onDelete: "cascade" }),
  businessId: text("business_id").notNull().references(() => cloudBusinesses.id, { onDelete: "cascade" }),
  deviceId: text("device_id").notNull().references(() => cloudDevices.id, { onDelete: "cascade" }),
  originDeviceId: text("origin_device_id").notNull(),
  entityType: text("entity_type").notNull(),
  entityId: text("entity_id").notNull(),
  operation: text("operation").notNull(), // 'CREATE' | 'UPDATE' | 'DELETE'
  payload: text("payload").notNull(),
  schemaVersion: integer("schema_version").notNull().default(1),
  receivedAt: text("received_at").notNull(),
}, (table) => [
  index("idx_cloud_sync_events_merchant_seq").on(table.merchantAccountId, table.cloudSequence),
  index("idx_cloud_sync_events_entity").on(table.merchantAccountId, table.entityType, table.entityId),
]);

export const cloudSyncCursors = sqliteTable("cloud_sync_cursors", {
  id: text("id").primaryKey(),
  merchantAccountId: text("merchant_account_id").notNull().references(() => cloudMerchantAccounts.id, { onDelete: "cascade" }),
  deviceId: text("device_id").notNull().references(() => cloudDevices.id, { onDelete: "cascade" }),
  lastSyncedSequence: integer("last_synced_sequence").notNull().default(0),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  uniqueIndex("idx_cloud_sync_cursors_unique").on(table.merchantAccountId, table.deviceId),
  index("idx_cloud_sync_cursors_merchant").on(table.merchantAccountId),
]);

export const syncConflicts = sqliteTable("sync_conflicts", {
  id: text("id").primaryKey(),
  merchantAccountId: text("merchant_account_id").notNull(),
  businessId: text("business_id").notNull(),
  entityType: text("entity_type").notNull(),
  entityId: text("entity_id").notNull(),
  localEventId: text("local_event_id"),
  remoteEventId: text("remote_event_id"),
  detectedAt: text("detected_at").notNull(),
  resolutionStatus: text("resolution_status").notNull().default("UNRESOLVED"), // 'UNRESOLVED' | 'RESOLVED_LOCAL' | 'RESOLVED_REMOTE' | 'RESOLVED_MERGED'
  localPayload: text("local_payload"),
  remotePayload: text("remote_payload"),
  resolutionPayload: text("resolution_payload"),
  resolvedAt: text("resolved_at"),
  resolvedBy: text("resolved_by"),
}, (table) => [
  index("idx_sync_conflicts_merchant").on(table.merchantAccountId, table.businessId),
  index("idx_sync_conflicts_entity").on(table.entityType, table.entityId),
  index("idx_sync_conflicts_status").on(table.resolutionStatus),
]);

export const syncLocalCursors = sqliteTable("sync_local_cursors", {
  id: text("id").primaryKey(),
  merchantAccountId: text("merchant_account_id").notNull(),
  cursorType: text("cursor_type").notNull().default("PULL"),
  lastSequence: integer("last_sequence").notNull().default(0),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  uniqueIndex("idx_sync_local_cursors_unique").on(table.merchantAccountId, table.cursorType),
]);

export const cloudCustomers = sqliteTable("cloud_customers", {
  id: text("id").notNull(),
  merchantAccountId: text("merchant_account_id").notNull().references(() => cloudMerchantAccounts.id, { onDelete: "cascade" }),
  businessId: text("business_id").notNull().references(() => cloudBusinesses.id, { onDelete: "cascade" }),
  name: text("name").notNull(),
  phone: text("phone"),
  address: text("address"),
  currentCreditCents: integer("current_credit_cents").notNull().default(0),
  isActive: integer("is_active").notNull().default(1),
  version: integer("version").notNull().default(1),
  lastModifiedByDevice: text("last_modified_by_device").notNull(),
  lastEventId: text("last_event_id").notNull(),
  createdAt: text("created_at").notNull(),
  updatedAt: text("updated_at").notNull(),
}, (table) => [
  primaryKey({ columns: [table.merchantAccountId, table.id] }),
  index("idx_cloud_customers_merchant").on(table.merchantAccountId, table.businessId),
  index("idx_cloud_customers_phone").on(table.merchantAccountId, table.phone),
]);
