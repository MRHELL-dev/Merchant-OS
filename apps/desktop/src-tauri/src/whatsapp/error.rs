use std::fmt;

#[derive(Debug)]
pub enum WhatsAppError {
    InvalidPhoneNumber(String),
    ProductNotFound(String),
    ProductInactive(String),
    InvalidQuantity(String),
    EmptyOrder,
    DuplicateMessage(String),
    OrderingDisabled,
    VerificationFailed,
    InvalidSignature,
    UnauthorizedRole(String),
    MerchantAccountMismatch,
    DatabaseError(String),
    SerializationError(String),
}

impl fmt::Display for WhatsAppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WhatsAppError::InvalidPhoneNumber(msg) => write!(f, "Invalid phone number: {}", msg),
            WhatsAppError::ProductNotFound(id) => write!(f, "Product not found: {}", id),
            WhatsAppError::ProductInactive(id) => write!(f, "Product is inactive: {}", id),
            WhatsAppError::InvalidQuantity(msg) => write!(f, "Invalid quantity: {}", msg),
            WhatsAppError::EmptyOrder => write!(f, "Cannot create an empty customer order"),
            WhatsAppError::DuplicateMessage(msg_id) => {
                write!(f, "Duplicate message already processed: {}", msg_id)
            }
            WhatsAppError::OrderingDisabled => {
                write!(f, "WhatsApp ordering is disabled for this merchant")
            }
            WhatsAppError::VerificationFailed => write!(f, "Webhook verification token mismatch"),
            WhatsAppError::InvalidSignature => write!(f, "Invalid webhook HMAC signature"),
            WhatsAppError::UnauthorizedRole(role) => {
                write!(f, "Unauthorized role '{}' for WhatsApp management", role)
            }
            WhatsAppError::MerchantAccountMismatch => {
                write!(f, "Merchant account isolation mismatch")
            }
            WhatsAppError::DatabaseError(msg) => write!(f, "Database error: {}", msg),
            WhatsAppError::SerializationError(msg) => write!(f, "Serialization error: {}", msg),
        }
    }
}

impl std::error::Error for WhatsAppError {}

impl From<rusqlite::Error> for WhatsAppError {
    fn from(err: rusqlite::Error) -> Self {
        WhatsAppError::DatabaseError(err.to_string())
    }
}

impl From<serde_json::Error> for WhatsAppError {
    fn from(err: serde_json::Error) -> Self {
        WhatsAppError::SerializationError(err.to_string())
    }
}

