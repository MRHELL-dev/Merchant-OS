use std::fmt;

/// Errors that can occur during device keystore operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeystoreError {
    /// No device key is enrolled or present in storage.
    KeyNotFound(String),
    /// A device key is already enrolled; overwriting is prohibited to preserve terminal identity.
    KeyAlreadyExists(String),
    /// Stored credential data is corrupted, altered, or failed cryptographic authentication.
    CorruptedCredential(String),
    /// The credential store is inaccessible (e.g. permission denied, OS DPAPI failure, locked storage).
    Inaccessible(String),
    /// Cryptographic signing or key derivation failed.
    CryptoError(String),
    /// Migration from legacy representation to secure storage failed.
    MigrationError(String),
    /// Underlying filesystem or storage I/O error.
    StorageError(String),
}

impl fmt::Display for KeystoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeystoreError::KeyNotFound(msg) => write!(f, "Device key not found: {}", msg),
            KeystoreError::KeyAlreadyExists(msg) => write!(f, "Device key already exists: {}", msg),
            KeystoreError::CorruptedCredential(msg) => {
                write!(f, "Device credential corrupted: {}", msg)
            }
            KeystoreError::Inaccessible(msg) => {
                write!(f, "Device credential store inaccessible: {}", msg)
            }
            KeystoreError::CryptoError(msg) => {
                write!(f, "Cryptographic keystore failure: {}", msg)
            }
            KeystoreError::MigrationError(msg) => {
                write!(f, "Device key migration failure: {}", msg)
            }
            KeystoreError::StorageError(msg) => write!(f, "Keystore storage error: {}", msg),
        }
    }
}

impl std::error::Error for KeystoreError {}

