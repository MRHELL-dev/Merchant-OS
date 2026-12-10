-- ================================================================================================
-- MERCHANT OS 2.0 — STAGE 2.3B.5: HYBRID OPERATOR AUTHENTICATION FOUNDATION
-- Migration Version: 0013_step23b5_operator_auth
--
-- Tables Altered:
-- 1. cloud_business_users:
--    - password_hash TEXT: Argon2id hashed human operator credential (nullable for backward compatibility)
--    - failed_auth_attempts INTEGER NOT NULL DEFAULT 0: Counter for credential guessing protection
--    - locked_until TEXT: Expiration timestamp ISO-8601 for temporary account lockout
--
-- Invariants & Safety:
-- - Purely additive; preserves all existing cloud devices, merchant accounts, users, and sessions.
-- - Existing business users retain backward compatibility.
-- - Plaintext passwords are NEVER stored in the database.
-- - Statement breakpoints ensure idempotent execution in the SQLite migration runner.
-- ================================================================================================

ALTER TABLE cloud_business_users ADD COLUMN password_hash TEXT;
--> statement-breakpoint
ALTER TABLE cloud_business_users ADD COLUMN failed_auth_attempts INTEGER NOT NULL DEFAULT 0;
--> statement-breakpoint
ALTER TABLE cloud_business_users ADD COLUMN locked_until TEXT;
