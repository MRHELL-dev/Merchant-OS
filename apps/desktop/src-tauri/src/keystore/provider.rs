use crate::keystore::error::KeystoreError;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Abstraction for platform-specific secure credential storage.
pub trait KeystoreProvider: Send + Sync {
    /// Friendly name of the storage provider.
    fn name(&self) -> &'static str;

    /// Whether this provider is backed by operating-system or hardware facilities (e.g. Windows DPAPI, macOS Keychain).
    fn is_hardware_or_os_backed(&self) -> bool;

    /// Encrypts and securely stores plaintext data under the specified label.
    fn store_encrypted(&self, label: &str, plaintext: &[u8]) -> Result<(), KeystoreError>;

    /// Retrieves and decrypts data under the specified label. Returns Ok(None) if not found.
    fn retrieve_decrypted(&self, label: &str) -> Result<Option<Vec<u8>>, KeystoreError>;

    /// Deletes the stored credential under the specified label. Returns true if removed, false if not found.
    fn delete(&self, label: &str) -> Result<bool, KeystoreError>;
}

// ================================================================================================
// 1. WINDOWS DPAPI SECURE STORAGE PROVIDER
// ================================================================================================

#[cfg(target_os = "windows")]
mod windows_dpapi {
    use super::*;
    use std::ptr;

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            p_data_in: *const DataBlob,
            sz_data_descr: *const u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut std::ffi::c_void,
            p_prompt_struct: *mut std::ffi::c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;

        fn CryptUnprotectData(
            p_data_in: *const DataBlob,
            ppsz_data_descr: *mut *mut u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut std::ffi::c_void,
            p_prompt_struct: *mut std::ffi::c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(h_mem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;
    const APP_ENTROPY: &[u8] = b"MerchantOS::DeviceKeystore::v1";

    pub struct WindowsDpapiProvider {
        storage_dir: PathBuf,
    }

    impl WindowsDpapiProvider {
        pub fn new(storage_dir: PathBuf) -> Self {
            Self { storage_dir }
        }

        fn get_credential_path(&self, label: &str) -> PathBuf {
            self.storage_dir.join(format!("{}.dpapi", label))
        }
    }

    impl KeystoreProvider for WindowsDpapiProvider {
        fn name(&self) -> &'static str {
            "Windows DPAPI (CryptProtectData)"
        }

        fn is_hardware_or_os_backed(&self) -> bool {
            true
        }

        fn store_encrypted(&self, label: &str, plaintext: &[u8]) -> Result<(), KeystoreError> {
            if let Err(e) = fs::create_dir_all(&self.storage_dir) {
                return Err(KeystoreError::Inaccessible(format!(
                    "Failed to create keystore directory {:?}: {}",
                    self.storage_dir, e
                )));
            }

            let in_blob = DataBlob {
                cb_data: plaintext.len() as u32,
                pb_data: plaintext.as_ptr() as *mut u8,
            };
            let entropy_blob = DataBlob {
                cb_data: APP_ENTROPY.len() as u32,
                pb_data: APP_ENTROPY.as_ptr() as *mut u8,
            };
            let mut out_blob = DataBlob {
                cb_data: 0,
                pb_data: ptr::null_mut(),
            };

            let res = unsafe {
                CryptProtectData(
                    &in_blob,
                    ptr::null(),
                    &entropy_blob,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out_blob,
                )
            };

            if res == 0 {
                return Err(KeystoreError::CryptoError(format!(
                    "Windows DPAPI CryptProtectData failed with OS error code: {}",
                    std::io::Error::last_os_error()
                )));
            }

            let encrypted = unsafe {
                std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize).to_vec()
            };
            unsafe { LocalFree(out_blob.pb_data as *mut std::ffi::c_void) };

            let path = self.get_credential_path(label);
            fs::write(&path, encrypted).map_err(|e| {
                KeystoreError::StorageError(format!("Failed to write DPAPI credential file: {}", e))
            })?;

            Ok(())
        }

        fn retrieve_decrypted(&self, label: &str) -> Result<Option<Vec<u8>>, KeystoreError> {
            let path = self.get_credential_path(label);
            if !path.exists() {
                return Ok(None);
            }

            let encrypted = fs::read(&path).map_err(|e| {
                KeystoreError::Inaccessible(format!("Failed to read DPAPI credential file: {}", e))
            })?;

            if encrypted.len() < 16 {
                return Err(KeystoreError::CorruptedCredential(
                    "DPAPI credential file is truncated or corrupted".to_string(),
                ));
            }

            let enc_blob = DataBlob {
                cb_data: encrypted.len() as u32,
                pb_data: encrypted.as_ptr() as *mut u8,
            };
            let entropy_blob = DataBlob {
                cb_data: APP_ENTROPY.len() as u32,
                pb_data: APP_ENTROPY.as_ptr() as *mut u8,
            };
            let mut dec_blob = DataBlob {
                cb_data: 0,
                pb_data: ptr::null_mut(),
            };

            let res = unsafe {
                CryptUnprotectData(
                    &enc_blob,
                    ptr::null_mut(),
                    &entropy_blob,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut dec_blob,
                )
            };

            if res == 0 {
                return Err(KeystoreError::CorruptedCredential(format!(
                    "Windows DPAPI CryptUnprotectData failed. Credential may be corrupted, modified, or from another user/machine: {}",
                    std::io::Error::last_os_error()
                )));
            }

            let decrypted = unsafe {
                std::slice::from_raw_parts(dec_blob.pb_data, dec_blob.cb_data as usize).to_vec()
            };
            unsafe { LocalFree(dec_blob.pb_data as *mut std::ffi::c_void) };

            Ok(Some(decrypted))
        }

        fn delete(&self, label: &str) -> Result<bool, KeystoreError> {
            let path = self.get_credential_path(label);
            if path.exists() {
                fs::remove_file(&path).map_err(|e| {
                    KeystoreError::StorageError(format!(
                        "Failed to delete DPAPI credential file: {}",
                        e
                    ))
                })?;
                Ok(true)
            } else {
                Ok(false)
            }
        }
    }
}

#[cfg(target_os = "windows")]
pub use windows_dpapi::WindowsDpapiProvider;

// ================================================================================================
// 2. PROTECTED FILE PROVIDER (Cross-Platform / Unix fallback with integrity hashing)
// ================================================================================================

/// File-backed secure provider with checksum verification and restrictive access.
pub struct FileProtectedProvider {
    storage_dir: PathBuf,
}

impl FileProtectedProvider {
    pub fn new(storage_dir: PathBuf) -> Self {
        Self { storage_dir }
    }

    fn get_credential_path(&self, label: &str) -> PathBuf {
        self.storage_dir.join(format!("{}.sec", label))
    }
}

impl KeystoreProvider for FileProtectedProvider {
    fn name(&self) -> &'static str {
        "File-Protected Secure Storage (POSIX 0600 / Checksummed)"
    }

    fn is_hardware_or_os_backed(&self) -> bool {
        false
    }

    fn store_encrypted(&self, label: &str, plaintext: &[u8]) -> Result<(), KeystoreError> {
        if let Err(e) = fs::create_dir_all(&self.storage_dir) {
            return Err(KeystoreError::Inaccessible(format!(
                "Failed to create directory {:?}: {}",
                self.storage_dir, e
            )));
        }

        // Generate SHA-256 integrity tag over plaintext
        let mut hasher = Sha256::new();
        hasher.update(b"MerchantOS::FileSecure::v1::");
        hasher.update(plaintext);
        let checksum = hasher.finalize();

        let mut payload = Vec::with_capacity(48 + plaintext.len());
        payload.extend_from_slice(b"MOS_SEC_V1::");
        payload.extend_from_slice(&checksum);
        payload.extend_from_slice(plaintext);

        let path = self.get_credential_path(label);
        fs::write(&path, payload).map_err(|e| {
            KeystoreError::StorageError(format!("Failed to write protected file: {}", e))
        })?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&path)
                .map_err(|e| KeystoreError::StorageError(e.to_string()))?
                .permissions();
            perms.set_mode(0o600); // Read/write only by owner
            let _ = fs::set_permissions(&path, perms);
        }

        Ok(())
    }

    fn retrieve_decrypted(&self, label: &str) -> Result<Option<Vec<u8>>, KeystoreError> {
        let path = self.get_credential_path(label);
        if !path.exists() {
            return Ok(None);
        }

        let raw = fs::read(&path).map_err(|e| {
            KeystoreError::Inaccessible(format!("Failed to read protected file: {}", e))
        })?;

        if raw.len() < 44 || !raw.starts_with(b"MOS_SEC_V1::") {
            return Err(KeystoreError::CorruptedCredential(
                "Protected credential header is corrupted or unrecognized".to_string(),
            ));
        }

        let checksum_slice = &raw[12..44];
        let plaintext = &raw[44..];

        let mut hasher = Sha256::new();
        hasher.update(b"MerchantOS::FileSecure::v1::");
        hasher.update(plaintext);
        let computed = hasher.finalize();

        if checksum_slice != computed.as_slice() {
            return Err(KeystoreError::CorruptedCredential(
                "Credential checksum mismatch: content has been altered or corrupted".to_string(),
            ));
        }

        Ok(Some(plaintext.to_vec()))
    }

    fn delete(&self, label: &str) -> Result<bool, KeystoreError> {
        let path = self.get_credential_path(label);
        if path.exists() {
            fs::remove_file(&path).map_err(|e| {
                KeystoreError::StorageError(format!("Failed to delete protected file: {}", e))
            })?;
            Ok(true)
        } else {
            Ok(false)
        }
    }
}

// ================================================================================================
// 3. MOCK / TEST PROVIDER (For automated unit & error injection testing)
// ================================================================================================

/// In-memory provider with failure injection capabilities for test coverage.
pub struct MockKeystoreProvider {
    store: Arc<Mutex<std::collections::HashMap<String, Vec<u8>>>>,
    force_inaccessible: Arc<Mutex<bool>>,
    force_corrupted: Arc<Mutex<bool>>,
}

impl MockKeystoreProvider {
    pub fn new() -> Self {
        Self {
            store: Arc::new(Mutex::new(std::collections::HashMap::new())),
            force_inaccessible: Arc::new(Mutex::new(false)),
            force_corrupted: Arc::new(Mutex::new(false)),
        }
    }

    pub fn set_inaccessible(&self, val: bool) {
        *self.force_inaccessible.lock().unwrap() = val;
    }

    pub fn set_corrupted(&self, val: bool) {
        *self.force_corrupted.lock().unwrap() = val;
    }
}

impl Default for MockKeystoreProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl KeystoreProvider for MockKeystoreProvider {
    fn name(&self) -> &'static str {
        "Mock Keystore Provider (Test)"
    }

    fn is_hardware_or_os_backed(&self) -> bool {
        true
    }

    fn store_encrypted(&self, label: &str, plaintext: &[u8]) -> Result<(), KeystoreError> {
        if *self.force_inaccessible.lock().unwrap() {
            return Err(KeystoreError::Inaccessible("Simulated OS keystore access denied".to_string()));
        }
        self.store.lock().unwrap().insert(label.to_string(), plaintext.to_vec());
        Ok(())
    }

    fn retrieve_decrypted(&self, label: &str) -> Result<Option<Vec<u8>>, KeystoreError> {
        if *self.force_inaccessible.lock().unwrap() {
            return Err(KeystoreError::Inaccessible("Simulated OS keystore access denied".to_string()));
        }
        if *self.force_corrupted.lock().unwrap() {
            return Err(KeystoreError::CorruptedCredential("Simulated corrupted credential payload".to_string()));
        }
        Ok(self.store.lock().unwrap().get(label).cloned())
    }

    fn delete(&self, label: &str) -> Result<bool, KeystoreError> {
        if *self.force_inaccessible.lock().unwrap() {
            return Err(KeystoreError::Inaccessible("Simulated OS keystore access denied".to_string()));
        }
        Ok(self.store.lock().unwrap().remove(label).is_some())
    }
}
