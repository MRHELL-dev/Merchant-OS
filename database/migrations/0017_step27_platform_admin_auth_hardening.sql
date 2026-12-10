-- Migration: 0017_step27_platform_admin_auth_hardening
-- Purpose: Platform Administrator WebAuthn/Passkeys, TOTP 2FA, auth challenges, and rate limiting

-- 1. Passkey / WebAuthn credentials
CREATE TABLE IF NOT EXISTS platform_admin_passkeys (
    id TEXT PRIMARY KEY NOT NULL,
    admin_id TEXT NOT NULL REFERENCES platform_admins(id) ON DELETE CASCADE,
    credential_id TEXT NOT NULL UNIQUE,
    public_key TEXT NOT NULL,
    algorithm TEXT NOT NULL DEFAULT 'ES256',
    sign_count INTEGER NOT NULL DEFAULT 0,
    device_name TEXT NOT NULL,
    created_at TEXT NOT NULL,
    last_used_at TEXT
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_platform_admin_passkeys_admin_id ON platform_admin_passkeys(admin_id);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_platform_admin_passkeys_cred_id ON platform_admin_passkeys(credential_id);

-- 2. TOTP configuration
--> statement-breakpoint
CREATE TABLE IF NOT EXISTS platform_admin_totp (
    id TEXT PRIMARY KEY NOT NULL,
    admin_id TEXT NOT NULL UNIQUE REFERENCES platform_admins(id) ON DELETE CASCADE,
    secret_encrypted TEXT NOT NULL,
    algorithm TEXT NOT NULL DEFAULT 'SHA1',
    digits INTEGER NOT NULL DEFAULT 6,
    period INTEGER NOT NULL DEFAULT 30,
    is_confirmed INTEGER NOT NULL DEFAULT 0 CHECK (is_confirmed IN (0, 1)),
    last_used_timestep INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_platform_admin_totp_admin_id ON platform_admin_totp(admin_id);

-- 3. Authentication & challenge tokens (WebAuthn registration, login, and recovery tokens)
--> statement-breakpoint
CREATE TABLE IF NOT EXISTS platform_admin_auth_challenges (
    id TEXT PRIMARY KEY NOT NULL,
    admin_id TEXT REFERENCES platform_admins(id) ON DELETE CASCADE,
    challenge_token TEXT NOT NULL UNIQUE,
    challenge_type TEXT NOT NULL CHECK (challenge_type IN ('WEBAUTHN_REG', 'WEBAUTHN_AUTH', 'PRE_AUTH_LOGIN', 'RECOVERY')),
    rp_id TEXT NOT NULL,
    origin TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    is_used INTEGER NOT NULL DEFAULT 0 CHECK (is_used IN (0, 1)),
    created_at TEXT NOT NULL
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_platform_admin_auth_challenges_token ON platform_admin_auth_challenges(challenge_token);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_platform_admin_auth_challenges_admin ON platform_admin_auth_challenges(admin_id);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_platform_admin_auth_challenges_expires ON platform_admin_auth_challenges(expires_at);

-- 4. Rate limiting state
--> statement-breakpoint
CREATE TABLE IF NOT EXISTS platform_admin_rate_limits (
    id TEXT PRIMARY KEY NOT NULL,
    action_key TEXT NOT NULL UNIQUE,
    attempt_count INTEGER NOT NULL DEFAULT 1,
    first_attempt_at TEXT NOT NULL,
    last_attempt_at TEXT NOT NULL,
    locked_until TEXT
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_platform_admin_rate_limits_key ON platform_admin_rate_limits(action_key);

