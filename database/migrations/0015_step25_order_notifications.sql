-- Migration: 0015_step25_order_notifications
-- Purpose: Persistent in-app order notifications with read/unread status, direct navigation, and duplicate prevention

CREATE TABLE IF NOT EXISTS notifications (
    id TEXT PRIMARY KEY,
    merchant_id TEXT,
    user_id TEXT,
    title TEXT NOT NULL,
    message TEXT NOT NULL,
    notification_type TEXT NOT NULL DEFAULT 'ORDER_RECEIVED',
    entity_type TEXT NOT NULL DEFAULT 'CUSTOMER_ORDER',
    entity_id TEXT NOT NULL,
    order_number TEXT NOT NULL,
    customer_name TEXT,
    customer_phone TEXT,
    order_source TEXT NOT NULL DEFAULT 'LOCAL',
    items_summary TEXT NOT NULL,
    total_amount_cents INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'UNREAD',
    created_at TEXT NOT NULL,
    read_at TEXT,
    dismissed_at TEXT
);

CREATE INDEX IF NOT EXISTS idx_notifications_status ON notifications(status);
CREATE INDEX IF NOT EXISTS idx_notifications_entity ON notifications(entity_type, entity_id);
CREATE INDEX IF NOT EXISTS idx_notifications_created ON notifications(created_at);
CREATE INDEX IF NOT EXISTS idx_notifications_merchant ON notifications(merchant_id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_notifications_unique_order_event ON notifications(entity_type, entity_id, notification_type);

