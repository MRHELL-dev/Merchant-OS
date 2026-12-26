pub mod ai;
pub mod auth;
pub mod backup;
#[cfg(feature = "desktop")]
pub mod commands;
#[cfg(feature = "desktop")]
pub mod reports;
pub mod db;
pub mod engine;
pub mod identity;
pub mod auth_session;
pub mod device_auth;
pub mod subscription;
pub mod license;
pub mod cloud;
pub mod control_center;
pub mod sync;
pub mod keystore;
pub mod whatsapp;
pub mod notification;

#[cfg(feature = "desktop")]
use commands::{
    AuthSession, PreparedCustomerPaymentCache, PreparedExpenseCache, PreparedOrderConversionCache,
    PreparedPurchaseCache, PreparedReturnCache, PreparedSaleCache, PreparedStockCorrectionCache,
    PreparedSupplierPaymentCache,
};
use db::DatabaseManager;
use std::path::{Path, PathBuf};
#[cfg(feature = "desktop")]
use tauri::Manager;

/// Resolves the local SQLite database path for Merchant OS.
///
/// Resolution Priority:
/// 1. `MERCHANT_OS_DB_PATH` environment variable, if set and non-empty (for testing/validation/custom storage).
/// 2. DEBUG build: `<app_data_dir>/dev_merchant_os.db`
/// 3. RELEASE build: `<app_data_dir>/merchant_os.db`
pub fn resolve_db_path(app_data_dir: Option<PathBuf>) -> PathBuf {
    if let Ok(custom_path) = std::env::var("MERCHANT_OS_DB_PATH") {
        let trimmed = custom_path.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }

    let base_dir = app_data_dir.unwrap_or_else(|| PathBuf::from("."));

    #[cfg(debug_assertions)]
    {
        base_dir.join("dev_merchant_os.db")
    }

    #[cfg(not(debug_assertions))]
    {
        base_dir.join("merchant_os.db")
    }
}

/// Initializes the local database manager.
///
/// In RELEASE mode (`is_release = true`):
/// If opening or migrating the persistent database fails, logs the exact error
/// and returns an error (fail-fast, preventing silent data loss in volatile memory).
///
/// In DEBUG mode (`is_release = false`):
/// If opening fails, logs the error and falls back to an in-memory SQLite database.
pub fn open_app_database_with_mode(
    db_path: &Path,
    is_release: bool,
) -> Result<DatabaseManager, String> {
    if let Some(parent) = db_path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }

    // Check for any interrupted restore recovery journal/snapshot BEFORE opening or migrating the database.
    // Never fall back to an in-memory empty database when unresolved recovery evidence exists!
    match DatabaseManager::check_pending_recovery(db_path) {
        Ok(db::RecoveryStartupStatus::Clean) => {}
        Ok(status) => {
            println!("[Merchant OS] Startup recovery status resolved: {:?}", status);
        }
        Err(recovery_err) => {
            eprintln!("[Merchant OS] FATAL: {}", recovery_err);
            return Err(recovery_err);
        }
    }

    match DatabaseManager::open_desktop(db_path) {
        Ok(manager) => {
            println!("[Merchant OS] Database initialized at: {:?}", db_path);
            Ok(manager)
        }
        Err(e) => {
            eprintln!(
                "[Merchant OS] FATAL: Failed to initialize database at {:?}: {}",
                db_path, e
            );
            if is_release {
                Err(format!(
                    "FATAL: Failed to open Merchant OS database at {:?}: {}. Application aborted to prevent data loss.",
                    db_path, e
                ))
            } else {
                eprintln!(
                    "[Merchant OS] DEBUG mode: Falling back to in-memory SQLite database."
                );
                DatabaseManager::open_desktop_in_memory().map_err(|mem_err| {
                    format!("Failed to initialize even in-memory SQLite database: {}", mem_err)
                })
            }
        }
    }
}

pub fn open_app_database(db_path: &Path) -> Result<DatabaseManager, String> {
    open_app_database_with_mode(db_path, !cfg!(debug_assertions))
}

/// Safely runs the legacy keystore migration during application startup.
///
/// Ensures:
/// 1. Runs strictly after DatabaseManager and DeviceKeystore are initialized.
/// 2. If already migrated, preserves existing secure identity (idempotent).
/// 3. If no legacy key exists, proceeds safely.
/// 4. If corrupted or inaccessible, fails closed without silent key regeneration.
/// 5. In release mode, returns Err to halt startup and prevent data loss.
pub fn run_startup_keystore_migration(
    db: &DatabaseManager,
    keystore: &keystore::DeviceKeystore,
    is_release: bool,
) -> Result<keystore::models::MigrationOutcome, String> {
    let mut migration_result: Result<keystore::models::MigrationOutcome, keystore::error::KeystoreError> =
        Err(keystore::error::KeystoreError::MigrationError("Uninitialized".to_string()));

    let db_res = db.with_connection(|conn| {
        migration_result = keystore::migration::migrate_from_legacy_system_metadata(conn, keystore);
        Ok(())
    });

    if let Err(e) = db_res {
        let msg = format!("Failed to access database for startup keystore migration: {}", e);
        eprintln!("[Merchant OS] FATAL: {}", msg);
        if is_release {
            return Err(msg);
        }
    }

    match migration_result {
        Ok(outcome) => {
            match &outcome {
                keystore::models::MigrationOutcome::MigratedSuccessfully { device_id, public_key_hex } => {
                    let pub_preview = if public_key_hex.len() >= 16 {
                        &public_key_hex[..16]
                    } else {
                        public_key_hex.as_str()
                    };
                    println!(
                        "[Merchant OS] Automatic keystore migration SUCCESS: Migrated device '{}' (public key: {}...)",
                        device_id, pub_preview
                    );
                }
                keystore::models::MigrationOutcome::AlreadyMigrated => {
                    println!("[Merchant OS] Keystore check: Device identity is already enrolled in secure storage.");
                }
                keystore::models::MigrationOutcome::NoLegacyKeyFound => {
                    println!("[Merchant OS] Keystore check: No legacy device keys found in application database.");
                }
            }
            Ok(outcome)
        }
        Err(err) => {
            let err_msg = format!(
                "Startup keystore migration failed: {}. Application aborted to prevent data loss or silent key replacement.",
                err
            );
            eprintln!("[Merchant OS] FATAL: {}", err_msg);
            if is_release {
                Err(err_msg)
            } else {
                eprintln!("[Merchant OS] DEBUG mode: Non-fatal keystore migration warning.");
                Err(err_msg)
            }
        }
    }
}

/// Builds the shared `AuthSessionService` wired to the enrolled device keystore.
pub fn build_managed_auth_session_service(
    device_keystore: std::sync::Arc<keystore::DeviceKeystore>,
) -> auth_session::service::AuthSessionService {
    auth_session::service::AuthSessionService::with_keystore(device_keystore)
}

#[cfg(feature = "desktop")]
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir().ok();
            let app_cache_dir = app.path().app_cache_dir().ok();

            // Determine local persistent app database path
            let db_path = resolve_db_path(app_data_dir.clone());

            let db_manager = match open_app_database(&db_path) {
                Ok(manager) => manager,
                Err(err_msg) => {
                    panic!("{}", err_msg);
                }
            };

            let backup_dir = backup::BackupService::get_default_backup_dir_or(
                &db_manager,
                app_data_dir.as_deref(),
            );
            let scratch_dir = app_cache_dir
                .or_else(|| app_data_dir.clone())
                .unwrap_or_else(|| PathBuf::from("."))
                .join("backup_scratch");
            let _ = std::fs::create_dir_all(&scratch_dir);
            let backup_paths = backup::AppBackupPaths {
                backup_dir,
                scratch_dir,
            };

            let auth_session = AuthSession::default();

            let purchase_cache = PreparedPurchaseCache::default();
            let sale_cache = PreparedSaleCache::default();
            let customer_payment_cache = PreparedCustomerPaymentCache::default();
            let supplier_payment_cache = PreparedSupplierPaymentCache::default();
            let expense_cache = PreparedExpenseCache::default();
            let order_conversion_cache = PreparedOrderConversionCache::default();
            let return_cache = PreparedReturnCache::default();
            let stock_correction_cache = PreparedStockCorrectionCache::default();

            let keystore_dir = app_data_dir.unwrap_or_else(|| PathBuf::from(".")).join("keystore");
            let device_keystore = std::sync::Arc::new(keystore::DeviceKeystore::default_for_platform(keystore_dir));
            let auth_session_service = build_managed_auth_session_service(device_keystore.clone());

            // Execute automatic legacy keystore migration
            let is_release = !cfg!(debug_assertions);
            if let Err(migration_err) = run_startup_keystore_migration(&db_manager, &device_keystore, is_release) {
                if is_release {
                    panic!("{}", migration_err);
                }
            }

            app.manage(db_manager);
            app.manage(backup_paths);
            app.manage(device_keystore);
            app.manage(auth_session_service);
            app.manage(auth_session);
            app.manage(purchase_cache);
            app.manage(sale_cache);
            app.manage(customer_payment_cache);
            app.manage(supplier_payment_cache);
            app.manage(expense_cache);
            app.manage(order_conversion_cache);
            app.manage(return_cache);
            app.manage(stock_correction_cache);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // BUILD 15 First-Run Authentication & Admin Onboarding Commands
            commands::get_auth_state,
            commands::create_initial_admin,
            commands::login,
            commands::logout,
            // BUILD 16 Business Profile Onboarding Commands
            commands::get_business_profile,
            commands::save_business_profile,
            // FEATURE 1 Dashboard Commands
            commands::get_dashboard_summary,
            // FEATURE 2 Product Catalog Commands
            commands::get_catalog_products,
            commands::get_catalog_product,
            commands::create_product_batch,
            commands::update_product_catalog,
            // FEATURE 3 Staff & Permissions Commands
            commands::get_employees,
            commands::create_employee,
            commands::set_employee_status,
            commands::grant_permission,
            commands::revoke_permission,
            commands::get_current_user_permissions,
            commands::get_system_status,

            commands::get_purchase_form_data,
            commands::create_supplier_for_purchase,
            commands::resolve_barcode_for_purchase,
            commands::search_products_for_purchase,
            commands::prepare_purchase,
            commands::confirm_purchase,
            // BUILD 07 Sales / POS Commands
            commands::get_sales_form_data,
            commands::create_customer_for_sale,
            commands::resolve_barcode_for_sale,
            commands::search_products_for_sale,
            commands::prepare_sale,
            commands::confirm_sale,
            // BUILD 08 Customer Credits & Payments Commands
            commands::get_customer_credits_summary,
            commands::get_customer_ledger_history,
            commands::prepare_customer_payment,
            commands::confirm_customer_payment,
            // PACKAGE B / FEATURE 1 Supplier Payments Commands
            commands::get_suppliers_summary,
            commands::get_supplier_ledger_history,
            commands::prepare_supplier_payment,
            commands::confirm_supplier_payment,
            // PACKAGE B / FEATURE 2 Expenses Commands
            commands::get_expenses_summary,
            commands::prepare_expense,
            commands::confirm_expense,
            commands::cancel_expense,
            // PACKAGE B / FEATURE 3 Unified Sales & Purchase History Commands
            commands::get_unified_transactions,
            commands::get_sale_detail,
            commands::get_purchase_detail,
            // BUILD 09 Customer Orders Commands
            commands::get_customer_orders_form_data,
            commands::get_customer_orders_summary,
            commands::get_customer_order_detail,
            commands::create_customer_order,
            commands::update_customer_order,
            commands::cancel_customer_order,
            commands::prepare_order_conversion,
            commands::confirm_order_conversion,
            // BUILD 10 Returns & Stock Reversal Commands
            commands::get_returns_form_data,
            commands::get_returns_summary,
            commands::get_return_detail,
            commands::prepare_customer_return,
            commands::confirm_customer_return,
            commands::prepare_supplier_return,
            commands::confirm_supplier_return,
            // BUILD 11 Stock Corrections Commands
            commands::get_stock_corrections_form_data,
            commands::get_stock_corrections_summary,
            commands::prepare_stock_correction,
            commands::confirm_stock_correction,
            // BUILD 12 Offline Sync & Backup Commands
            commands::get_backup_status,
            commands::toggle_auto_backup,
            commands::create_manual_backup,
            commands::trigger_auto_backup,
            commands::validate_backup,
            commands::restore_backup,
            commands::export_backup,
            commands::import_backup,
            commands::validate_recovery_backup,
            commands::recover_store_from_backup,
            // BUILD 13 AI & Voice Intelligence Commands
            commands::query_ai,
            commands::get_ai_status,
            commands::get_demand_recommendations,
            // PACKAGE C / FEATURE 3 Daily Report Commands
            commands::get_daily_report,
            commands::get_reports_analytics,
            commands::get_report_expense_details,
            // MERCHANT OS 2.0 — BUILD 01 Identity Foundation Commands
            identity::commands::identity_create_merchant_account,
            identity::commands::identity_get_merchant_account,
            identity::commands::identity_update_account_status,
            identity::commands::identity_create_business,
            identity::commands::identity_get_business,
            identity::commands::identity_list_businesses,
            identity::commands::identity_update_business_status,
            identity::commands::identity_assign_business_user,
            identity::commands::identity_get_business_user,
            identity::commands::identity_list_business_users,
            identity::commands::identity_update_business_user_status,
            identity::commands::identity_register_device,
            identity::commands::identity_get_device,
            identity::commands::identity_list_devices,
            identity::commands::identity_update_device_status,
            // MERCHANT OS 2.0 — BUILD 02 Authentication & Session Commands
            auth_session::commands::auth_request_otp,
            auth_session::commands::auth_verify_otp,
            auth_session::commands::auth_validate_session,
            auth_session::commands::auth_revoke_session,
            auth_session::commands::auth_get_session_context,
            // MERCHANT OS 2.0 — BUILD 03 Device Authorization & Entitlement Commands
            device_auth::commands::device_create_pairing_request,
            device_auth::commands::device_get_pairing_request,
            device_auth::commands::device_approve_pairing_request,
            device_auth::commands::device_consume_pairing_request,
            device_auth::commands::device_revoke_pairing_request,
            device_auth::commands::device_revoke_device,
            device_auth::commands::device_replace_device,
            device_auth::commands::device_check_entitlement,
            device_auth::commands::device_list_merchant_devices,
            // MERCHANT OS 2.0 — BUILD 04 Subscription & Entitlement Commands
            subscription::commands::subscription_list_plans,
            subscription::commands::subscription_get_overview,
            subscription::commands::subscription_create,
            subscription::commands::subscription_activate,
            subscription::commands::subscription_start_trial,
            subscription::commands::subscription_cancel,
            subscription::commands::subscription_evaluate_access,
            // MERCHANT OS 2.0 — BUILD 05 License & Offline Activation Commands
            license::commands::license_get_overview,
            license::commands::license_import,
            license::commands::license_activate_device,
            license::commands::license_revoke,
            license::commands::license_evaluate_access,
            // MERCHANT OS 2.0 — BUILD 06A Cloud Account Backend Commands
            cloud::commands::cloud_dispatch_api,
            cloud::commands::cloud_authenticate,
            cloud::commands::cloud_logout,
            cloud::commands::cloud_get_me,
            cloud::commands::cloud_get_account_overview,
            // MERCHANT OS 2.0 — BUILD 06B Control Center Commands
            control_center::commands::control_center_has_admin,
            control_center::commands::control_center_login,
            control_center::commands::control_center_totp_login,
            control_center::commands::control_center_logout,
            control_center::commands::control_center_get_dashboard,
            control_center::commands::control_center_list_merchants,
            control_center::commands::control_center_get_merchant_detail,
            control_center::commands::control_center_update_merchant_status,
            control_center::commands::control_center_list_audit_logs,
            // MERCHANT OS 2.0 — BUILD 06C Cloud Sync Foundation Commands
            sync::commands::sync_create_customer,
            sync::commands::sync_run_cycle,
            sync::commands::sync_push_events,
            sync::commands::sync_pull_events,
            sync::commands::sync_get_status,
            sync::commands::sync_resolve_conflict,
            // MERCHANT OS 2.0 — BUILD 06D Sync Engine & Dashboard Commands
            sync::commands::sync_list_conflicts,
            sync::commands::sync_get_device_statuses,
            sync::commands::control_center_get_merchant_sync_observability,
            sync::commands::sync_worker_start,
            sync::commands::sync_worker_resume,
            sync::commands::sync_worker_stop,
            sync::commands::sync_worker_get_status,
            sync::commands::sync_worker_tick_now,
            sync::commands::sync_worker_set_online,
            sync::commands::sync_retry_failed_events,
            // STAGE 2.3C Persistent Secure Device Keystore Commands
            keystore::commands::keystore_get_status,
            keystore::commands::keystore_has_device_identity,
            keystore::commands::keystore_get_device_public_key,
            // PHASE 1 — TASK 3: WhatsApp-Linked Customer Ordering Commands
            whatsapp::commands::whatsapp_get_config,
            whatsapp::commands::whatsapp_save_config,
            whatsapp::commands::whatsapp_generate_ordering_link,
            whatsapp::commands::whatsapp_parse_message,
            whatsapp::commands::whatsapp_create_order_from_message,
            // PHASE 1 — TASK 4: In-App Order Notifications Commands
            notification::commands::get_notifications,
            notification::commands::mark_notification_as_read,
            notification::commands::mark_all_notifications_as_read,
            notification::commands::dismiss_notification,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn test_resolve_db_path_with_env_override() {
        let _guard = ENV_LOCK.lock().unwrap();
        let override_path = "C:\\MerchantOS_Validation\\test_merchant_os.db";
        std::env::set_var("MERCHANT_OS_DB_PATH", override_path);
        let resolved = resolve_db_path(Some(PathBuf::from("C:\\AppData\\Roaming\\com.merchantos.desktop")));
        assert_eq!(resolved, PathBuf::from(override_path));
        std::env::remove_var("MERCHANT_OS_DB_PATH");
    }

    #[test]
    fn test_resolve_db_path_ignores_empty_env_override() {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::set_var("MERCHANT_OS_DB_PATH", "   ");
        let base = PathBuf::from("C:\\AppData\\Roaming\\com.merchantos.desktop");
        let resolved = resolve_db_path(Some(base.clone()));
        #[cfg(debug_assertions)]
        assert_eq!(resolved, base.join("dev_merchant_os.db"));
        #[cfg(not(debug_assertions))]
        assert_eq!(resolved, base.join("merchant_os.db"));
        std::env::remove_var("MERCHANT_OS_DB_PATH");
    }

    #[test]
    fn test_resolve_db_path_default_without_env() {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::remove_var("MERCHANT_OS_DB_PATH");
        let base = PathBuf::from("C:\\AppData\\Roaming\\com.merchantos.desktop");
        let resolved = resolve_db_path(Some(base.clone()));
        #[cfg(debug_assertions)]
        assert_eq!(resolved, base.join("dev_merchant_os.db"));
        #[cfg(not(debug_assertions))]
        assert_eq!(resolved, base.join("merchant_os.db"));
    }

    #[test]
    fn test_release_failure_mode_does_not_fallback_to_in_memory() {
        let invalid_path = std::env::temp_dir();
        let result = open_app_database_with_mode(&invalid_path, true);
        assert!(result.is_err(), "Release mode must return Err and fail fast on database failure");
        let err_msg = result.err().unwrap();
        assert!(err_msg.contains("FATAL: Failed to open Merchant OS database"));
        assert!(err_msg.contains("Application aborted to prevent data loss"));
    }

    #[test]
    fn test_debug_failure_mode_falls_back_to_in_memory() {
        let invalid_path = std::env::temp_dir();
        let result = open_app_database_with_mode(&invalid_path, false);
        assert!(result.is_ok(), "Debug mode should fall back to in-memory SQLite if required");
        let manager = result.ok().unwrap();
        assert_eq!(manager.db_path(), None, "In-memory database must have db_path == None");
    }
}
