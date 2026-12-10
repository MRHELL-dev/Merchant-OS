-- ================================================================================================
-- MERCHANT OS 2.0 — BUILD 06C: CLOUD SYNC FOUNDATION
-- Migration Version: 0009_build06c_cloud_sync
--
-- Tables Created:
-- 1. sync_outbox          — Local device transactional outbox for outgoing change events
-- 2. cloud_sync_events    — Cloud immutable sync event store / inbox with monotonic sequence
-- 3. cloud_sync_cursors   — Cloud device sync sequence checkpoints
-- 4. sync_conflicts       — Conflict registry for unresolved, local, remote, and merged versions
-- 5. sync_local_cursors   — Local device cursor tracking for cloud event pull checkpoints
-- 6. cloud_customers      — Cloud materialized representation for first sync domain (Customer)
--
-- Invariants & Safety:
-- - Purely additive; local SQLite remains the operational source of truth.
-- - No business transactions depend on cloud connectivity.
-- - Business mutations and sync outbox logging are committed atomically in SQLite.
-- - Event idempotency, server-side sequence generation, and strict account isolation enforced.
-- ================================================================================================

-- 1. LOCAL TRANSACTIONAL OUTBOX
CREATE TABLE IF NOT EXISTS sync_outbox (
    id TEXT PRIMARY KEY NOT NULL,
    event_id TEXT NOT NULL UNIQUE,
    merchant_account_id TEXT NOT NULL,
    business_id TEXT NOT NULL,
    device_id TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    operation TEXT NOT NULL CHECK (operation IN ('CREATE', 'UPDATE', 'DELETE')),
    payload TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'PENDING' CHECK (status IN ('PENDING', 'IN_FLIGHT', 'ACKNOWLEDGED', 'FAILED')),
    retry_count INTEGER NOT NULL DEFAULT 0,
    last_error TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_sync_outbox_status ON sync_outbox(status);
CREATE INDEX IF NOT EXISTS idx_sync_outbox_entity ON sync_outbox(entity_type, entity_id);
CREATE INDEX IF NOT EXISTS idx_sync_outbox_merchant ON sync_outbox(merchant_account_id, business_id);

-- 2. CLOUD INBOX / IMMUTABLE EVENT STORE
CREATE TABLE IF NOT EXISTS cloud_sync_events (
    cloud_sequence INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
    event_id TEXT NOT NULL UNIQUE,
    merchant_account_id TEXT NOT NULL REFERENCES cloud_merchant_accounts(id) ON DELETE CASCADE,
    business_id TEXT NOT NULL REFERENCES cloud_businesses(id) ON DELETE CASCADE,
    device_id TEXT NOT NULL REFERENCES cloud_devices(id) ON DELETE CASCADE,
    origin_device_id TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    operation TEXT NOT NULL CHECK (operation IN ('CREATE', 'UPDATE', 'DELETE')),
    payload TEXT NOT NULL,
    schema_version INTEGER NOT NULL DEFAULT 1,
    received_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_cloud_sync_events_merchant_seq ON cloud_sync_events(merchant_account_id, cloud_sequence);
CREATE INDEX IF NOT EXISTS idx_cloud_sync_events_entity ON cloud_sync_events(merchant_account_id, entity_type, entity_id);

-- 3. CLOUD DEVICE SYNC CURSORS
CREATE TABLE IF NOT EXISTS cloud_sync_cursors (
    id TEXT PRIMARY KEY NOT NULL,
    merchant_account_id TEXT NOT NULL REFERENCES cloud_merchant_accounts(id) ON DELETE CASCADE,
    device_id TEXT NOT NULL REFERENCES cloud_devices(id) ON DELETE CASCADE,
    last_synced_sequence INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    UNIQUE(merchant_account_id, device_id)
);

CREATE INDEX IF NOT EXISTS idx_cloud_sync_cursors_merchant ON cloud_sync_cursors(merchant_account_id);

-- 4. CONFLICT REGISTRY
CREATE TABLE IF NOT EXISTS sync_conflicts (
    id TEXT PRIMARY KEY NOT NULL,
    merchant_account_id TEXT NOT NULL,
    business_id TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    local_event_id TEXT,
    remote_event_id TEXT,
    detected_at TEXT NOT NULL,
    resolution_status TEXT NOT NULL DEFAULT 'UNRESOLVED' CHECK (resolution_status IN ('UNRESOLVED', 'RESOLVED_LOCAL', 'RESOLVED_REMOTE', 'RESOLVED_MERGED')),
    local_payload TEXT,
    remote_payload TEXT,
    resolution_payload TEXT,
    resolved_at TEXT,
    resolved_by TEXT
);

CREATE INDEX IF NOT EXISTS idx_sync_conflicts_merchant ON sync_conflicts(merchant_account_id, business_id);
CREATE INDEX IF NOT EXISTS idx_sync_conflicts_entity ON sync_conflicts(entity_type, entity_id);
CREATE INDEX IF NOT EXISTS idx_sync_conflicts_status ON sync_conflicts(resolution_status);

-- 5. LOCAL DEVICE SYNC CURSORS
CREATE TABLE IF NOT EXISTS sync_local_cursors (
    id TEXT PRIMARY KEY NOT NULL,
    merchant_account_id TEXT NOT NULL,
    cursor_type TEXT NOT NULL DEFAULT 'PULL',
    last_sequence INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    UNIQUE(merchant_account_id, cursor_type)
);

-- 6. CLOUD MATERIALIZED CUSTOMER REPOSITORY (FIRST SYNC DOMAIN)
CREATE TABLE IF NOT EXISTS cloud_customers (
    id TEXT NOT NULL,
    merchant_account_id TEXT NOT NULL REFERENCES cloud_merchant_accounts(id) ON DELETE CASCADE,
    business_id TEXT NOT NULL REFERENCES cloud_businesses(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    phone TEXT,
    address TEXT,
    current_credit_cents INTEGER NOT NULL DEFAULT 0,
    is_active INTEGER NOT NULL DEFAULT 1,
    version INTEGER NOT NULL DEFAULT 1,
    last_modified_by_device TEXT NOT NULL,
    last_event_id TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY(merchant_account_id, id)
);

CREATE INDEX IF NOT EXISTS idx_cloud_customers_merchant ON cloud_customers(merchant_account_id, business_id);
CREATE INDEX IF NOT EXISTS idx_cloud_customers_phone ON cloud_customers(merchant_account_id, phone);
