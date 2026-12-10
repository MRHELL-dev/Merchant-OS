-- MERCHANT OS 2.0 — BUILD 05: LICENSE KEY & OFFLINE ACTIVATION FOUNDATION
-- Establishes cryptographically signed license grants, offline activations, and device-seat enforcement.

CREATE TABLE IF NOT EXISTS `license_grants` (
	`id` text PRIMARY KEY NOT NULL,
	`merchant_account_id` text NOT NULL,
	`subscription_id` text NOT NULL,
	`plan_code` text NOT NULL,
	`issued_at` text NOT NULL,
	`valid_from` text NOT NULL,
	`expires_at` text,
	`device_limit` integer DEFAULT 1 NOT NULL,
	`device_binding_mode` text DEFAULT 'ACCOUNT_LEVEL' NOT NULL CHECK(`device_binding_mode` IN ('ACCOUNT_LEVEL', 'DEVICE_BOUND')),
	`status` text DEFAULT 'ACTIVE' NOT NULL CHECK(`status` IN ('ACTIVE', 'EXPIRED', 'REVOKED')),
	`payload` text NOT NULL,
	`signature` text NOT NULL,
	`license_version` integer DEFAULT 1 NOT NULL,
	`created_at` text NOT NULL,
	`updated_at` text NOT NULL,
	FOREIGN KEY (`merchant_account_id`) REFERENCES `merchant_accounts`(`id`) ON UPDATE no action ON DELETE restrict,
	FOREIGN KEY (`subscription_id`) REFERENCES `subscriptions`(`id`) ON UPDATE no action ON DELETE restrict
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_license_grants_account_status` ON `license_grants` (`merchant_account_id`, `status`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_license_grants_subscription` ON `license_grants` (`subscription_id`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_license_grants_status_expires` ON `license_grants` (`status`, `expires_at`);
--> statement-breakpoint

CREATE TABLE IF NOT EXISTS `license_activations` (
	`id` text PRIMARY KEY NOT NULL,
	`license_grant_id` text NOT NULL,
	`merchant_account_id` text NOT NULL,
	`device_id` text NOT NULL,
	`activated_at` text NOT NULL,
	`last_verified_at` text NOT NULL,
	`status` text DEFAULT 'ACTIVE' NOT NULL CHECK(`status` IN ('ACTIVE', 'REVOKED')),
	`created_at` text NOT NULL,
	`updated_at` text NOT NULL,
	UNIQUE(`license_grant_id`, `device_id`),
	FOREIGN KEY (`license_grant_id`) REFERENCES `license_grants`(`id`) ON UPDATE no action ON DELETE restrict,
	FOREIGN KEY (`merchant_account_id`) REFERENCES `merchant_accounts`(`id`) ON UPDATE no action ON DELETE restrict,
	FOREIGN KEY (`device_id`) REFERENCES `devices`(`id`) ON UPDATE no action ON DELETE restrict
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_license_activations_grant` ON `license_activations` (`license_grant_id`, `status`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_license_activations_device` ON `license_activations` (`device_id`);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS `idx_license_activations_account` ON `license_activations` (`merchant_account_id`);
--> statement-breakpoint

-- Backward Compatibility: Backfill existing LEGACY_ACCESS subscriptions with an ACTIVE legacy license grant
INSERT OR IGNORE INTO `license_grants` (
	`id`,
	`merchant_account_id`,
	`subscription_id`,
	`plan_code`,
	`issued_at`,
	`valid_from`,
	`expires_at`,
	`device_limit`,
	`device_binding_mode`,
	`status`,
	`payload`,
	`signature`,
	`license_version`,
	`created_at`,
	`updated_at`
)
SELECT
	'lic_legacy_' || s.`id`,
	s.`merchant_account_id`,
	s.`id`,
	'LEGACY_ACCESS',
	s.`started_at`,
	s.`started_at`,
	NULL,
	9999,
	'ACCOUNT_LEVEL',
	'ACTIVE',
	'v=1|id=lic_legacy_' || s.`id` || '|merchant=' || s.`merchant_account_id` || '|sub=' || s.`id` || '|plan=LEGACY_ACCESS|valid_from=' || s.`started_at` || '|expires_at=|limit=9999|mode=ACCOUNT_LEVEL',
	'LEGACY_COMPATIBILITY_SIGNATURE',
	1,
	s.`created_at`,
	s.`updated_at`
FROM `subscriptions` s
JOIN `subscription_plans` p ON s.`plan_id` = p.`id`
WHERE p.`code` = 'LEGACY_ACCESS' AND s.`status` = 'ACTIVE';
--> statement-breakpoint

-- Backfill legacy activations for active devices belonging to legacy accounts
INSERT OR IGNORE INTO `license_activations` (
	`id`,
	`license_grant_id`,
	`merchant_account_id`,
	`device_id`,
	`activated_at`,
	`last_verified_at`,
	`status`,
	`created_at`,
	`updated_at`
)
SELECT
	'act_legacy_' || d.`id`,
	lg.`id`,
	d.`merchant_account_id`,
	d.`id`,
	d.`registered_at`,
	d.`registered_at`,
	'ACTIVE',
	d.`registered_at`,
	d.`registered_at`
FROM `devices` d
JOIN `license_grants` lg ON lg.`merchant_account_id` = d.`merchant_account_id`
WHERE d.`status` = 'ACTIVE' AND lg.`plan_code` = 'LEGACY_ACCESS';
