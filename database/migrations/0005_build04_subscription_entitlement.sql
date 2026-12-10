-- MERCHANT OS 2.0 — BUILD 04: SUBSCRIPTION & ENTITLEMENT FOUNDATION
-- Establishes domain plans, subscription lifecycle, and account-level entitlement boundary.

CREATE TABLE IF NOT EXISTS `subscription_plans` (
	`id` text PRIMARY KEY NOT NULL,
	`code` text NOT NULL UNIQUE,
	`name` text NOT NULL,
	`description` text,
	`is_active` integer DEFAULT 1 NOT NULL CHECK(`is_active` IN (0, 1)),
	`created_at` text NOT NULL,
	`updated_at` text NOT NULL
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_subscription_plans_code` ON `subscription_plans` (`code`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_subscription_plans_active` ON `subscription_plans` (`is_active`);
--> statement-breakpoint

-- Seed initial domain offerings (FREE, TRIAL, BASIC, PRO, BUSINESS, LEGACY_ACCESS)
INSERT OR IGNORE INTO `subscription_plans` (`id`, `code`, `name`, `description`, `is_active`, `created_at`, `updated_at`)
VALUES
	('plan_free', 'FREE', 'Free Tier', 'Free plan with core offline merchant capabilities', 1, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
	('plan_trial', 'TRIAL', 'Trial Tier', 'Full-access trial evaluation plan', 1, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
	('plan_basic', 'BASIC', 'Basic Tier', 'Standard commercial retail offering', 1, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
	('plan_pro', 'PRO', 'Pro Tier', 'High-throughput retail and inventory operations', 1, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
	('plan_business', 'BUSINESS', 'Business Tier', 'Multi-workstation enterprise offering', 1, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
	('plan_legacy', 'LEGACY_ACCESS', 'Legacy Access Tier', 'Initial grace access plan for existing merchants', 1, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z');
--> statement-breakpoint

CREATE TABLE IF NOT EXISTS `subscriptions` (
	`id` text PRIMARY KEY NOT NULL,
	`merchant_account_id` text NOT NULL,
	`plan_id` text NOT NULL,
	`status` text DEFAULT 'ACTIVE' NOT NULL CHECK(`status` IN ('TRIAL', 'ACTIVE', 'EXPIRED', 'CANCELLED')),
	`started_at` text NOT NULL,
	`expires_at` text,
	`cancelled_at` text,
	`created_at` text NOT NULL,
	`updated_at` text NOT NULL,
	FOREIGN KEY (`merchant_account_id`) REFERENCES `merchant_accounts`(`id`) ON UPDATE no action ON DELETE restrict,
	FOREIGN KEY (`plan_id`) REFERENCES `subscription_plans`(`id`) ON UPDATE no action ON DELETE restrict
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_subscriptions_account` ON `subscriptions` (`merchant_account_id`, `status`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_subscriptions_plan` ON `subscriptions` (`plan_id`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_subscriptions_status_expires` ON `subscriptions` (`status`, `expires_at`);
--> statement-breakpoint

CREATE TABLE IF NOT EXISTS `merchant_account_entitlements` (
	`id` text PRIMARY KEY NOT NULL,
	`merchant_account_id` text NOT NULL,
	`subscription_id` text,
	`state` text DEFAULT 'ACTIVE' NOT NULL CHECK(`state` IN ('ACTIVE', 'EXPIRED', 'REVOKED')),
	`source` text DEFAULT 'SUBSCRIPTION' NOT NULL CHECK(`source` IN ('SUBSCRIPTION', 'LEGACY_ACCESS', 'ADMIN_GRANT')),
	`granted_at` text NOT NULL,
	`expires_at` text,
	`revoked_at` text,
	`created_at` text NOT NULL,
	`updated_at` text NOT NULL,
	FOREIGN KEY (`merchant_account_id`) REFERENCES `merchant_accounts`(`id`) ON UPDATE no action ON DELETE restrict,
	FOREIGN KEY (`subscription_id`) REFERENCES `subscriptions`(`id`) ON UPDATE no action ON DELETE restrict
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_acct_entitlements_account_state` ON `merchant_account_entitlements` (`merchant_account_id`, `state`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_acct_entitlements_state` ON `merchant_account_entitlements` (`state`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_acct_entitlements_subscription` ON `merchant_account_entitlements` (`subscription_id`);
--> statement-breakpoint

-- Backward Compatibility: Backfill existing active merchant accounts with a LEGACY_ACCESS subscription and ACTIVE entitlement
INSERT INTO `subscriptions` (`id`, `merchant_account_id`, `plan_id`, `status`, `started_at`, `expires_at`, `created_at`, `updated_at`)
SELECT 'sub_legacy_' || `id`, `id`, 'plan_legacy', 'ACTIVE', `created_at`, NULL, `created_at`, `created_at`
FROM `merchant_accounts`
WHERE `id` NOT IN (SELECT `merchant_account_id` FROM `subscriptions`);
--> statement-breakpoint

INSERT INTO `merchant_account_entitlements` (`id`, `merchant_account_id`, `subscription_id`, `state`, `source`, `granted_at`, `expires_at`, `created_at`, `updated_at`)
SELECT 'acct_ent_' || `id`, `merchant_account_id`, `id`, 'ACTIVE', 'SUBSCRIPTION', `started_at`, `expires_at`, `created_at`, `updated_at`
FROM `subscriptions`
WHERE `merchant_account_id` NOT IN (SELECT `merchant_account_id` FROM `merchant_account_entitlements`);
