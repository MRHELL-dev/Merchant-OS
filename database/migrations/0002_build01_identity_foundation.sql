CREATE TABLE IF NOT EXISTS `merchant_accounts` (
	`id` text PRIMARY KEY NOT NULL,
	`mobile_number` text NOT NULL,
	`mobile_verified` integer DEFAULT 0 NOT NULL,
	`status` text DEFAULT 'ACTIVE' NOT NULL,
	`created_at` text NOT NULL,
	`updated_at` text NOT NULL
);
--> statement-breakpoint
CREATE UNIQUE INDEX IF NOT EXISTS `idx_merchant_accounts_mobile` ON `merchant_accounts` (`mobile_number`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_merchant_accounts_status` ON `merchant_accounts` (`status`);
--> statement-breakpoint
CREATE TABLE IF NOT EXISTS `devices` (
	`id` text PRIMARY KEY NOT NULL,
	`merchant_account_id` text NOT NULL,
	`device_type` text NOT NULL,
	`device_name` text NOT NULL,
	`status` text DEFAULT 'ACTIVE' NOT NULL,
	`registered_at` text NOT NULL,
	`last_seen_at` text NOT NULL,
	FOREIGN KEY (`merchant_account_id`) REFERENCES `merchant_accounts`(`id`) ON UPDATE no action ON DELETE restrict
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_devices_merchant_account` ON `devices` (`merchant_account_id`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_devices_status` ON `devices` (`status`);
--> statement-breakpoint
CREATE TABLE IF NOT EXISTS `business_users` (
	`id` text PRIMARY KEY NOT NULL,
	`user_id` text NOT NULL,
	`business_id` text NOT NULL,
	`role` text NOT NULL,
	`status` text DEFAULT 'ACTIVE' NOT NULL,
	`created_at` text NOT NULL,
	`updated_at` text NOT NULL,
	FOREIGN KEY (`user_id`) REFERENCES `users`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`business_id`) REFERENCES `businesses`(`id`) ON UPDATE no action ON DELETE restrict
);
--> statement-breakpoint
CREATE UNIQUE INDEX IF NOT EXISTS `idx_business_users_membership` ON `business_users` (`business_id`, `user_id`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_business_users_user` ON `business_users` (`user_id`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_business_users_business` ON `business_users` (`business_id`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_business_users_role` ON `business_users` (`role`);
--> statement-breakpoint
ALTER TABLE `businesses` ADD `merchant_account_id` text REFERENCES `merchant_accounts`(`id`) ON UPDATE no action ON DELETE restrict;
--> statement-breakpoint
ALTER TABLE `businesses` ADD `status` text DEFAULT 'ACTIVE' NOT NULL;
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_businesses_merchant_account` ON `businesses` (`merchant_account_id`);
