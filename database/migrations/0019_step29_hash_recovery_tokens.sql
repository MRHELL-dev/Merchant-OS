-- Migration: 0019_step29_hash_recovery_tokens
-- Purpose: AUD-H3 remediation — invalidate and scrub any legacy unhashed plaintext Step 1
--          recovery tokens ('tok_recov_*') in platform_admin_auth_challenges so no raw
--          recovery token material remains persisted in SQLite. Unrelated challenge records
--          (PRE_AUTH_LOGIN, WEBAUTHN_REG, WEBAUTHN_AUTH, and SHA-256-hashed RECOVERY rows)
--          are preserved untouched.

UPDATE platform_admin_auth_challenges
SET is_used = 1,
    challenge_token = 'legacy_invalidated_' || id
WHERE challenge_type = 'RECOVERY'
  AND substr(challenge_token, 1, 10) = 'tok_recov_';
