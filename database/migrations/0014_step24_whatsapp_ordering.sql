-- MERCHANT OS 2.0 — STAGE 2.4: WHATSAPP-LINKED CUSTOMER ORDERING
-- Additive columns on customer_orders for channel source and external idempotency tracking

ALTER TABLE `customer_orders` ADD `source` text DEFAULT 'WALK_IN' NOT NULL;
--> statement-breakpoint
ALTER TABLE `customer_orders` ADD `whatsapp_message_id` text;
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_customer_orders_whatsapp_msg` ON `customer_orders` (`whatsapp_message_id`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_customer_orders_source` ON `customer_orders` (`source`);

