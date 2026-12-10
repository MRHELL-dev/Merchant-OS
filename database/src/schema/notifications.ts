import { sqliteTable, text, integer, index, uniqueIndex } from "drizzle-orm/sqlite-core";

export const notifications = sqliteTable("notifications", {
  id: text("id").primaryKey(),
  merchantId: text("merchant_id"),
  userId: text("user_id"),
  title: text("title").notNull(),
  message: text("message").notNull(),
  notificationType: text("notification_type").notNull().default("ORDER_RECEIVED"),
  entityType: text("entity_type").notNull().default("CUSTOMER_ORDER"),
  entityId: text("entity_id").notNull(),
  orderNumber: text("order_number").notNull(),
  customerName: text("customer_name"),
  customerPhone: text("customer_phone"),
  orderSource: text("order_source").notNull().default("LOCAL"),
  itemsSummary: text("items_summary").notNull(),
  totalAmountCents: integer("total_amount_cents").notNull().default(0),
  status: text("status").notNull().default("UNREAD"), // 'UNREAD' | 'READ' | 'DISMISSED'
  createdAt: text("created_at").notNull(),
  readAt: text("read_at"),
  dismissedAt: text("dismissed_at"),
}, (table) => [
  index("idx_notifications_status").on(table.status),
  index("idx_notifications_entity").on(table.entityType, table.entityId),
  index("idx_notifications_created").on(table.createdAt),
  index("idx_notifications_merchant").on(table.merchantId),
  uniqueIndex("idx_notifications_unique_order_event").on(table.entityType, table.entityId, table.notificationType),
]);

export type NotificationRecord = typeof notifications.$inferSelect;
export type NewNotificationRecord = typeof notifications.$inferInsert;

