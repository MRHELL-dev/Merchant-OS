-- ================================================================================================
-- MERCHANT OS 2.0 — STAGE 2.3A: CLOUD DEVICE ENROLLMENT & PAIRING FOUNDATION
-- Migration Version: 0011_step23_cloud_device_pairing
--
-- Tables & Columns Created:
-- 1. cloud_devices: Altered with nullable public_key TEXT column
-- 2. cloud_bootstrap_challenges: Durable storage for initial owner claim tokens
-- 3. cloud_device_pairing_challenges: Durable storage for device pairing PINs and tokens
-- 4. cloud_auth_challenges: Durable single-use challenge store for signed session handshakes
--
-- Invariants & Safety:
-- - Purely additive; preserves all existing cloud devices, merchant accounts, and sessions.
-- - Public key is nullable; legacy devices evaluate to NULL without synthetic backfill.
-- - Local POS tables (sales, inventory, customers, etc.) remain 100% untouched.
-- - Statement breakpoints ensure idempotent execution in the SQLite migration runner.
-- ================================================================================================

ALTER TABLE cloud_devices ADD COLUMN public_key TEXT;
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_cloud_devices_public_key ON cloud_devices(public_key);
--> statement-breakpoint

CREATE TABLE IF NOT EXISTS cloud_bootstrap_challenges (
    id TEXT PRIMARY KEY NOT NULL,
    merchant_account_id TEXT NOT NULL REFERENCES cloud_merchant_accounts(id) ON DELETE CASCADE,
    business_id TEXT NOT NULL REFERENCES cloud_businesses(id) ON DELETE CASCADE,
    owner_user_id TEXT NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    salt TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'PENDING' CHECK (status IN ('PENDING', 'CONSUMED', 'EXPIRED', 'REVOKED')),
    expires_at TEXT NOT NULL,
    consumed_at TEXT,
    consumed_device_id TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_cloud_bootstrap_merchant ON cloud_bootstrap_challenges(merchant_account_id);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_cloud_bootstrap_status ON cloud_bootstrap_challenges(status);
--> statement-breakpoint

CREATE TABLE IF NOT EXISTS cloud_device_pairing_challenges (
    id TEXT PRIMARY KEY NOT NULL,
    merchant_account_id TEXT NOT NULL REFERENCES cloud_merchant_accounts(id) ON DELETE CASCADE,
    pairing_pin_hash TEXT NOT NULL,
    pairing_token_hash TEXT NOT NULL UNIQUE,
    salt TEXT NOT NULL,
    target_device_name TEXT NOT NULL,
    target_device_type TEXT NOT NULL DEFAULT 'DESKTOP' CHECK (target_device_type IN ('DESKTOP', 'TABLET', 'MOBILE', 'TERMINAL')),
    status TEXT NOT NULL DEFAULT 'PENDING' CHECK (status IN ('PENDING', 'APPROVED', 'CONSUMED', 'EXPIRED', 'REVOKED')),
    attempts INTEGER NOT NULL DEFAULT 0,
    max_attempts INTEGER NOT NULL DEFAULT 5,
    expires_at TEXT NOT NULL,
    approved_by_user_id TEXT,
    approved_at TEXT,
    consumed_device_id TEXT,
    consumed_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_cloud_pairing_merchant ON cloud_device_pairing_challenges(merchant_account_id);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_cloud_pairing_status ON cloud_device_pairing_challenges(status);
--> statement-breakpoint

CREATE TABLE IF NOT EXISTS cloud_auth_challenges (
    id TEXT PRIMARY KEY NOT NULL,
    challenge TEXT NOT NULL UNIQUE,
    merchant_account_id TEXT NOT NULL REFERENCES cloud_merchant_accounts(id) ON DELETE CASCADE,
    device_id TEXT NOT NULL REFERENCES cloud_devices(id) ON DELETE CASCADE,
    status TEXT NOT NULL DEFAULT 'PENDING' CHECK (status IN ('PENDING', 'CONSUMED', 'EXPIRED')),
    expires_at TEXT NOT NULL,
    consumed_at TEXT,
    created_at TEXT NOT NULL
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_cloud_auth_challenges_lookup ON cloud_auth_challenges(challenge, device_id);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_cloud_auth_challenges_status ON cloud_auth_challenges(status);
