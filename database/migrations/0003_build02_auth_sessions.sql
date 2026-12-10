-- MERCHANT OS 2.0 — BUILD 02: AUTHENTICATION & SESSION FOUNDATION
-- Establishes OTP challenge lifecycle and authenticated sessions with foreign-key constraints.

CREATE TABLE IF NOT EXISTS otp_challenges (
    id TEXT PRIMARY KEY NOT NULL,
    mobile_number TEXT NOT NULL,
    otp_hash TEXT NOT NULL,
    salt TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'PENDING' CHECK(status IN ('PENDING', 'VERIFIED', 'EXPIRED', 'EXHAUSTED', 'INVALIDATED')),
    attempts INTEGER NOT NULL DEFAULT 0,
    max_attempts INTEGER NOT NULL DEFAULT 3,
    expires_at TEXT NOT NULL,
    created_at TEXT NOT NULL,
    verified_at TEXT
);

CREATE INDEX IF NOT EXISTS idx_otp_challenges_mobile ON otp_challenges(mobile_number, status);
CREATE INDEX IF NOT EXISTS idx_otp_challenges_created ON otp_challenges(created_at);

CREATE TABLE IF NOT EXISTS auth_sessions (
    id TEXT PRIMARY KEY NOT NULL,
    session_token_hash TEXT NOT NULL UNIQUE,
    merchant_account_id TEXT NOT NULL REFERENCES merchant_accounts(id) ON DELETE RESTRICT,
    device_id TEXT NOT NULL REFERENCES devices(id) ON DELETE RESTRICT,
    business_user_id TEXT REFERENCES business_users(id) ON DELETE RESTRICT,
    user_id TEXT REFERENCES users(id) ON DELETE RESTRICT,
    status TEXT NOT NULL DEFAULT 'ACTIVE' CHECK(status IN ('ACTIVE', 'EXPIRED', 'REVOKED')),
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    last_activity_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_auth_sessions_merchant_account ON auth_sessions(merchant_account_id);
CREATE INDEX IF NOT EXISTS idx_auth_sessions_device ON auth_sessions(device_id);
CREATE INDEX IF NOT EXISTS idx_auth_sessions_token_hash ON auth_sessions(session_token_hash);
CREATE INDEX IF NOT EXISTS idx_auth_sessions_status ON auth_sessions(status, expires_at);
