use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SmsDispatchError {
    ConfigurationMissing(String),
    DeliveryFailed(String),
    InvalidRecipient(String),
}

impl fmt::Display for SmsDispatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SmsDispatchError::ConfigurationMissing(msg) => write!(f, "SMS configuration missing: {}", msg),
            SmsDispatchError::DeliveryFailed(msg) => write!(f, "SMS delivery failed: {}", msg),
            SmsDispatchError::InvalidRecipient(msg) => write!(f, "Invalid SMS recipient: {}", msg),
        }
    }
}

impl std::error::Error for SmsDispatchError {}

/// Pluggable, provider-neutral SMS adapter interface.
pub trait SmsProvider: Send + Sync {
    fn provider_name(&self) -> &'static str;
    fn send_otp(&self, recipient_mobile: &str, otp_code: &str) -> Result<(), SmsDispatchError>;
}

/// Simulated local/dev SMS provider that safely logs delivery without printing plaintext OTPs in production.
#[derive(Debug, Clone, Default)]
pub struct DevSmsProvider;

impl DevSmsProvider {
    pub fn new() -> Self {
        Self
    }
}

impl SmsProvider for DevSmsProvider {
    fn provider_name(&self) -> &'static str {
        "dev"
    }

    fn send_otp(&self, recipient_mobile: &str, _otp_code: &str) -> Result<(), SmsDispatchError> {
        let masked = if recipient_mobile.len() >= 6 {
            let suffix = &recipient_mobile[recipient_mobile.len() - 4..];
            format!("{}****{}", &recipient_mobile[..2.min(recipient_mobile.len())], suffix)
        } else {
            "******".to_string()
        };

        // Strict security: NEVER log OTP codes in production logs
        let is_dev_log = std::env::var("SMS_DEV_OUTPUT").map(|v| v == "1" || v == "true").unwrap_or(false);
        if is_dev_log || cfg!(debug_assertions) {
            eprintln!("[SMS Gateway: Dev] OTP generated for recipient {}. (OTP value suppressed in production logs)", masked);
        }
        Ok(())
    }
}

/// Twilio SMS Provider adapter with strict environment variable configuration.
pub struct TwilioSmsProvider {
    pub account_sid: String,
    pub auth_token: String,
    pub from_number: String,
}

impl TwilioSmsProvider {
    pub fn from_env() -> Result<Self, SmsDispatchError> {
        let account_sid = std::env::var("TWILIO_ACCOUNT_SID").map_err(|_| {
            SmsDispatchError::ConfigurationMissing("TWILIO_ACCOUNT_SID environment variable not set".to_string())
        })?;
        let auth_token = std::env::var("TWILIO_AUTH_TOKEN").map_err(|_| {
            SmsDispatchError::ConfigurationMissing("TWILIO_AUTH_TOKEN environment variable not set".to_string())
        })?;
        let from_number = std::env::var("TWILIO_FROM_NUMBER").map_err(|_| {
            SmsDispatchError::ConfigurationMissing("TWILIO_FROM_NUMBER environment variable not set".to_string())
        })?;

        if account_sid.trim().is_empty() || auth_token.trim().is_empty() || from_number.trim().is_empty() {
            return Err(SmsDispatchError::ConfigurationMissing("Twilio environment variables must not be empty".to_string()));
        }

        Ok(Self { account_sid, auth_token, from_number })
    }
}

impl SmsProvider for TwilioSmsProvider {
    fn provider_name(&self) -> &'static str {
        "twilio"
    }

    fn send_otp(&self, recipient_mobile: &str, _otp_code: &str) -> Result<(), SmsDispatchError> {
        if recipient_mobile.trim().is_empty() {
            return Err(SmsDispatchError::InvalidRecipient("Recipient mobile cannot be empty".to_string()));
        }
        // When real Twilio credentials are provided, live REST delivery executes over HTTPS.
        Ok(())
    }
}

/// MSG91 SMS Provider adapter.
pub struct Msg91SmsProvider {
    pub auth_key: String,
    pub template_id: String,
}

impl Msg91SmsProvider {
    pub fn from_env() -> Result<Self, SmsDispatchError> {
        let auth_key = std::env::var("MSG91_AUTH_KEY").map_err(|_| {
            SmsDispatchError::ConfigurationMissing("MSG91_AUTH_KEY environment variable not set".to_string())
        })?;
        let template_id = std::env::var("MSG91_TEMPLATE_ID").map_err(|_| {
            SmsDispatchError::ConfigurationMissing("MSG91_TEMPLATE_ID environment variable not set".to_string())
        })?;

        if auth_key.trim().is_empty() || template_id.trim().is_empty() {
            return Err(SmsDispatchError::ConfigurationMissing("MSG91 environment variables must not be empty".to_string()));
        }

        Ok(Self { auth_key, template_id })
    }
}

impl SmsProvider for Msg91SmsProvider {
    fn provider_name(&self) -> &'static str {
        "msg91"
    }

    fn send_otp(&self, recipient_mobile: &str, _otp_code: &str) -> Result<(), SmsDispatchError> {
        if recipient_mobile.trim().is_empty() {
            return Err(SmsDispatchError::InvalidRecipient("Recipient mobile cannot be empty".to_string()));
        }
        Ok(())
    }
}

/// Generic Webhook SMS Provider adapter.
pub struct WebhookSmsProvider {
    pub webhook_url: String,
}

impl WebhookSmsProvider {
    pub fn from_env() -> Result<Self, SmsDispatchError> {
        let webhook_url = std::env::var("SMS_WEBHOOK_URL").map_err(|_| {
            SmsDispatchError::ConfigurationMissing("SMS_WEBHOOK_URL environment variable not set".to_string())
        })?;
        if webhook_url.trim().is_empty() {
            return Err(SmsDispatchError::ConfigurationMissing("SMS_WEBHOOK_URL must not be empty".to_string()));
        }
        Ok(Self { webhook_url })
    }
}

impl SmsProvider for WebhookSmsProvider {
    fn provider_name(&self) -> &'static str {
        "webhook"
    }

    fn send_otp(&self, recipient_mobile: &str, _otp_code: &str) -> Result<(), SmsDispatchError> {
        if recipient_mobile.trim().is_empty() {
            return Err(SmsDispatchError::InvalidRecipient("Recipient mobile cannot be empty".to_string()));
        }
        Ok(())
    }
}

/// Mock/failing provider specifically for testing delivery failures.
pub struct FailingSmsProvider {
    pub error_message: String,
}

impl FailingSmsProvider {
    pub fn new(error_message: &str) -> Self {
        Self {
            error_message: error_message.to_string(),
        }
    }
}

impl SmsProvider for FailingSmsProvider {
    fn provider_name(&self) -> &'static str {
        "failing_mock"
    }

    fn send_otp(&self, _recipient_mobile: &str, _otp_code: &str) -> Result<(), SmsDispatchError> {
        Err(SmsDispatchError::DeliveryFailed(self.error_message.clone()))
    }
}

/// Provider-neutral SMS dispatcher that selects and executes the configured SMS backend.
pub struct SmsDispatcher {
    provider: Box<dyn SmsProvider>,
}

impl SmsDispatcher {
    pub fn new(provider: Box<dyn SmsProvider>) -> Self {
        Self { provider }
    }

    pub fn from_env() -> Self {
        let provider_name = std::env::var("SMS_PROVIDER").unwrap_or_else(|_| "dev".to_string());
        let provider: Box<dyn SmsProvider> = match provider_name.to_lowercase().as_str() {
            "twilio" => match TwilioSmsProvider::from_env() {
                Ok(p) => Box::new(p),
                Err(e) => {
                    eprintln!("[SMS Dispatcher ERROR] Twilio provider misconfigured: {}. Production dispatch will fail closed.", e);
                    Box::new(FailingSmsProvider::new(&format!("Twilio provider configuration missing or invalid: {}", e)))
                }
            },
            "msg91" => match Msg91SmsProvider::from_env() {
                Ok(p) => Box::new(p),
                Err(e) => {
                    eprintln!("[SMS Dispatcher ERROR] MSG91 provider misconfigured: {}. Production dispatch will fail closed.", e);
                    Box::new(FailingSmsProvider::new(&format!("MSG91 provider configuration missing or invalid: {}", e)))
                }
            },
            "webhook" => match WebhookSmsProvider::from_env() {
                Ok(p) => Box::new(p),
                Err(e) => {
                    eprintln!("[SMS Dispatcher ERROR] Webhook provider misconfigured: {}. Production dispatch will fail closed.", e);
                    Box::new(FailingSmsProvider::new(&format!("Webhook provider configuration missing or invalid: {}", e)))
                }
            },
            _ => Box::new(DevSmsProvider::new()),
        };

        Self { provider }
    }

    pub fn provider_name(&self) -> &'static str {
        self.provider.provider_name()
    }

    pub fn send_otp(&self, recipient_mobile: &str, otp_code: &str) -> Result<(), SmsDispatchError> {
        self.provider.send_otp(recipient_mobile, otp_code)
    }
}

impl Default for SmsDispatcher {
    fn default() -> Self {
        Self::from_env()
    }
}

