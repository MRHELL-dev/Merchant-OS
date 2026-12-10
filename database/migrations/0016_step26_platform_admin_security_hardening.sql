-- Migration: 0016_step26_platform_admin_security_hardening
-- Purpose: Platform Administrator security hardening with single-operator invariant and emergency recovery codes

CREATE TABLE IF NOT EXISTS platform_admin_recovery_codes (
    id TEXT PRIMARY KEY NOT NULL,
    admin_id TEXT NOT NULL REFERENCES platform_admins(id) ON DELETE CASCADE,
    code_hash TEXT NOT NULL UNIQUE,
    is_used INTEGER NOT NULL DEFAULT 0 CHECK (is_used IN (0, 1)),
    used_at TEXT,
    created_at TEXT NOT NULL
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_platform_admin_recovery_codes_admin_id ON platform_admin_recovery_codes(admin_id);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_platform_admin_recovery_codes_is_used ON platform_admin_recovery_codes(is_used);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_platform_admin_recovery_codes_hash ON platform_admin_recovery_codes(code_hash);
--> statement-breakpoint
CREATE UNIQUE INDEX IF NOT EXISTS idx_platform_admins_single_root ON platform_admins(role) WHERE role = 'PLATFORM_ADMIN';
--> statement-breakpoint
CREATE TRIGGER IF NOT EXISTS trg_platform_admins_single_operator
BEFORE INSERT ON platform_admins
WHEN NEW.role = 'PLATFORM_ADMIN' AND (SELECT COUNT(*) FROM platform_admins WHERE role = 'PLATFORM_ADMIN') >= 1
BEGIN
    SELECT RAISE(ABORT, 'Only a single platform administrator is permitted.');
END;

