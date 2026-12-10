#[cfg(feature = "desktop")]
pub mod commands;
pub mod error;
pub mod models;
pub mod repository;
pub mod service;

#[cfg(feature = "desktop")]
pub use commands::*;
pub use error::IdentityError;
pub use models::{
    generate_account_id, generate_business_id, generate_business_user_id, generate_device_id,
    normalize_mobile_number, AccountStatus, Business, BusinessStatus, BusinessUser,
    BusinessUserRole, BusinessUserStatus, Device, DeviceStatus, DeviceType, MerchantAccount,
};
pub use repository::IdentityRepository;
pub use service::IdentityService;
