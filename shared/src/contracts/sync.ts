/**
 * Merchant OS 2.0 - Cloud Synchronization Engine, Outbox, & Worker Contracts
 */

// ============================================================================
// BUILD 06C — Cloud Sync Foundation Contracts
// ============================================================================

export type SyncOperation = "CREATE" | "UPDATE" | "DELETE";
export type OutboxStatus = "PENDING" | "IN_FLIGHT" | "ACKNOWLEDGED" | "FAILED";
export type ConflictResolutionStatus = "UNRESOLVED" | "RESOLVED_LOCAL" | "RESOLVED_REMOTE" | "RESOLVED_MERGED";

export interface SyncEvent<T = unknown> {
  eventId: string;
  merchantAccountId: string;
  businessId: string;
  deviceId: string;
  originDeviceId: string;
  entityType: string;
  entityId: string;
  operation: SyncOperation;
  payload: T;
  schemaVersion: number;
  sequenceNumber?: number | null;
  createdAt: string;
}

export interface OutboxEntry {
  id: string;
  eventId: string;
  merchantAccountId: string;
  businessId: string;
  deviceId: string;
  entityType: string;
  entityId: string;
  operation: SyncOperation;
  payload: string;
  status: OutboxStatus;
  retryCount: number;
  lastError?: string | null;
  nextRetryAt?: string | null;
  createdAt: string;
  updatedAt: string;
}

export type WorkerSyncHealthStatus = "CONNECTED" | "OFFLINE" | "SYNCING" | "FAILED" | "AUTH_REQUIRED";

export interface SyncWorkerStatusDto {
  status: WorkerSyncHealthStatus;
  isOnline: boolean;
  isRunning: boolean;
  lastRunAt?: string | null;
  lastSuccessAt?: string | null;
  lastError?: string | null;
  pendingCount: number;
  failedCount: number;
  conflictCount: number;
  currentCursor: number;
  cloudSequence: number;
  stopReason?: string | null;
}

export type DeviceSyncHealth = "HEALTHY" | "DEGRADED" | "OFFLINE" | "REVOKED";

export interface DeviceSyncStatusDto {
  deviceId: string;
  deviceName: string;
  deviceType: string;
  lastSeenAt?: string | null;
  lastSyncAt?: string | null;
  syncHealth: DeviceSyncHealth;
}

export interface ConflictDetailDto {
  conflictId: string;
  entityType: string;
  entityId: string;
  customerName: string;
  localChange: string;
  cloudChange: string;
  localPayload?: CustomerSyncPayload | null;
  remotePayload?: CustomerSyncPayload | null;
  detectedAt: string;
  resolutionStatus: ConflictResolutionStatus;
}

export interface MerchantSyncObservabilityDto {
  merchantAccountId: string;
  merchantName?: string | null;
  lastSyncAt?: string | null;
  deviceCount: number;
  pendingEvents: number;
  failedEvents: number;
  conflictCount: number;
  lastCloudSequence: number;
}

export interface SyncPushRequest {
  events: SyncEvent[];
  deviceId: string;
  cursor?: number;
  schemaVersion?: number;
}

export interface RejectedEvent {
  eventId: string;
  reason: string;
  errorCode: string;
}

export interface SyncConflictDto {
  id: string;
  merchantAccountId: string;
  businessId: string;
  entityType: string;
  entityId: string;
  localEventId?: string | null;
  remoteEventId?: string | null;
  detectedAt: string;
  resolutionStatus: ConflictResolutionStatus;
  localPayload?: string | null;
  remotePayload?: string | null;
  resolutionPayload?: string | null;
  resolvedAt?: string | null;
  resolvedBy?: string | null;
}

export interface SyncPushResponse {
  acceptedEvents: string[];
  duplicateEvents: string[];
  rejectedEvents: RejectedEvent[];
  conflicts: SyncConflictDto[];
  nextCursor: number;
}

export interface SyncPullRequest {
  cursor: number;
  limit?: number;
}

export interface SyncPullResponse {
  events: SyncEvent[];
  nextCursor: number;
  hasMore: boolean;
}

export interface SyncAckRequest {
  deviceId: string;
  cursor: number;
  eventIds?: string[];
}

export interface SyncAckResponse {
  success: boolean;
  cursor: number;
}

export interface SyncStatusDto {
  merchantAccountId: string;
  deviceId: string;
  lastCloudSequence: number;
  pendingOutboxCount: number;
  failedOutboxCount: number;
  conflictCount: number;
  lastSyncAt?: string | null;
}

export interface CustomerSyncPayload {
  id: string;
  name: string;
  phone?: string | null;
  address?: string | null;
  currentCreditCents: number;
  isActive: boolean;
  version: number;
  createdAt: string;
  updatedAt: string;
}

export interface ResolveConflictInput {
  conflictId: string;
  resolutionStatus: ConflictResolutionStatus;
  resolutionPayload?: string | null;
  resolvedBy: string;
}

export interface WorkerTickResultDto {
  isOffline: boolean;
  isStopped?: boolean;
  pushedCount: number;
  duplicateCount?: number;
  rejectedCount?: number;
  pulledCount: number;
  appliedCount: number;
  conflictsCount: number;
  cursor?: number;
}

export type WorkerTickResult = WorkerTickResultDto;


