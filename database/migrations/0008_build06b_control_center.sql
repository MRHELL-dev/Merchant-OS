-- ================================================================================================
-- MERCHANT OS 2.0 — BUILD 06B: MERCHANT CONTROL CENTER
-- Migration Version: 0008_build06b_control_center
--
-- Tables Created:
-- 1. platform_admins          — Platform-level administrator identities & roles (PLATFORM_ADMIN, PLATFORM_SUPPORT)
-- 2. platform_admin_sessions — Platform administrator session tokens (hashed only) and lifecycles
--
-- Invariants & Safety:
-- - Purely additive; strictly separate from merchant users and merchant businesses.
-- - Plaintext session tokens and passwords are NEVER persisted in plaintext.
-- - Foreign keys, indexes, and unique constraints enforce complete platform boundary integrity.
-- ================================================================================================

-- 1. PLATFORM ADMINISTRATORS
CREATE TABLE IF NOT EXISTS platform_admins (
    id TEXT PRIMARY KEY NOT NULL,
    username TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    full_name TEXT NOT NULL,
    role TEXT NOT NULL DEFAULT 'PLATFORM_ADMIN' CHECK (role IN ('PLATFORM_ADMIN', 'PLATFORM_SUPPORT')),
    status TEXT NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE', 'SUSPENDED')),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_platform_admins_username ON platform_admins(username);
CREATE INDEX IF NOT EXISTS idx_platform_admins_status ON platform_admins(status);
CREATE INDEX IF NOT EXISTS idx_platform_admins_role ON platform_admins(role);

-- 2. PLATFORM ADMIN SESSIONS
CREATE TABLE IF NOT EXISTS platform_admin_sessions (
    id TEXT PRIMARY KEY NOT NULL,
    admin_id TEXT NOT NULL REFERENCES platform_admins(id) ON DELETE CASCADE,
    session_token_hash TEXT NOT NULL UNIQUE,
    role TEXT NOT NULL CHECK (role IN ('PLATFORM_ADMIN', 'PLATFORM_SUPPORT')),
    status TEXT NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE', 'EXPIRED', 'REVOKED')),
    expires_at TEXT NOT NULL,
    revoked_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_platform_admin_sessions_token_hash ON platform_admin_sessions(session_token_hash);
CREATE INDEX IF NOT EXISTS idx_platform_admin_sessions_admin ON platform_admin_sessions(admin_id);
CREATE INDEX IF NOT EXISTS idx_platform_admin_sessions_status ON platform_admin_sessions(status);
