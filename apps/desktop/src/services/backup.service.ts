/**
 * Backup & Recovery IPC Service
 * 
 * Provides typed operations for local SQLite database backups, auto-backup settings,
 * archive validation, and database restoration via Tauri IPC.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  BackupStatusDto,
  BackupSettings,
  BackupMetadata,
  BackupValidationResult,
  RestoreBackupResult,
  ToggleAutoBackupInput,
  CreateManualBackupInput,
  ValidateBackupInput,
  RestoreBackupInput,
  TriggerAutoBackupInput,
} from "@merchant-os/shared";

/**
 * Retrieves the current offline backup status, including configuration settings
 * and the list of available backup archives.
 */
export async function getBackupStatus(): Promise<BackupStatusDto> {
  return invoke<BackupStatusDto>("get_backup_status");
}

/**
 * Updates the automated local SQLite backup schedule and retention policy.
 */
export async function toggleAutoBackup(input: ToggleAutoBackupInput): Promise<BackupSettings> {
  return invoke<BackupSettings>("toggle_auto_backup", { input });
}

/**
 * Creates an immediate, atomic WAL-consistent manual backup snapshot.
 */
export async function createManualBackup(input: CreateManualBackupInput): Promise<BackupMetadata> {
  return invoke<BackupMetadata>("create_manual_backup", { input });
}

/**
 * Triggers the automatic background backup cycle if due.
 */
export async function triggerAutoBackup(input?: TriggerAutoBackupInput): Promise<BackupMetadata | null> {
  return invoke<BackupMetadata | null>("trigger_auto_backup", { input: input ?? {} });
}

/**
 * Validates the cryptographic checksum, SQLite schema integrity, foreign keys,
 * and manifest compatibility of a backup archive file without applying it.
 */
export async function validateBackup(input: ValidateBackupInput): Promise<BackupValidationResult> {
  return invoke<BackupValidationResult>("validate_backup", { input });
}

/**
 * Restores the local database from a verified backup archive within an atomic transaction.
 */
export async function restoreBackup(input: RestoreBackupInput): Promise<RestoreBackupResult> {
  return invoke<RestoreBackupResult>("restore_backup", { input });
}

export const backupService = {
  getBackupStatus,
  toggleAutoBackup,
  createManualBackup,
  triggerAutoBackup,
  validateBackup,
  restoreBackup,
};

