/**
 * Merchant OS - Offline Backup & Disaster Recovery Contracts
 */

// ==============================================================================================
// BUILD 12: OFFLINE SYNC & BACKUP CONTRACTS
// ==============================================================================================

export type BackupType = "MANUAL" | "AUTO";

export interface BackupManifest {
  backupFormatVersion: number;
  appVersion: string;
  createdAt: string;
  backupType: BackupType;
  businessId: string;
  businessName: string;
  checksumSha256: string;
  tableCounts: Record<string, number>;
  totalRecords: number;
  payloadSizeBytes: number;
}

export interface BackupMetadata {
  id: string;
  backupType: BackupType;
  backupFormatVersion: number;
  appVersion: string;
  createdAt: string;
  businessId: string;
  businessName: string;
  checksumSha256: string;
  fileSizeBytes: number;
  payloadSizeBytes: number;
  tableCounts: Record<string, number>;
  totalRecords: number;
  fileName: string;
}

export interface BackupSettings {
  autoBackupEnabled: boolean;
  retentionLimit: number; // 7
  lastBackupAt: string | null;
  lastAutoBackupAt: string | null;
  isInternetAvailable: boolean;
  totalBackupsCount: number;
  autoBackupsCount: number;
  manualBackupsCount: number;
  corruptedFilesCount?: number;
}

export interface BackupValidationResult {
  isValid: boolean;
  manifest: BackupManifest | null;
  integrityCheckPassed: boolean;
  foreignKeyCheckPassed: boolean;
  schemaTablesPassed: boolean;
  businessInvariantsPassed: boolean;
  tablesFound: string[];
  compatibilityStatus: "COMPATIBLE" | "INCOMPATIBLE" | "CORRUPTED";
  errors: string[];
}

export interface CreateBackupResult {
  success: boolean;
  metadata: BackupMetadata;
  removedOldestAutoBackupFileName?: string | null;
}

export interface RestoreBackupResult {
  success: boolean;
  backupId: string;
  restoredAt: string;
  tableCounts: Record<string, number>;
  totalRecords: number;
  verificationPassed: boolean;
  rolledBack: boolean;
  sessionInvalidated?: boolean;
  message: string;
}

export interface ExportBackupInput {
  fileName: string;
}

export interface ExportBackupResult {
  fileName: string;
  contentJson: string;
  fileSizeBytes: number;
  /** Embedded SQLite snapshot SHA-256 (manifest.checksumSha256). */
  checksumSha256: string;
  /** Complete .mosbackup JSON archive SHA-256 over raw UTF-8 file bytes. */
  archiveSha256?: string;
}

export interface RecoveryBackupContentInput {
  contentJson: string;
}

export interface ImportBackupInput {
  contentJson: string;
}

export interface ToggleAutoBackupInput {
  enabled: boolean;
}

export interface CreateManualBackupInput {
  note?: string;
}

export interface TriggerAutoBackupInput {
  isInternetAvailable?: boolean;
}

export interface RestoreBackupInput {
  fileName: string;
}

export interface ValidateBackupInput {
  fileName: string;
}

export interface BackupStatusDto {
  settings: BackupSettings;
  backups: BackupMetadata[];
}

