-- ================================================================================================
-- MERCHANT OS 2.0 — STAGE 2.3B.4-FIX: USER IDENTITY CHALLENGE BINDING & DEVICE ROLE ENFORCEMENT
-- Migration Version: 0012_step23b4_user_challenge_binding
--
-- Tables Altered:
-- 1. cloud_auth_challenges: Altered with user_id TEXT column bound to the authenticating user
-- 2. cloud_devices: Altered with optional device_role TEXT column for role-constrained employee devices
--
-- Invariants & Safety:
-- - Purely additive; preserves all existing cloud devices, merchant accounts, and sessions.
-- - Existing challenges and devices retain backward compatibility.
-- - Statement breakpoints ensure idempotent execution in the SQLite migration runner.
-- ================================================================================================

ALTER TABLE cloud_auth_challenges ADD COLUMN user_id TEXT;
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_cloud_auth_challenges_user ON cloud_auth_challenges(user_id);
--> statement-breakpoint
ALTER TABLE cloud_devices ADD COLUMN device_role TEXT;
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_cloud_devices_role ON cloud_devices(device_role);
