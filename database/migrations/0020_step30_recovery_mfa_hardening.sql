-- Migration: 0020_step30_recovery_mfa_hardening
-- Purpose: AUD-M1 remediation:
--   1. Add is_revoked and revoked_at columns to platform_admin_passkeys to support factor revocation on recovery
--   2. Add is_revoked and revoked_at columns to platform_admin_totp
--   3. Create platform_admin_pending_totp table for isolated pending recovery TOTP enrollment

ALTER TABLE platform_admin_passkeys ADD COLUMN is_revoked INTEGER NOT NULL DEFAULT 0;
--> statement-breakpoint
ALTER TABLE platform_admin_passkeys ADD COLUMN revoked_at TEXT;
--> statement-breakpoint
ALTER TABLE platform_admin_totp ADD COLUMN is_revoked INTEGER NOT NULL DEFAULT 0;
--> statement-breakpoint
ALTER TABLE platform_admin_totp ADD COLUMN revoked_at TEXT;
--> statement-breakpoint
CREATE TABLE IF NOT EXISTS platform_admin_pending_totp (
    id TEXT PRIMARY KEY NOT NULL,
    admin_id TEXT NOT NULL UNIQUE REFERENCES platform_admins(id) ON DELETE CASCADE,
    recovery_mfa_token_hash TEXT,
    secret_encrypted TEXT NOT NULL,
    algorithm TEXT NOT NULL DEFAULT 'SHA1',
    digits INTEGER NOT NULL DEFAULT 6,
    period INTEGER NOT NULL DEFAULT 30,
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_pa_pending_totp_admin ON platform_admin_pending_totp(admin_id);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_pa_passkeys_revoked ON platform_admin_passkeys(admin_id, is_revoked);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_pa_totp_revoked ON platform_admin_totp(admin_id, is_revoked);
