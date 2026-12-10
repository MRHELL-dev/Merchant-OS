-- ================================================================================================
-- MERCHANT OS 2.0 — BUILD 06D: BACKGROUND SYNC ENGINE + RETRY WORKER
-- Migration Version: 0010_build06d_sync_worker
--
-- Additions:
-- 1. sync_outbox: add next_retry_at column for backoff scheduling
-- 2. index idx_sync_outbox_retry: for fast query of retryable pending events
--
-- Invariants & Safety:
-- - Purely additive.
-- - No modifications to historical migrations 0000-0009.
-- ================================================================================================

ALTER TABLE sync_outbox ADD COLUMN next_retry_at TEXT;
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_sync_outbox_retry ON sync_outbox(status, next_retry_at);
