-- MERCHANT OS 2.0 — BUILD 03: DEVICE AUTHORIZATION & ENTITLEMENT FOUNDATION
-- Establishes transport-independent pairing lifecycle and local entitlement boundary.

CREATE TABLE IF NOT EXISTS `pairing_requests` (
	`id` text PRIMARY KEY NOT NULL,
	`merchant_account_id` text NOT NULL,
	`pairing_pin_hash` text NOT NULL,
	`pairing_token_hash` text NOT NULL UNIQUE,
	`salt` text NOT NULL,
	`target_device_name` text NOT NULL,
	`target_device_type` text NOT NULL,
	`target_device_fingerprint` text,
	`status` text DEFAULT 'PENDING' NOT NULL CHECK(`status` IN ('PENDING', 'APPROVED', 'CONSUMED', 'EXPIRED', 'REVOKED')),
	`attempts` integer DEFAULT 0 NOT NULL,
	`max_attempts` integer DEFAULT 5 NOT NULL,
	`expires_at` text NOT NULL,
	`approved_by_user_id` text,
	`approved_at` text,
	`consumed_device_id` text,
	`consumed_at` text,
	`created_at` text NOT NULL,
	`updated_at` text NOT NULL,
	FOREIGN KEY (`merchant_account_id`) REFERENCES `merchant_accounts`(`id`) ON UPDATE no action ON DELETE restrict,
	FOREIGN KEY (`approved_by_user_id`) REFERENCES `users`(`id`) ON UPDATE no action ON DELETE restrict,
	FOREIGN KEY (`consumed_device_id`) REFERENCES `devices`(`id`) ON UPDATE no action ON DELETE restrict
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_pairing_requests_account` ON `pairing_requests` (`merchant_account_id`, `status`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_pairing_requests_token_hash` ON `pairing_requests` (`pairing_token_hash`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_pairing_requests_status_expires` ON `pairing_requests` (`status`, `expires_at`);
--> statement-breakpoint
CREATE TABLE IF NOT EXISTS `device_access_entitlements` (
	`id` text PRIMARY KEY NOT NULL,
	`merchant_account_id` text NOT NULL,
	`device_id` text NOT NULL,
	`state` text DEFAULT 'ACTIVE' NOT NULL CHECK(`state` IN ('ACTIVE', 'REVOKED', 'EXPIRED')),
	`source` text DEFAULT 'DEVICE_AUTHORIZATION' NOT NULL,
	`issued_at` text NOT NULL,
	`expires_at` text,
	`revoked_at` text,
	`created_at` text NOT NULL,
	`updated_at` text NOT NULL,
	FOREIGN KEY (`merchant_account_id`) REFERENCES `merchant_accounts`(`id`) ON UPDATE no action ON DELETE restrict,
	FOREIGN KEY (`device_id`) REFERENCES `devices`(`id`) ON UPDATE no action ON DELETE restrict
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_entitlements_account_device` ON `device_access_entitlements` (`merchant_account_id`, `device_id`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_entitlements_state` ON `device_access_entitlements` (`state`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_entitlements_device` ON `device_access_entitlements` (`device_id`);
--> statement-breakpoint
INSERT INTO `device_access_entitlements` (`id`, `merchant_account_id`, `device_id`, `state`, `source`, `issued_at`, `created_at`, `updated_at`)
SELECT 'ent_' || `id`, `merchant_account_id`, `id`, `status`, 'DEVICE_AUTHORIZATION', `registered_at`, `registered_at`, `registered_at`
FROM `devices`
WHERE `id` NOT IN (SELECT `device_id` FROM `device_access_entitlements`);
