-- Migration: 0018_step28_mandatory_mfa_enforcement
-- Purpose: Restricted recovery MFA re-enrollment challenge tokens (strictly additive; preserves all existing tables and data)

CREATE TABLE IF NOT EXISTS platform_admin_recovery_mfa_challenges (
    id TEXT PRIMARY KEY NOT NULL,
    admin_id TEXT NOT NULL REFERENCES platform_admins(id) ON DELETE CASCADE,
    challenge_token_hash TEXT NOT NULL UNIQUE,
    expires_at TEXT NOT NULL,
    is_used INTEGER NOT NULL DEFAULT 0 CHECK (is_used IN (0, 1)),
    used_at TEXT,
    created_at TEXT NOT NULL
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_pa_recov_mfa_admin ON platform_admin_recovery_mfa_challenges(admin_id);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_pa_recov_mfa_hash ON platform_admin_recovery_mfa_challenges(challenge_token_hash);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_pa_recov_mfa_expires ON platform_admin_recovery_mfa_challenges(expires_at);
