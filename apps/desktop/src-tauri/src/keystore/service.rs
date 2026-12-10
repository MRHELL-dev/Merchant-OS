use ed25519_dalek::{Signer, SigningKey};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use crate::cloud::crypto;
use crate::keystore::error::KeystoreError;
use crate::keystore::models::{DeviceIdentityMetadata, DeviceKeystoreStatusDto};
use crate::keystore::provider::KeystoreProvider;

#[cfg(target_os = "windows")]
use crate::keystore::provider::WindowsDpapiProvider;

#[cfg(not(target_os = "windows"))]
use crate::keystore::provider::FileProtectedProvider;

const KEY_LABEL: &str = "device_signing_key";
const METADATA_FILENAME: &str = "device_identity.meta.json";

/// Secure manager for desktop terminal cryptographic identity and persistent Ed25519 private key.
pub struct DeviceKeystore {
    storage_dir: PathBuf,
    metadata_path: PathBuf,
    provider: Arc<dyn KeystoreProvider>,
}

impl DeviceKeystore {
    /// Creates a new `DeviceKeystore` using the specified custom provider and storage directory.
    pub fn new(storage_dir: PathBuf, provider: Arc<dyn KeystoreProvider>) -> Self {
        let metadata_path = storage_dir.join(METADATA_FILENAME);
        Self {
            storage_dir,
            metadata_path,
            provider,
        }
    }

    /// Automatically instantiates the platform-appropriate OS-backed secure keystore:
    /// - Windows: Windows DPAPI provider
    /// - macOS / Linux: FileProtectedProvider (with restrictive 0600 POSIX permissions)
    pub fn default_for_platform(storage_dir: PathBuf) -> Self {
        #[cfg(target_os = "windows")]
        let provider: Arc<dyn KeystoreProvider> =
            Arc::new(WindowsDpapiProvider::new(storage_dir.clone()));

        #[cfg(not(target_os = "windows"))]
        let provider: Arc<dyn KeystoreProvider> =
            Arc::new(FileProtectedProvider::new(storage_dir.clone()));

        Self::new(storage_dir, provider)
    }

    /// Returns the active storage directory.
    pub fn storage_dir(&self) -> &std::path::Path {
        &self.storage_dir
    }

    /// Returns the name of the underlying storage provider.
    pub fn provider_name(&self) -> &'static str {
        self.provider.name()
    }

    /// Returns true if the device already has an enrolled identity.
    pub fn has_enrolled_identity(&self) -> bool {
        match self.provider.retrieve_decrypted(KEY_LABEL) {
            Ok(Some(bytes)) => bytes.len() == 32 && self.metadata_path.exists(),
            _ => false,
        }
    }

    /// Generates a fresh 32-byte Ed25519 signing key securely using OS entropy,
    /// encrypts it into OS-backed secure storage, and records non-sensitive metadata.
    /// Strictly rejects if a key is already enrolled to prevent silent replacement.
    pub fn generate_and_enroll_device(
        &self,
        device_id: &str,
        merchant_account_id: &str,
    ) -> Result<DeviceIdentityMetadata, KeystoreError> {
        let trimmed_device = device_id.trim();
        let trimmed_merchant = merchant_account_id.trim();

        if trimmed_device.is_empty() || trimmed_merchant.is_empty() {
            return Err(KeystoreError::CryptoError(
                "device_id and merchant_account_id must be non-empty".to_string(),
            ));
        }

        if self.has_enrolled_identity() {
            return Err(KeystoreError::KeyAlreadyExists(format!(
                "Device identity already exists for device '{}'. Silent key replacement is prohibited.",
                trimmed_device
            )));
        }

        // Generate 32-byte cryptographically secure keypair using OS entropy
        let (signing_key, public_key_hex) = crypto::generate_ed25519_keypair();

        self.store_key_and_metadata(
            trimmed_device,
            trimmed_merchant,
            &signing_key,
            &public_key_hex,
        )
    }

    /// Returns the existing device identity metadata, or generates and enrolls a new unique
    /// device identity for this physical installation if none exists yet.
    /// Strictly reuses existing key material if already enrolled.
    pub fn get_or_create_device_identity(
        &self,
        merchant_account_id: &str,
    ) -> Result<DeviceIdentityMetadata, KeystoreError> {
        if let Ok(Some(meta)) = self.get_device_identity_info() {
            return Ok(meta);
        }

        // Generate a cryptographically unique device ID for this physical installation
        let new_device_id = crate::identity::models::generate_device_id();
        self.generate_and_enroll_device(&new_device_id, merchant_account_id)
    }

    /// Enrolls an existing known signing key into secure storage (used during pairing or recovery).
    /// Prohibits silent overwriting if a key already exists.
    pub fn enroll_existing_device_key(
        &self,
        device_id: &str,
        merchant_account_id: &str,
        signing_key: &SigningKey,
    ) -> Result<DeviceIdentityMetadata, KeystoreError> {
        let trimmed_device = device_id.trim();
        let trimmed_merchant = merchant_account_id.trim();

        if trimmed_device.is_empty() || trimmed_merchant.is_empty() {
            return Err(KeystoreError::CryptoError(
                "device_id and merchant_account_id must be non-empty".to_string(),
            ));
        }

        if self.has_enrolled_identity() {
            return Err(KeystoreError::KeyAlreadyExists(format!(
                "Device identity already exists for device '{}'. Overwriting is prohibited.",
                trimmed_device
            )));
        }

        let verifying_key = signing_key.verifying_key();
        let public_key_hex = hex::encode(verifying_key.as_bytes());

        self.store_key_and_metadata(
            trimmed_device,
            trimmed_merchant,
            signing_key,
            &public_key_hex,
        )
    }

    /// Internal helper to encrypt key into provider and write metadata atomically.
    fn store_key_and_metadata(
        &self,
        device_id: &str,
        merchant_account_id: &str,
        signing_key: &SigningKey,
        public_key_hex: &str,
    ) -> Result<DeviceIdentityMetadata, KeystoreError> {
        // Encrypt and store the private key
        let key_bytes = signing_key.to_bytes();
        self.provider.store_encrypted(KEY_LABEL, &key_bytes)?;

        // Build and write metadata
        let metadata = DeviceIdentityMetadata {
            device_id: device_id.to_string(),
            merchant_account_id: merchant_account_id.to_string(),
            public_key_hex: public_key_hex.to_string(),
            created_at: crypto::now_iso(),
            storage_provider: self.provider.name().to_string(),
        };

        let meta_json = serde_json::to_string_pretty(&metadata)
            .map_err(|e| KeystoreError::StorageError(e.to_string()))?;

        if let Some(parent) = self.metadata_path.parent() {
            let _ = fs::create_dir_all(parent);
        }

        fs::write(&self.metadata_path, meta_json).map_err(|e| {
            // If metadata write fails, cleanup stored credential to prevent partial state
            let _ = self.provider.delete(KEY_LABEL);
            KeystoreError::StorageError(format!("Failed to write keystore metadata: {}", e))
        })?;

        Ok(metadata)
    }

    /// Loads and decrypts the private `SigningKey` from the secure credential store.
    /// Fails closed if the credential is missing, inaccessible, or corrupted.
    /// Never generates a replacement key on error.
    pub fn load_signing_key(&self) -> Result<SigningKey, KeystoreError> {
        let opt_bytes = self.provider.retrieve_decrypted(KEY_LABEL)?;

        let key_bytes = match opt_bytes {
            Some(b) => b,
            None => {
                return Err(KeystoreError::KeyNotFound(
                    "No device signing key is enrolled in secure keystore".to_string(),
                ));
            }
        };

        if key_bytes.len() != 32 {
            return Err(KeystoreError::CorruptedCredential(format!(
                "Stored credential has invalid byte length {} (expected 32 bytes for Ed25519 seed)",
                key_bytes.len()
            )));
        }

        let mut seed = [0u8; 32];
        seed.copy_from_slice(&key_bytes);
        let signing_key = SigningKey::from_bytes(&seed);

        // Cross-validate against stored metadata if present
        if let Ok(Some(meta)) = self.get_device_identity_info() {
            let derived_pub = hex::encode(signing_key.verifying_key().as_bytes());
            if derived_pub != meta.public_key_hex {
                return Err(KeystoreError::CorruptedCredential(format!(
                    "Cryptographic key mismatch: decrypted key public component ({}) does not match metadata public key ({})",
                    derived_pub, meta.public_key_hex
                )));
            }
        }

        Ok(signing_key)
    }

    /// Reads non-sensitive device identity metadata.
    pub fn get_device_identity_info(&self) -> Result<Option<DeviceIdentityMetadata>, KeystoreError> {
        if !self.metadata_path.exists() {
            return Ok(None);
        }

        let raw = fs::read_to_string(&self.metadata_path).map_err(|e| {
            KeystoreError::Inaccessible(format!("Failed to read metadata file: {}", e))
        })?;

        let meta: DeviceIdentityMetadata = serde_json::from_str(&raw).map_err(|e| {
            KeystoreError::CorruptedCredential(format!("Corrupted metadata JSON: {}", e))
        })?;

        Ok(Some(meta))
    }

    /// Signs an ephemeral device challenge using the securely stored private key.
    /// Builds the canonical payload `v=1|type=DEVICE_AUTH|merchant={}|device={}|user={}|challenge={}|timestamp={}`.
    /// The private key remains in Rust memory and is NEVER exposed or returned.
    pub fn sign_auth_challenge(
        &self,
        merchant_id: &str,
        device_id: &str,
        user_id: &str,
        challenge: &str,
        timestamp: &str,
    ) -> Result<String, KeystoreError> {
        let signing_key = self.load_signing_key()?;

        let canonical_payload = crypto::build_canonical_device_auth_payload(
            merchant_id,
            device_id,
            user_id,
            challenge,
            timestamp,
        )
        .map_err(|e| KeystoreError::CryptoError(e.to_string()))?;

        let signature = signing_key.sign(canonical_payload.as_bytes());
        Ok(hex::encode(signature.to_bytes()))
    }

    /// Returns high-level status for the frontend or IPC callers without exposing key material.
    pub fn get_status(&self) -> DeviceKeystoreStatusDto {
        let is_enrolled = self.has_enrolled_identity();
        let meta = self.get_device_identity_info().ok().flatten();

        DeviceKeystoreStatusDto {
            is_enrolled,
            device_id: meta.as_ref().map(|m| m.device_id.clone()),
            public_key: meta.as_ref().map(|m| m.public_key_hex.clone()),
            storage_provider: self.provider.name().to_string(),
            is_os_backed: self.provider.is_hardware_or_os_backed(),
        }
    }

    /// Strictly for test teardown / cleanup.
    pub fn clear_device_identity_for_testing(&self) -> Result<(), KeystoreError> {
        let _ = self.provider.delete(KEY_LABEL);
        if self.metadata_path.exists() {
            let _ = fs::remove_file(&self.metadata_path);
        }
        Ok(())
    }
}
