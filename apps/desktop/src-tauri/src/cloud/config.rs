use std::fmt;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Environment {
    Development,
    Test,
    Production,
}

impl Environment {
    pub fn as_str(&self) -> &'static str {
        match self {
            Environment::Development => "development",
            Environment::Test => "test",
            Environment::Production => "production",
        }
    }

    pub fn from_str_loose(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "prod" | "production" => Environment::Production,
            "test" | "testing" => Environment::Test,
            _ => Environment::Development,
        }
    }
}

impl fmt::Display for Environment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[derive(Debug, Clone)]
pub struct ConfigError {
    pub field: String,
    pub message: String,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Configuration Error [{}]: {}", self.field, self.message)
    }
}

impl std::error::Error for ConfigError {}

#[derive(Debug, Clone)]
pub struct CloudConfig {
    pub environment: Environment,
    pub host: String,
    pub port: u16,
    pub database_path: String,
    pub allowed_origins: Vec<String>,
    pub max_request_body_size_bytes: usize,
    pub request_timeout_ms: u64,
    pub server_secret: String,
    pub log_level: String,
    pub trusted_proxies: Vec<String>,
    pub totp_encryption_key: Option<String>,
    pub webauthn_rp_id: String,
    pub webauthn_allowed_origins: Vec<String>,
}

impl Default for CloudConfig {
    fn default() -> Self {
        Self {
            environment: Environment::Development,
            host: "127.0.0.1".to_string(),
            port: 8080,
            database_path: "data/cloud_dev.db".to_string(),
            allowed_origins: vec![
                "http://localhost:5173".to_string(),
                "http://localhost:1420".to_string(),
                "tauri://localhost".to_string(),
            ],
            max_request_body_size_bytes: 2 * 1024 * 1024, // 2MB
            request_timeout_ms: 15_000,                   // 15 seconds
            server_secret: "dev_insecure_secret_for_local_testing_only_32bytes".to_string(),
            log_level: "info".to_string(),
            trusted_proxies: vec!["127.0.0.1".to_string(), "::1".to_string()],
            totp_encryption_key: None,
            webauthn_rp_id: "localhost".to_string(),
            webauthn_allowed_origins: vec![
                "http://localhost:5173".to_string(),
                "http://localhost:1420".to_string(),
            ],
        }
    }
}

impl CloudConfig {
    /// Constructs a CloudConfig from environment variables.
    pub fn from_env() -> Self {
        let mut config = Self::default();

        if let Ok(env_val) = std::env::var("MERCHANT_OS_ENV")
            .or_else(|_| std::env::var("APP_ENV"))
            .or_else(|_| std::env::var("NODE_ENV"))
        {
            config.environment = Environment::from_str_loose(&env_val);
        }

        // Production must never inherit development WebAuthn defaults (localhost).
        if config.environment == Environment::Production {
            config.webauthn_rp_id.clear();
            config.webauthn_allowed_origins.clear();
        }

        if let Ok(host_val) = std::env::var("MERCHANT_OS_CLOUD_HOST")
            .or_else(|_| std::env::var("HOST"))
        {
            let trimmed = host_val.trim();
            if !trimmed.is_empty() {
                config.host = trimmed.to_string();
            }
        }

        if let Ok(port_val) = std::env::var("MERCHANT_OS_CLOUD_PORT")
            .or_else(|_| std::env::var("PORT"))
        {
            let trimmed = port_val.trim();
            if !trimmed.is_empty() {
                config.port = trimmed.parse::<u16>().unwrap_or(0);
            }
        }

        if let Ok(db_val) = std::env::var("MERCHANT_OS_CLOUD_DB_PATH")
            .or_else(|_| std::env::var("DATABASE_URL"))
        {
            let trimmed = db_val.trim();
            if !trimmed.is_empty() {
                config.database_path = trimmed.to_string();
            }
        } else if config.environment == Environment::Test {
            config.database_path = ":memory:".to_string();
        }

        if let Ok(origins_val) = std::env::var("MERCHANT_OS_ALLOWED_ORIGINS") {
            let list: Vec<String> = origins_val
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if !list.is_empty() {
                config.allowed_origins = list;
            }
        }

        if let Ok(size_val) = std::env::var("MERCHANT_OS_MAX_BODY_SIZE_BYTES") {
            let trimmed = size_val.trim();
            if !trimmed.is_empty() {
                config.max_request_body_size_bytes = trimmed.parse::<usize>().unwrap_or(0);
            }
        }

        if let Ok(timeout_val) = std::env::var("MERCHANT_OS_REQUEST_TIMEOUT_MS") {
            let trimmed = timeout_val.trim();
            if !trimmed.is_empty() {
                config.request_timeout_ms = trimmed.parse::<u64>().unwrap_or(0);
            }
        }

        if let Ok(secret_val) = std::env::var("MERCHANT_OS_SERVER_SECRET") {
            let trimmed = secret_val.trim();
            if !trimmed.is_empty() {
                config.server_secret = trimmed.to_string();
            }
        }

        if let Ok(log_val) = std::env::var("MERCHANT_OS_LOG_LEVEL") {
            let trimmed = log_val.trim().to_lowercase();
            if !trimmed.is_empty() {
                config.log_level = trimmed;
            }
        }

        if let Ok(proxies_val) = std::env::var("MERCHANT_OS_TRUSTED_PROXIES") {
            let list: Vec<String> = proxies_val
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if !list.is_empty() {
                config.trusted_proxies = list;
            }
        }

        if let Ok(totp_val) = std::env::var("MOS_TOTP_ENCRYPTION_KEY") {
            let trimmed = totp_val.trim();
            if !trimmed.is_empty() {
                config.totp_encryption_key = Some(trimmed.to_string());
            }
        }

        if let Ok(rp_id_val) = std::env::var("MERCHANT_OS_WEBAUTHN_RP_ID") {
            config.webauthn_rp_id = rp_id_val.trim().to_string();
        }

        if let Ok(wa_origins_val) = std::env::var("MERCHANT_OS_WEBAUTHN_ALLOWED_ORIGINS") {
            let list: Vec<String> = wa_origins_val
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            config.webauthn_allowed_origins = list;
        }

        config
    }

    /// Strict validation of WebAuthn RP ID and allowed origins for the active environment.
    /// Production strictly enforces explicit HTTPS non-localhost origins and a matching multi-label domain RP ID.
    /// Development/Test requires explicit, non-wildcard origins consistent with the configured RP ID.
    pub fn validate_webauthn(&self) -> Result<(), ConfigError> {
        let is_prod = self.environment == Environment::Production;

        let normalized_rp_id =
            crate::control_center::webauthn::validate_webauthn_rp_id(&self.webauthn_rp_id, is_prod)
                .map_err(|message| ConfigError {
                    field: "webauthn_rp_id".to_string(),
                    message,
                })?;

        if self.webauthn_allowed_origins.is_empty() {
            return Err(ConfigError {
                field: "webauthn_allowed_origins".to_string(),
                message: if is_prod {
                    "Production requires explicit MERCHANT_OS_WEBAUTHN_ALLOWED_ORIGINS HTTPS configuration"
                        .to_string()
                } else {
                    "WebAuthn allowed origins must be explicitly configured and cannot be empty"
                        .to_string()
                },
            });
        }

        for origin in &self.webauthn_allowed_origins {
            crate::control_center::webauthn::validate_webauthn_origin(
                origin,
                &normalized_rp_id,
                is_prod,
            )
            .map_err(|message| ConfigError {
                field: "webauthn_allowed_origins".to_string(),
                message,
            })?;
        }

        Ok(())
    }

    /// Strict validation of configuration.
    /// In production, missing secrets or insecure fallback defaults result in immediate error.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.host.trim().is_empty() {
            return Err(ConfigError {
                field: "host".to_string(),
                message: "Bind host cannot be empty".to_string(),
            });
        }

        if self.port == 0 {
            return Err(ConfigError {
                field: "port".to_string(),
                message: "Bind port must be a non-zero valid TCP port number".to_string(),
            });
        }

        if self.max_request_body_size_bytes < 1024 {
            return Err(ConfigError {
                field: "max_request_body_size_bytes".to_string(),
                message: "Maximum request body size must be at least 1KB (1024 bytes)".to_string(),
            });
        }

        if self.request_timeout_ms < 100 {
            return Err(ConfigError {
                field: "request_timeout_ms".to_string(),
                message: "Request timeout must be at least 100ms".to_string(),
            });
        }

        // Common CORS Validation across all environments (Production, Development, Test):
        // Wildcard '*' is strictly forbidden whenever credentials are supported.
        for origin in &self.allowed_origins {
            if origin.trim() == "*" {
                return Err(ConfigError {
                    field: "allowed_origins".to_string(),
                    message: "Wildcard CORS origin ('*') is strictly forbidden in all environments when credentials are supported".to_string(),
                });
            }
        }

        match self.environment {
            Environment::Production => {
                // 1. Strict Database Validation
                if self.database_path.trim().is_empty() {
                    return Err(ConfigError {
                        field: "database_path".to_string(),
                        message: "Production requires a dedicated MERCHANT_OS_CLOUD_DB_PATH".to_string(),
                    });
                }

                if self.database_path == ":memory:" {
                    return Err(ConfigError {
                        field: "database_path".to_string(),
                        message: "In-memory database (:memory:) is forbidden in production environment".to_string(),
                    });
                }

                // Disallow using desktop default database paths (directly, via relative paths, or symlinks)
                let db_path_obj = Path::new(&self.database_path);
                let is_desktop_filename = |fname: &str| {
                    fname.eq_ignore_ascii_case("merchant_os.db")
                        || fname.eq_ignore_ascii_case("dev_merchant_os.db")
                };

                if let Some(file_name) = db_path_obj.file_name().and_then(|f| f.to_str()) {
                    if is_desktop_filename(file_name) {
                        return Err(ConfigError {
                            field: "database_path".to_string(),
                            message: "Cloud service must not use the desktop user's local database file as its shared production database".to_string(),
                        });
                    }
                }

                // Check path components
                for comp in db_path_obj.components() {
                    if let Some(c_str) = comp.as_os_str().to_str() {
                        if is_desktop_filename(c_str) {
                            return Err(ConfigError {
                                field: "database_path".to_string(),
                                message: "Cloud service database path must not reference desktop user database files".to_string(),
                            });
                        }
                    }
                }

                // Verify symlink target if path exists on disk
                if let Ok(canonical) = db_path_obj.canonicalize() {
                    if let Some(file_name) = canonical.file_name().and_then(|f| f.to_str()) {
                        if is_desktop_filename(file_name) {
                            return Err(ConfigError {
                                field: "database_path".to_string(),
                                message: "Cloud service database path resolves via symlink to desktop user local database file".to_string(),
                            });
                        }
                    }
                }

                // 2. Strict Secret Validation
                if self.server_secret.trim().is_empty() {
                    return Err(ConfigError {
                        field: "server_secret".to_string(),
                        message: "Production requires MERCHANT_OS_SERVER_SECRET to be configured".to_string(),
                    });
                }

                if self.server_secret.len() < 32 {
                    return Err(ConfigError {
                        field: "server_secret".to_string(),
                        message: "Production MERCHANT_OS_SERVER_SECRET must be at least 32 characters in length".to_string(),
                    });
                }

                let secret_lower = self.server_secret.to_lowercase();
                if secret_lower.contains("dev_insecure")
                    || secret_lower.contains("change_me")
                    || secret_lower.contains("placeholder")
                    || secret_lower.contains("default")
                    || secret_lower.contains("secret123")
                    || secret_lower.contains("password")
                {
                    return Err(ConfigError {
                        field: "server_secret".to_string(),
                        message: "Insecure development secret detected in production environment; production secrets must be randomly generated".to_string(),
                    });
                }

                // 3. Strict CORS Validation
                if self.allowed_origins.is_empty() {
                    return Err(ConfigError {
                        field: "allowed_origins".to_string(),
                        message: "Production requires explicit MERCHANT_OS_ALLOWED_ORIGINS configuration".to_string(),
                    });
                }

                for origin in &self.allowed_origins {
                    if !origin.starts_with("https://") && !origin.starts_with("tauri://") {
                        return Err(ConfigError {
                            field: "allowed_origins".to_string(),
                            message: format!("Production web origin '{}' must use secure HTTPS protocol", origin),
                        });
                    }
                }

                // 4. Strict TOTP Encryption Key Validation
                match &self.totp_encryption_key {
                    None => {
                        return Err(ConfigError {
                            field: "totp_encryption_key".to_string(),
                            message: "Production requires MOS_TOTP_ENCRYPTION_KEY to be configured with a 32-byte key".to_string(),
                        });
                    }
                    Some(key_str) => {
                        if let Err(err_msg) = crate::control_center::totp::validate_totp_encryption_key_format(key_str) {
                            return Err(ConfigError {
                                field: "totp_encryption_key".to_string(),
                                message: err_msg,
                            });
                        }
                    }
                }
                // 5. Strict WebAuthn RP ID and Allowed Origins Validation
                self.validate_webauthn()?;
            }

            Environment::Development | Environment::Test => {
                // Safe dev defaults permitted
                if self.database_path.trim().is_empty() {
                    return Err(ConfigError {
                        field: "database_path".to_string(),
                        message: "Database path cannot be empty".to_string(),
                    });
                }

                // Validate explicit development/test WebAuthn configuration
                self.validate_webauthn()?;
            }
        }

        Ok(())
    }

    /// Returns a sanitized string representation of configuration suitable for logging.
    /// Explicitly redacts secrets.
    pub fn safe_summary(&self) -> String {
        let totp_status = if self.totp_encryption_key.is_some() {
            "Configured"
        } else {
            "Not Set"
        };
        format!(
            "Environment: {}, Host: {}, Port: {}, Database: {}, Allowed Origins: [{}], WebAuthn RP ID: {}, WebAuthn Origins: [{}], Body Limit: {} bytes, Timeout: {} ms, Secret: [REDACTED: {} chars], TOTP Key: [{}], Log Level: {}",
            self.environment,
            self.host,
            self.port,
            self.database_path,
            self.allowed_origins.join(", "),
            self.webauthn_rp_id,
            self.webauthn_allowed_origins.join(", "),
            self.max_request_body_size_bytes,
            self.request_timeout_ms,
            self.server_secret.len(),
            totp_status,
            self.log_level
        )
    }
}
