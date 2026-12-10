use serde::{Deserialize, Serialize};
use std::fmt;

/// Non-sensitive metadata about the enrolled device identity.
/// Note: The private signing key is NEVER contained in this structure.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceIdentityMetadata {
    pub device_id: String,
    pub merchant_account_id: String,
    pub public_key_hex: String,
    pub created_at: String,
    pub storage_provider: String,
}

impl fmt::Debug for DeviceIdentityMetadata {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceIdentityMetadata")
            .field("device_id", &self.device_id)
            .field("merchant_account_id", &self.merchant_account_id)
            .field("public_key_hex", &self.public_key_hex)
            .field("created_at", &self.created_at)
            .field("storage_provider", &self.storage_provider)
            .finish()
    }
}

/// DTO exposed to IPC callers reporting device keystore status.
/// Contains ZERO sensitive or private cryptographic material.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceKeystoreStatusDto {
    pub is_enrolled: bool,
    pub device_id: Option<String>,
    pub public_key: Option<String>,
    pub storage_provider: String,
    pub is_os_backed: bool,
}

/// Outcome of a migration attempt from legacy ordinary state into secure storage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrationOutcome {
    /// No legacy key was found; nothing to migrate.
    NoLegacyKeyFound,
    /// Secure keystore already holds an authoritative identity; legacy state ignored.
    AlreadyMigrated,
    /// Legacy key was successfully validated, encrypted in secure storage, verified, and retired.
    MigratedSuccessfully {
        device_id: String,
        public_key_hex: String,
    },
}

