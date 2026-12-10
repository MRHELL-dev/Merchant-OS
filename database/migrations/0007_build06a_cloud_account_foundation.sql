-- ================================================================================================
-- MERCHANT OS 2.0 — BUILD 06A: CLOUD ACCOUNT BACKEND FOUNDATION
-- Migration Version: 0007_build06a_cloud_account_foundation
--
-- Tables Created:
-- 1. cloud_merchant_accounts — Cloud representation of sovereign merchant accounts
-- 2. cloud_businesses        — Cloud representation of merchant store/business entities
-- 3. cloud_business_users   — Cloud business user identity mapping and role assignments
-- 4. cloud_devices          — Cloud registered device records and presence tracking
-- 5. cloud_sessions         — Cloud access tokens (hashed only) and session lifecycle
-- 6. cloud_subscriptions    — Account-level subscription metadata for future control-plane coordination
-- 7. cloud_audit_logs       — Centralized audit logging for cloud security and access events
--
-- Safety & Invariants:
-- - Purely additive; preserves all existing business, transaction, identity, and subscription data.
-- - Plaintext access tokens are NEVER stored in the database (only cryptographically secure hashes).
-- - Foreign keys, indexes, and unique constraints enforce strict referential integrity.
-- ================================================================================================

-- 1. CLOUD MERCHANT ACCOUNTS
CREATE TABLE IF NOT EXISTS cloud_merchant_accounts (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT,
    status TEXT NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE', 'SUSPENDED', 'CLOSED')),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_cloud_merchant_accounts_status ON cloud_merchant_accounts(status);

-- 2. CLOUD BUSINESSES
CREATE TABLE IF NOT EXISTS cloud_businesses (
    id TEXT PRIMARY KEY NOT NULL,
    merchant_account_id TEXT NOT NULL REFERENCES cloud_merchant_accounts(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE', 'INACTIVE')),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_cloud_businesses_merchant ON cloud_businesses(merchant_account_id);
CREATE INDEX IF NOT EXISTS idx_cloud_businesses_status ON cloud_businesses(status);

-- 3. CLOUD BUSINESS USERS
CREATE TABLE IF NOT EXISTS cloud_business_users (
    id TEXT PRIMARY KEY NOT NULL,
    merchant_account_id TEXT NOT NULL REFERENCES cloud_merchant_accounts(id) ON DELETE CASCADE,
    business_id TEXT NOT NULL REFERENCES cloud_businesses(id) ON DELETE CASCADE,
    user_id TEXT NOT NULL,
    role TEXT NOT NULL DEFAULT 'EMPLOYEE' CHECK (role IN ('OWNER', 'EMPLOYEE')),
    status TEXT NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE', 'DISABLED')),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(business_id, user_id)
);

CREATE INDEX IF NOT EXISTS idx_cloud_business_users_merchant ON cloud_business_users(merchant_account_id);
CREATE INDEX IF NOT EXISTS idx_cloud_business_users_lookup ON cloud_business_users(merchant_account_id, user_id);
CREATE INDEX IF NOT EXISTS idx_cloud_business_users_role ON cloud_business_users(role);

-- 4. CLOUD DEVICES
CREATE TABLE IF NOT EXISTS cloud_devices (
    id TEXT PRIMARY KEY NOT NULL,
    merchant_account_id TEXT NOT NULL REFERENCES cloud_merchant_accounts(id) ON DELETE CASCADE,
    device_type TEXT NOT NULL DEFAULT 'DESKTOP' CHECK (device_type IN ('DESKTOP', 'TABLET', 'MOBILE', 'TERMINAL')),
    device_name TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE', 'REVOKED')),
    last_authenticated_at TEXT,
    last_seen_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_cloud_devices_merchant ON cloud_devices(merchant_account_id);
CREATE INDEX IF NOT EXISTS idx_cloud_devices_status ON cloud_devices(status);

-- 5. CLOUD SESSIONS
CREATE TABLE IF NOT EXISTS cloud_sessions (
    id TEXT PRIMARY KEY NOT NULL,
    session_token_hash TEXT NOT NULL UNIQUE,
    merchant_account_id TEXT NOT NULL REFERENCES cloud_merchant_accounts(id) ON DELETE CASCADE,
    business_id TEXT NOT NULL REFERENCES cloud_businesses(id) ON DELETE CASCADE,
    business_user_id TEXT NOT NULL REFERENCES cloud_business_users(id) ON DELETE CASCADE,
    device_id TEXT NOT NULL REFERENCES cloud_devices(id) ON DELETE CASCADE,
    role TEXT NOT NULL CHECK (role IN ('OWNER', 'EMPLOYEE')),
    status TEXT NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE', 'EXPIRED', 'REVOKED')),
    expires_at TEXT NOT NULL,
    revoked_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_cloud_sessions_token_hash ON cloud_sessions(session_token_hash);
CREATE INDEX IF NOT EXISTS idx_cloud_sessions_merchant ON cloud_sessions(merchant_account_id);
CREATE INDEX IF NOT EXISTS idx_cloud_sessions_status ON cloud_sessions(status);
CREATE INDEX IF NOT EXISTS idx_cloud_sessions_device ON cloud_sessions(device_id);

-- 6. CLOUD SUBSCRIPTIONS (Account-level metadata coordination)
CREATE TABLE IF NOT EXISTS cloud_subscriptions (
    id TEXT PRIMARY KEY NOT NULL,
    merchant_account_id TEXT NOT NULL REFERENCES cloud_merchant_accounts(id) ON DELETE CASCADE,
    plan_code TEXT NOT NULL DEFAULT 'PRO',
    status TEXT NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE', 'TRIAL', 'EXPIRED', 'CANCELLED')),
    started_at TEXT NOT NULL,
    expires_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_cloud_subscriptions_merchant ON cloud_subscriptions(merchant_account_id);
CREATE INDEX IF NOT EXISTS idx_cloud_subscriptions_status ON cloud_subscriptions(status);

-- 7. CLOUD AUDIT LOGS
CREATE TABLE IF NOT EXISTS cloud_audit_logs (
    id TEXT PRIMARY KEY NOT NULL,
    merchant_account_id TEXT NOT NULL,
    actor_user_id TEXT,
    device_id TEXT,
    action TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id TEXT,
    details TEXT,
    ip_address TEXT,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_cloud_audit_logs_merchant ON cloud_audit_logs(merchant_account_id);
CREATE INDEX IF NOT EXISTS idx_cloud_audit_logs_action ON cloud_audit_logs(action);
CREATE INDEX IF NOT EXISTS idx_cloud_audit_logs_created ON cloud_audit_logs(created_at);

-- 8. COMPATIBILITY BACKFILL: Seed cloud entities from existing local records if present
INSERT OR IGNORE INTO cloud_merchant_accounts (id, name, status, created_at, updated_at)
SELECT id, 'Local Sovereign Store', status, created_at, updated_at
FROM merchant_accounts
WHERE EXISTS (SELECT 1 FROM sqlite_master WHERE type='table' AND name='merchant_accounts');

INSERT OR IGNORE INTO cloud_businesses (id, merchant_account_id, name, status, created_at, updated_at)
SELECT id, merchant_account_id, name, 'ACTIVE', created_at, updated_at
FROM businesses
WHERE EXISTS (SELECT 1 FROM sqlite_master WHERE type='table' AND name='businesses');

INSERT OR IGNORE INTO cloud_business_users (id, merchant_account_id, business_id, user_id, role, status, created_at, updated_at)
SELECT bu.id, b.merchant_account_id, bu.business_id, bu.user_id,
       CASE WHEN bu.role IN ('OWNER', 'ADMIN') THEN 'OWNER' ELSE 'EMPLOYEE' END,
       bu.status, bu.created_at, bu.updated_at
FROM business_users bu
JOIN businesses b ON bu.business_id = b.id
WHERE EXISTS (SELECT 1 FROM sqlite_master WHERE type='table' AND name='business_users')
  AND EXISTS (SELECT 1 FROM sqlite_master WHERE type='table' AND name='businesses');

INSERT OR IGNORE INTO cloud_devices (id, merchant_account_id, device_type, device_name, status, last_authenticated_at, last_seen_at, created_at, updated_at)
SELECT id, merchant_account_id, device_type, device_name, status, last_seen_at, last_seen_at, registered_at, last_seen_at
FROM devices
WHERE EXISTS (SELECT 1 FROM sqlite_master WHERE type='table' AND name='devices');
