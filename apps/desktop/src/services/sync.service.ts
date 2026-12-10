/**
 * Cloud Sync, Sync Worker & Conflict Resolution IPC Service
 *
 * Provides typed operations for inspecting sync daemon health, triggering manual sync ticks,
 * querying peer device sync statuses, detecting/resolving concurrency conflicts, retrying
 * failed outbox events, and monitoring merchant sync observability via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  SyncWorkerStatusDto,
  DeviceSyncStatusDto,
  ConflictDetailDto,
  ResolveConflictInput,
  WorkerTickResultDto,
  MerchantSyncObservabilityDto,
  SyncStatusDto,
} from "@merchant-os/shared";

/**
 * Retrieves the current health, status, and queue telemetry of the global sync worker daemon.
 */
export async function getSyncWorkerStatus(): Promise<SyncWorkerStatusDto> {
  return invoke<SyncWorkerStatusDto>("sync_worker_get_status");
}

/**
 * Retrieves the synchronization health and last-seen telemetry of all peer devices
 * registered under the authenticated merchant account.
 */
export async function getDeviceSyncStatuses(
  token: string
): Promise<DeviceSyncStatusDto[]> {
  return invoke<DeviceSyncStatusDto[]>("sync_get_device_statuses", { token });
}

/**
 * Retrieves all unresolved and historical concurrency conflict records for the merchant account.
 */
export async function listSyncConflicts(
  token: string
): Promise<ConflictDetailDto[]> {
  return invoke<ConflictDetailDto[]>("sync_list_conflicts", { token });
}

/**
 * Triggers an immediate foreground execution cycle of the sync worker daemon,
 * processing outbound pending events and pulling incoming remote changes.
 */
export async function tickSyncWorkerNow(): Promise<WorkerTickResultDto> {
  return invoke<WorkerTickResultDto>("sync_worker_tick_now");
}

/**
 * Resets failed outbox events back to PENDING status for immediate retry.
 */
export async function retryFailedSyncEvents(token: string): Promise<number> {
  return invoke<number>("sync_retry_failed_events", { token });
}

/**
 * Toggles the online/offline simulation mode for the sync worker daemon.
 */
export async function setSyncWorkerOnline(online: boolean): Promise<void> {
  return invoke<void>("sync_worker_set_online", { online });
}

/**
 * Resolves a concurrency conflict between local SQLite state and remote cloud state,
 * recording the merchant's explicit resolution choice (LOCAL, REMOTE, or MERGED).
 */
export async function resolveSyncConflict(
  token: string,
  input: ResolveConflictInput
): Promise<void> {
  return invoke<void>("sync_resolve_conflict", { token, input });
}

/**
 * Retrieves aggregate sync engine observability metrics for a specific merchant account
 * (used in platform administration and control center dashboards).
 */
export async function getMerchantSyncObservability(
  adminToken: string,
  merchantId: string
): Promise<MerchantSyncObservabilityDto> {
  return invoke<MerchantSyncObservabilityDto>(
    "control_center_get_merchant_sync_observability",
    {
      adminToken,
      merchantId,
    }
  );
}

/**
 * Starts the global background sync worker daemon with the provided session token.
 */
export async function startSyncWorker(token: string): Promise<void> {
  return invoke<void>("sync_worker_start", { token });
}

/**
 * Stops the global background sync worker daemon.
 */
export async function stopSyncWorker(): Promise<void> {
  return invoke<void>("sync_worker_stop");
}

/**
 * Retrieves overall sync outbox and sequence status for a merchant account.
 */
export async function getSyncStatus(token: string): Promise<SyncStatusDto> {
  return invoke<SyncStatusDto>("sync_get_status", { token });
}

export const syncService = {
  getSyncWorkerStatus,
  getDeviceSyncStatuses,
  listSyncConflicts,
  tickSyncWorkerNow,
  retryFailedSyncEvents,
  setSyncWorkerOnline,
  resolveSyncConflict,
  getMerchantSyncObservability,
  startSyncWorker,
  stopSyncWorker,
  getSyncStatus,
};

