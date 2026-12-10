#[cfg(feature = "desktop")]
pub mod commands;
pub mod error;
pub mod models;
pub mod repository;
pub mod service;

pub use error::DeviceAuthError;
pub use models::*;
pub use repository::DeviceAuthRepository;
pub use service::DeviceAuthService;
