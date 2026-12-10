use desktop_lib::cloud::config::{CloudConfig, Environment};
use desktop_lib::cloud::db::CloudDatabaseManager;
use desktop_lib::cloud::models::*;
use desktop_lib::cloud::repository::CloudRepository;
use desktop_lib::cloud::server::CloudHttpServer;
use desktop_lib::cloud::service::CloudService;
use rusqlite::Connection;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn find_available_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("Must bind to ephemeral port");
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    port
}

fn send_raw_http(port: u16, request: &str) -> String {
    let mut stream = TcpStream::connect_timeout(
        &format!("127.0.0.1:{}", port).parse().unwrap(),
        Duration::from_millis(2000),
    )
    .expect("Connection to test server must succeed");

    stream
        .set_read_timeout(Some(Duration::from_millis(3000)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_millis(2000)))
        .unwrap();

    stream.write_all(request.as_bytes()).unwrap();
    stream.flush().unwrap();

    let mut response = Vec::new();
    let mut buf = [0u8; 4096];
    let start = Instant::now();

    while start.elapsed() < Duration::from_millis(3000) {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                response.extend_from_slice(&buf[..n]);
                let s = String::from_utf8_lossy(&response);
                if let Some(pos) = s.find("\r\n\r\n") {
                    if let Some(cl_pos) = s.to_lowercase().find("content-length:") {
                        let cl_line = s[cl_pos..].split("\r\n").next().unwrap();
                        if let Some(cl_val) = cl_line.split(':').nth(1) {
                            if let Ok(cl) = cl_val.trim().parse::<usize>() {
                                if response.len() >= pos + 4 + cl {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            Err(_) => break,
        }
    }

    String::from_utf8_lossy(&response).to_string()
}

fn create_temp_db_path(prefix: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    p.push(format!("merchant_cloud_{}_{}.db", prefix, nanos));
    p
}

// ================================================================================================
// 1. PRODUCTION CONFIGURATION AUDIT TESTS
// ================================================================================================

#[test]
fn test_production_cors_insecure_localhost_rejected_in_prod() {
    let config = CloudConfig {
        environment: Environment::Production,
        host: "127.0.0.1".to_string(),
        port: 8443,
        database_path: "/var/lib/merchantos/production_cloud.db".to_string(),
        allowed_origins: vec!["http://localhost:5173".to_string()], // Must be rejected in production
        max_request_body_size_bytes: 2 * 1024 * 1024,
        request_timeout_ms: 15_000,
        server_secret: "a_very_strong_random_secret_with_more_than_32_characters_12345".to_string(),
        log_level: "info".to_string(),
        trusted_proxies: vec![],
        totp_encryption_key: Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string()),
        webauthn_rp_id: "merchantos.com".to_string(),
        webauthn_allowed_origins: vec!["https://control.merchantos.com".to_string()],
    };

    let err = config
        .validate()
        .expect_err("Production must reject http://localhost origin");
    assert_eq!(err.field, "allowed_origins");
    assert!(err.message.contains("HTTPS"));
}

#[test]
fn test_production_config_empty_host_rejected() {
    let config = CloudConfig {
        environment: Environment::Production,
        host: "   ".to_string(), // Whitespace / empty
        port: 8443,
        database_path: "/var/lib/merchantos/production_cloud.db".to_string(),
        allowed_origins: vec!["https://control.merchantos.com".to_string()],
        max_request_body_size_bytes: 2 * 1024 * 1024,
        request_timeout_ms: 15_000,
        server_secret: "a_very_strong_random_secret_with_more_than_32_characters_12345".to_string(),
        log_level: "info".to_string(),
        trusted_proxies: vec![],
        totp_encryption_key: Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string()),
        webauthn_rp_id: "merchantos.com".to_string(),
        webauthn_allowed_origins: vec!["https://control.merchantos.com".to_string()],
    };

    let err = config.validate().expect_err("Must reject empty host");
    assert_eq!(err.field, "host");
    assert!(err.message.contains("empty"));
}

#[test]
fn test_production_config_tauri_and_https_allowed() {
    let config = CloudConfig {
        environment: Environment::Production,
        host: "127.0.0.1".to_string(),
        port: 8443,
        database_path: "/var/lib/merchantos/production_cloud.db".to_string(),
        allowed_origins: vec![
            "https://control.merchantos.com".to_string(),
            "tauri://localhost".to_string(),
        ],
        max_request_body_size_bytes: 2 * 1024 * 1024,
        request_timeout_ms: 15_000,
        server_secret: "a_very_strong_random_secret_with_more_than_32_characters_12345".to_string(),
        log_level: "info".to_string(),
        trusted_proxies: vec![],
        totp_encryption_key: Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string()),
        webauthn_rp_id: "merchantos.com".to_string(),
        webauthn_allowed_origins: vec!["https://control.merchantos.com".to_string()],
    };

    assert!(
        config.validate().is_ok(),
        "HTTPS and Tauri origins are permitted in production"
    );
}

// ================================================================================================
// 2. DATABASE PERSISTENCE, BACKUP, AND DISASTER RECOVERY TESTS
// ================================================================================================

#[test]
fn test_cloud_database_backup_and_restore_cycle() {
    let primary_db_path = create_temp_db_path("primary");
    let backup_path = create_temp_db_path("backup");
    let restored_db_path = create_temp_db_path("restored");

    // 1. Initialize primary cloud database
    let primary_mgr = CloudDatabaseManager::open(&primary_db_path)
        .expect("Primary cloud database must initialize cleanly");
    let service = CloudService::new();

    // 2. Insert synthetic business records
    primary_mgr
        .with_connection(|conn| {
            service
                .create_merchant_account(
                    conn,
                    "macct_backup_test",
                    Some("Backup Store"),
                    CloudMerchantAccountStatus::Active,
                )
                .unwrap();
            service
                .create_business(
                    conn,
                    "biz_backup_test",
                    "macct_backup_test",
                    "Primary Store",
                    CloudBusinessStatus::Active,
                )
                .unwrap();
            service
                .create_business_user(
                    conn,
                    "cbu_backup_test",
                    "macct_backup_test",
                    "biz_backup_test",
                    "user_owner_backup",
                    CloudUserRole::Owner,
                    CloudBusinessUserStatus::Active,
                )
                .unwrap();
            service
                .create_device(
                    conn,
                    "dev_backup_test",
                    "macct_backup_test",
                    CloudDeviceType::Desktop,
                    "Terminal 1",
                    CloudDeviceStatus::Active,
                )
                .unwrap();
            Ok(())
        })
        .unwrap();

    // 3. Perform online backup
    primary_mgr
        .backup(&backup_path)
        .expect("Online SQLite backup must succeed");

    assert!(backup_path.exists(), "Backup file must be created on disk");
    let backup_size = fs::metadata(&backup_path).unwrap().len();
    assert!(backup_size > 0, "Backup file must not be empty");

    // 4. Verify primary database remains completely intact and operational
    assert!(primary_mgr.check_readiness().unwrap());

    // 5. Open a brand new empty database and restore from backup
    let restored_mgr =
        CloudDatabaseManager::open(&restored_db_path).expect("Restored database must initialize");
    restored_mgr
        .restore_from(&backup_path)
        .expect("Restore from backup must succeed");

    // 6. Verify restored database contains all synthetic records
    let repo = CloudRepository::new();
    restored_mgr
        .with_connection(|conn| {
            let acct = repo
                .get_merchant_account_by_id(conn, "macct_backup_test")
                .unwrap()
                .expect("Account must exist in restored database");
            assert_eq!(acct.name.as_deref(), Some("Backup Store"));

            let biz = repo
                .get_business_by_id(conn, "biz_backup_test")
                .unwrap()
                .expect("Business must exist in restored database");
            assert_eq!(biz.name, "Primary Store");

            let dev = repo
                .get_device_by_id(conn, "dev_backup_test")
                .unwrap()
                .expect("Device must exist in restored database");
            assert_eq!(dev.device_name, "Terminal 1");

            let users = repo
                .get_business_users_by_merchant(conn, "macct_backup_test")
                .unwrap();
            assert_eq!(users.len(), 1);
            assert_eq!(users[0].user_id, "user_owner_backup");

            Ok(())
        })
        .unwrap();

    // Cleanup temporary test files
    let _ = fs::remove_file(primary_db_path);
    let _ = fs::remove_file(backup_path);
    let _ = fs::remove_file(restored_db_path);
}

#[test]
fn test_cloud_database_persistence_across_restart() {
    let db_path = create_temp_db_path("persist");
    let service = CloudService::new();

    // 1. Open database and write synthetic account
    {
        let mgr = CloudDatabaseManager::open(&db_path).expect("First open must succeed");
        mgr.with_connection(|conn| {
            service
                .create_merchant_account(
                    conn,
                    "macct_persist_test",
                    Some("Persistent Grocery"),
                    CloudMerchantAccountStatus::Active,
                )
                .unwrap();
            Ok(())
        })
        .unwrap();
        // mgr drops here, closing connection
    }

    // 2. Re-open database at the same path (simulating service restart)
    {
        let mgr2 =
            CloudDatabaseManager::open(&db_path).expect("Re-open after shutdown must succeed");

        // Verify data was preserved across restart and migrations did not corrupt state
        let repo = CloudRepository::new();
        mgr2.with_connection(|conn| {
            let acct = repo
                .get_merchant_account_by_id(conn, "macct_persist_test")
                .unwrap()
                .expect("Account must persist across restart");
            assert_eq!(acct.name.as_deref(), Some("Persistent Grocery"));
            Ok(())
        })
        .unwrap();

        assert!(mgr2.check_readiness().unwrap());
    }

    let _ = fs::remove_file(db_path);
}

#[test]
fn test_database_error_response_is_sanitized() {
    // Verify that database errors returned to HTTP callers are clean and sanitized
    let port = find_available_port();
    let mut config = CloudConfig::default();
    config.port = port;
    config.environment = Environment::Test;

    let db = Arc::new(CloudDatabaseManager::open_in_memory().unwrap());

    // Corrupt schema state in memory to force database error on dispatch
    db.with_connection(|conn| {
        conn.execute("DROP TABLE cloud_merchant_accounts", [])
            .unwrap();
        Ok(())
    })
    .unwrap();

    let server = Arc::new(CloudHttpServer::new(config, db));
    let s_clone = Arc::clone(&server);
    std::thread::spawn(move || {
        let _ = s_clone.start();
    });

    for _ in 0..50 {
        if TcpStream::connect(format!("127.0.0.1:{}", port)).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    let payload = serde_json::json!({
        "merchantAccountId": "cmacct_test",
        "deviceId": "cdev_test",
        "userId": "usr_test"
    });
    let payload_str = payload.to_string();
    let req = format!(
        "POST /api/v1/auth/challenge HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        payload_str.len(),
        payload_str
    );

    let resp = send_raw_http(port, &req);
    assert!(
        resp.starts_with("HTTP/1.1 500 Internal Server Error")
            || resp.starts_with("HTTP/1.1 503 Service Unavailable"),
        "Unexpected status: {}",
        resp
    );
    // Ensure no SQLite file paths, stack traces, or internal query syntax leaked
    assert!(!resp.contains("C:\\"));
    assert!(!resp.contains("/var/lib/"));
    assert!(!resp.contains("near \"DROP\": syntax error"));
    assert!(resp.contains("DATABASE_ERROR"));
    assert!(resp.contains("operation failed") || resp.contains("temporarily unavailable"));

    server.stop();
}

// ================================================================================================
// 3. SERVICE LIFECYCLE & PORT REBINDING
// ================================================================================================

#[test]
fn test_service_clean_restart_and_port_rebinding() {
    let port = find_available_port();
    let mut config = CloudConfig::default();
    config.port = port;
    config.environment = Environment::Test;

    let db = Arc::new(CloudDatabaseManager::open_in_memory().unwrap());

    // 1. Start Server 1
    let server1 = Arc::new(CloudHttpServer::new(config.clone(), Arc::clone(&db)));
    let s1_clone = Arc::clone(&server1);
    std::thread::spawn(move || {
        let _ = s1_clone.start();
    });

    for _ in 0..50 {
        if TcpStream::connect(format!("127.0.0.1:{}", port)).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    let live1 = send_raw_http(
        port,
        "GET /health/live HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(live1.starts_with("HTTP/1.1 200 OK"));
    assert!(live1.contains("LIVE"));

    // 2. Stop Server 1
    server1.stop();
    assert!(!server1.is_running());
    std::thread::sleep(Duration::from_millis(100));

    // 3. Start Server 2 on the exact same port immediately
    let server2 = Arc::new(CloudHttpServer::new(config, db));
    let s2_clone = Arc::clone(&server2);
    std::thread::spawn(move || {
        let _ = s2_clone.start();
    });

    for _ in 0..50 {
        if TcpStream::connect(format!("127.0.0.1:{}", port)).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    let live2 = send_raw_http(
        port,
        "GET /health/live HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(live2.starts_with("HTTP/1.1 200 OK"));
    assert!(live2.contains("LIVE"));

    server2.stop();
    assert!(!server2.is_running());
}

// ================================================================================================
// 4. CLI BINARY COMMANDS VERIFICATION
// ================================================================================================

#[test]
fn test_cli_binary_help_and_version() {
    let bin_path = env!("CARGO_BIN_EXE_merchant-os-cloud");

    // 1. Test --help
    let help_output = Command::new(bin_path)
        .arg("--help")
        .output()
        .expect("Must execute merchant-os-cloud --help");

    assert!(help_output.status.success());
    let stdout_help = String::from_utf8_lossy(&help_output.stdout);
    assert!(stdout_help.contains("USAGE:"));
    assert!(stdout_help.contains("--migrate"));
    assert!(stdout_help.contains("--validate"));
    assert!(stdout_help.contains("--backup"));

    // 2. Test --version
    let ver_output = Command::new(bin_path)
        .arg("--version")
        .output()
        .expect("Must execute merchant-os-cloud --version");

    assert!(ver_output.status.success());
    let stdout_ver = String::from_utf8_lossy(&ver_output.stdout);
    assert!(stdout_ver.contains("merchant-os-cloud 0.1.0"));
}

#[test]
fn test_cli_binary_validate_production_fail_closed_without_listening() {
    let bin_path = env!("CARGO_BIN_EXE_merchant-os-cloud");

    // Incomplete production configuration (no secret)
    let output = Command::new(bin_path)
        .arg("--validate")
        .env("MERCHANT_OS_ENV", "production")
        .env("MERCHANT_OS_CLOUD_DB_PATH", "/tmp/cloud.db")
        .env_remove("MERCHANT_OS_SERVER_SECRET")
        .output()
        .expect("Must execute --validate");

    assert!(
        !output.status.success(),
        "Must exit with non-zero status on invalid production config"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("FATAL"));
    assert!(stderr.contains("server_secret"));
}

#[test]
fn test_cli_binary_validate_valid_production_success() {
    let bin_path = env!("CARGO_BIN_EXE_merchant-os-cloud");

    let output = Command::new(bin_path)
        .arg("--validate")
        .env("MERCHANT_OS_ENV", "production")
        .env("MERCHANT_OS_CLOUD_PORT", "9090")
        .env("MERCHANT_OS_CLOUD_DB_PATH", "data/test_prod.db")
        .env(
            "MERCHANT_OS_SERVER_SECRET",
            "super_strong_random_secret_with_32_chars_ok",
        )
        .env(
            "MERCHANT_OS_ALLOWED_ORIGINS",
            "https://control.merchantos.com",
        )
        .env("MERCHANT_OS_WEBAUTHN_RP_ID", "merchantos.com")
        .env(
            "MERCHANT_OS_WEBAUTHN_ALLOWED_ORIGINS",
            "https://control.merchantos.com",
        )
        .env(
            "MOS_TOTP_ENCRYPTION_KEY",
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )
        .output()
        .expect("Must execute --validate");

    assert!(
        output.status.success(),
        "Valid production configuration must succeed: {:?}",
        output
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Configuration validated successfully."));
    assert!(stdout.contains("Secret: [REDACTED: "));
    // Ensure actual secret is never printed
    assert!(!stdout.contains("super_strong_random_secret_with_32_chars_ok"));
}

#[test]
fn test_cli_binary_migrate_and_backup_commands() {
    let bin_path = env!("CARGO_BIN_EXE_merchant-os-cloud");
    let db_path = create_temp_db_path("cli_migrate");
    let backup_path = create_temp_db_path("cli_backup");

    // 1. Execute --migrate
    let migrate_output = Command::new(bin_path)
        .arg("--migrate")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .output()
        .expect("Must execute --migrate");

    assert!(
        migrate_output.status.success(),
        "Migration command must succeed: {:?}",
        migrate_output
    );
    let stdout_mig = String::from_utf8_lossy(&migrate_output.stdout);
    assert!(
        stdout_mig.contains("migrations verified")
            || stdout_mig.contains("Database migrations applied")
    );
    assert!(db_path.exists(), "Database file must exist after migration");

    // 2. Execute --backup
    let backup_output = Command::new(bin_path)
        .arg("--backup")
        .arg(backup_path.to_str().unwrap())
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .output()
        .expect("Must execute --backup");

    assert!(
        backup_output.status.success(),
        "Backup command must succeed: {:?}",
        backup_output
    );
    let stdout_bak = String::from_utf8_lossy(&backup_output.stdout);
    assert!(stdout_bak.contains("backup completed successfully"));
    assert!(
        backup_path.exists(),
        "Backup file must exist after --backup"
    );

    let _ = fs::remove_file(db_path);
    let _ = fs::remove_file(backup_path);
}

#[test]
fn test_cli_binary_bootstrap_admin_happy_path_and_refusal() {
    let bin_path = env!("CARGO_BIN_EXE_merchant-os-cloud");
    let db_path = create_temp_db_path("cli_bootstrap");

    // 1. Initial bootstrap via piped stdin with explicit --full-name
    let setup_secret_1 = "test_setup_secret_happy_1_min_32_chars!!";
    let mut child = Command::new(bin_path)
        .arg("--bootstrap-admin")
        .arg("rootadmin")
        .arg("--full-name")
        .arg("System Admin")
        .arg("--setup-secret-stdin")
        .arg("--password-stdin")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Must spawn --bootstrap-admin");

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(format!("{}\nStr0ngP@ssw0rd!\n", setup_secret_1).as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().expect("Must complete bootstrap");

    assert!(
        output.status.success(),
        "Initial bootstrap command must succeed: {:?}",
        output
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr_1 = String::from_utf8_lossy(&output.stderr);
    assert!(stdout.contains("PLATFORM ADMINISTRATOR BOOTSTRAP COMPLETE"));
    assert!(stdout.contains("rootadmin"));
    // Enforce that password and setup secret are NEVER printed
    assert!(!stdout.contains("Str0ngP@ssw0rd!"));
    assert!(!stdout.contains(setup_secret_1));
    assert!(!stderr_1.contains("Str0ngP@ssw0rd!"));
    assert!(!stderr_1.contains(setup_secret_1));

    // Verify in database that rootadmin exists with the explicitly configured full name
    {
        let conn = Connection::open(&db_path).unwrap();
        let (admin_count, full_name): (i64, String) = conn
            .query_row(
                "SELECT count(*), full_name FROM platform_admins WHERE username = 'rootadmin'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(admin_count, 1);
        assert_eq!(full_name, "System Admin");
    }

    // 2. Refusal when administrator already exists
    let setup_secret_2 = "test_setup_secret_happy_2_min_32_chars!!";
    let mut second_child = Command::new(bin_path)
        .arg("--bootstrap-admin")
        .arg("another_admin")
        .arg("--full-name")
        .arg("Second Admin")
        .arg("--setup-secret-stdin")
        .arg("--password-stdin")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Must spawn second --bootstrap-admin");

    if let Some(mut stdin) = second_child.stdin.take() {
        stdin
            .write_all(format!("{}\nDifferentP@ss123!\n", setup_secret_2).as_bytes())
            .unwrap();
    }
    let second_output = second_child
        .wait_with_output()
        .expect("Must complete second run");

    assert!(
        !second_output.status.success(),
        "Second bootstrap must be refused"
    );
    let stderr = String::from_utf8_lossy(&second_output.stderr);
    assert!(stderr.contains("FATAL") && stderr.contains("Platform administrator already exists"));

    let _ = fs::remove_file(db_path);
}

#[test]
fn test_cli_binary_bootstrap_admin_rejects_positional_password() {
    let bin_path = env!("CARGO_BIN_EXE_merchant-os-cloud");
    let db_path = create_temp_db_path("cli_bootstrap_pos_reject");

    // Pre-initialize database migrations so tables exist
    let mig_output = Command::new(bin_path)
        .arg("--migrate")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .output()
        .expect("Pre-migration must succeed");
    assert!(mig_output.status.success());

    // Regression Test A: 2 positional arguments (--bootstrap-admin <username> <legacy-password>)
    // Must NOT treat the second argument as full_name; must fail closed before any write
    let output_2args = Command::new(bin_path)
        .arg("--bootstrap-admin")
        .arg("aditya")
        .arg("MySecretPassword123!")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .output()
        .expect("Must execute --bootstrap-admin with 2 arguments");

    assert!(
        !output_2args.status.success(),
        "2-argument legacy invocation must be rejected"
    );
    let stderr_2 = String::from_utf8_lossy(&output_2args.stderr);
    let stdout_2 = String::from_utf8_lossy(&output_2args.stdout);
    assert!(
        stderr_2.contains("FATAL")
            && stderr_2
                .contains("Plaintext passwords or secrets are never accepted as command-line arguments"),
        "Must inform operator of security policy: {}",
        stderr_2
    );
    assert!(
        !stderr_2.contains("MySecretPassword123!"),
        "Password must not appear in stderr"
    );
    assert!(
        !stdout_2.contains("MySecretPassword123!"),
        "Password must not appear in stdout"
    );

    // Regression Test: 3 positional arguments (--bootstrap-admin <username> <legacy-password> <full_name>)
    let output_3args = Command::new(bin_path)
        .arg("--bootstrap-admin")
        .arg("rootadmin")
        .arg("Str0ngP@ssw0rd!")
        .arg("System Admin")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .output()
        .expect("Must execute --bootstrap-admin with 3 arguments");

    assert!(
        !output_3args.status.success(),
        "3-argument legacy invocation must be rejected"
    );
    let stderr_3 = String::from_utf8_lossy(&output_3args.stderr);
    let stdout_3 = String::from_utf8_lossy(&output_3args.stdout);
    assert!(
        stderr_3.contains("FATAL")
            && stderr_3
                .contains("Plaintext passwords or secrets are never accepted as command-line arguments"),
        "Must inform operator of security policy: {}",
        stderr_3
    );
    assert!(
        !stderr_3.contains("Str0ngP@ssw0rd!"),
        "Password must not appear in stderr"
    );
    assert!(
        !stdout_3.contains("Str0ngP@ssw0rd!"),
        "Password must not appear in stdout"
    );

    // Regression Test B & C: Verify database state - NO administrator created, NO password persisted
    {
        let conn = Connection::open(&db_path).unwrap();
        let admin_count: i64 = conn
            .query_row("SELECT count(*) FROM platform_admins", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            admin_count, 0,
            "Rejected invocations must not create any platform administrator"
        );

        let leak_count: i64 = conn
            .query_row(
                "SELECT count(*) FROM platform_admins WHERE full_name LIKE '%MySecretPassword123!%' OR full_name LIKE '%Str0ngP@ssw0rd!%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            leak_count, 0,
            "Password must never be persisted in full_name or any other field"
        );
    }

    let _ = fs::remove_file(db_path);
}

#[test]
fn test_cli_binary_bootstrap_admin_with_env_password_and_weak_password_rejection() {
    let bin_path = env!("CARGO_BIN_EXE_merchant-os-cloud");
    let db_path = create_temp_db_path("cli_bootstrap_env");

    // 1. Reject weak password via stdin
    let setup_secret_weak = "test_setup_secret_env_weak_min_32_chars!";
    let mut weak_child = Command::new(bin_path)
        .arg("--bootstrap-admin")
        .arg("env_admin")
        .arg("--setup-secret-stdin")
        .arg("--password-stdin")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Must spawn with weak password");

    if let Some(mut stdin) = weak_child.stdin.take() {
        stdin
            .write_all(format!("{}\nweak\n", setup_secret_weak).as_bytes())
            .unwrap();
    }
    let weak_output = weak_child.wait_with_output().expect("Must complete");

    assert!(
        !weak_output.status.success(),
        "Weak password must be rejected"
    );
    let stderr_weak = String::from_utf8_lossy(&weak_output.stderr);
    assert!(stderr_weak.contains("Password must be at least 14 characters long"));

    // 2. Reject empty password via stdin
    let setup_secret_empty = "test_setup_secret_env_empty_min_32chars!";
    let mut empty_child = Command::new(bin_path)
        .arg("--bootstrap-admin")
        .arg("empty_admin")
        .arg("--setup-secret-stdin")
        .arg("--password-stdin")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Must spawn with empty password");

    if let Some(mut stdin) = empty_child.stdin.take() {
        stdin
            .write_all(format!("{}\n\n", setup_secret_empty).as_bytes())
            .unwrap();
    }
    let empty_output = empty_child.wait_with_output().expect("Must complete");

    assert!(
        !empty_output.status.success(),
        "Empty password must be rejected"
    );
    let stderr_empty = String::from_utf8_lossy(&empty_output.stderr);
    assert!(stderr_empty.contains("cannot be empty"));

    // 3. Succeed using MERCHANT_OS_BOOTSTRAP_ADMIN_PASSWORD environment variable (omitting --full-name uses safe default)
    let setup_secret_env = "test_setup_secret_env_ok_min_32_chars!!!";
    let mut env_child = Command::new(bin_path)
        .arg("--bootstrap-admin")
        .arg("env_admin")
        .arg("--setup-secret-stdin")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .env("MERCHANT_OS_BOOTSTRAP_ADMIN_PASSWORD", "EnvStr0ngP@ss123!")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Must spawn --bootstrap-admin with env password");

    if let Some(mut stdin) = env_child.stdin.take() {
        stdin
            .write_all(format!("{}\n", setup_secret_env).as_bytes())
            .unwrap();
    }
    let env_output = env_child
        .wait_with_output()
        .expect("Must complete --bootstrap-admin with env password");

    assert!(
        env_output.status.success(),
        "Bootstrap via env password must succeed: {:?}",
        env_output
    );
    let stdout_env = String::from_utf8_lossy(&env_output.stdout);
    let stderr_env = String::from_utf8_lossy(&env_output.stderr);
    assert!(stdout_env.contains("PLATFORM ADMINISTRATOR BOOTSTRAP COMPLETE"));
    assert!(!stdout_env.contains("EnvStr0ngP@ss123!"));
    assert!(!stdout_env.contains(setup_secret_env));
    assert!(!stderr_env.contains("EnvStr0ngP@ss123!"));
    assert!(!stderr_env.contains(setup_secret_env));

    // Verify default full_name in database is "Platform Administrator"
    {
        let conn = Connection::open(&db_path).unwrap();
        let full_name: String = conn
            .query_row(
                "SELECT full_name FROM platform_admins WHERE username = 'env_admin'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            full_name, "Platform Administrator",
            "Omitting --full-name must default to Platform Administrator"
        );
    }

    let _ = fs::remove_file(db_path);
}

#[test]
fn test_cli_binary_bootstrap_admin_full_name_handling_and_validation() {
    let bin_path = env!("CARGO_BIN_EXE_merchant-os-cloud");

    // Regression Test D: Explicit --full-name <NAME> works and is preserved in database
    {
        let db_path = create_temp_db_path("cli_fn_explicit");
        let setup_secret = "test_setup_secret_fn_explicit_32_chars!!";
        let mut child = Command::new(bin_path)
            .arg("--bootstrap-admin")
            .arg("named_admin")
            .arg("--full-name")
            .arg("Alice In Wonderland")
            .arg("--setup-secret-stdin")
            .arg("--password-stdin")
            .env("MERCHANT_OS_ENV", "development")
            .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("Must spawn with explicit --full-name");

        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(format!("{}\nStr0ngP@ssw0rd1!\n", setup_secret).as_bytes())
                .unwrap();
        }
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!stdout.contains(setup_secret));
        assert!(!stderr.contains(setup_secret));
        assert!(!stdout.contains("Str0ngP@ssw0rd1!"));
        assert!(!stderr.contains("Str0ngP@ssw0rd1!"));

        let conn = Connection::open(&db_path).unwrap();
        let full_name: String = conn
            .query_row(
                "SELECT full_name FROM platform_admins WHERE username = 'named_admin'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            full_name, "Alice In Wonderland",
            "Explicit --full-name must be persisted in database"
        );
        let _ = fs::remove_file(db_path);
    }

    // Regression Test E: Omitting --full-name uses safe default "Platform Administrator"
    {
        let db_path = create_temp_db_path("cli_fn_default");
        let setup_secret = "test_setup_secret_fn_default_32_chars!!!";
        let mut child = Command::new(bin_path)
            .arg("--bootstrap-admin")
            .arg("default_admin")
            .arg("--setup-secret-stdin")
            .arg("--password-stdin")
            .env("MERCHANT_OS_ENV", "development")
            .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("Must spawn without --full-name");

        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(format!("{}\nStr0ngP@ssw0rd2!\n", setup_secret).as_bytes())
                .unwrap();
        }
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!stdout.contains(setup_secret));
        assert!(!stderr.contains(setup_secret));
        assert!(!stdout.contains("Str0ngP@ssw0rd2!"));
        assert!(!stderr.contains("Str0ngP@ssw0rd2!"));

        let conn = Connection::open(&db_path).unwrap();
        let full_name: String = conn
            .query_row(
                "SELECT full_name FROM platform_admins WHERE username = 'default_admin'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            full_name, "Platform Administrator",
            "Omitting --full-name must use Platform Administrator default"
        );
        let _ = fs::remove_file(db_path);
    }

    // Regression Test F: Missing or malformed --full-name arguments fail safely
    let db_path = create_temp_db_path("cli_fn_malformed");

    // F1: Missing value at end of line
    let out_missing = Command::new(bin_path)
        .arg("--bootstrap-admin")
        .arg("testadmin")
        .arg("--full-name")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .output()
        .unwrap();
    assert!(!out_missing.status.success());
    let err_missing = String::from_utf8_lossy(&out_missing.stderr);
    assert!(err_missing.contains("--full-name requires a non-empty name argument"));

    // F2: Next argument starts with '-' (another flag passed where name expected)
    let out_flag_val = Command::new(bin_path)
        .arg("--bootstrap-admin")
        .arg("testadmin")
        .arg("--full-name")
        .arg("--password-stdin")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .output()
        .unwrap();
    assert!(!out_flag_val.status.success());
    let err_flag_val = String::from_utf8_lossy(&out_flag_val.stderr);
    assert!(err_flag_val.contains("--full-name requires a non-empty name argument"));

    // F3: Empty string value
    let out_empty = Command::new(bin_path)
        .arg("--bootstrap-admin")
        .arg("testadmin")
        .arg("--full-name")
        .arg("   ")
        .arg("--password-stdin")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .output()
        .unwrap();
    assert!(!out_empty.status.success());
    let err_empty = String::from_utf8_lossy(&out_empty.stderr);
    assert!(err_empty.contains("--full-name requires a non-empty name argument"));

    // F4: Duplicate --full-name
    let out_dup_fn = Command::new(bin_path)
        .arg("--bootstrap-admin")
        .arg("testadmin")
        .arg("--full-name")
        .arg("First Name")
        .arg("--full-name")
        .arg("Second Name")
        .arg("--password-stdin")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .output()
        .unwrap();
    assert!(!out_dup_fn.status.success());
    let err_dup_fn = String::from_utf8_lossy(&out_dup_fn.stderr);
    assert!(err_dup_fn.contains("Duplicate --full-name argument provided"));

    // F5: Duplicate --bootstrap-admin
    let out_dup_ba = Command::new(bin_path)
        .arg("--bootstrap-admin")
        .arg("admin1")
        .arg("--bootstrap-admin")
        .arg("admin2")
        .arg("--password-stdin")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .output()
        .unwrap();
    assert!(!out_dup_ba.status.success());
    let err_dup_ba = String::from_utf8_lossy(&out_dup_ba.stderr);
    assert!(err_dup_ba.contains("Duplicate --bootstrap-admin argument provided"));

    // F6: Duplicate --password-stdin
    let out_dup_stdin = Command::new(bin_path)
        .arg("--bootstrap-admin")
        .arg("testadmin")
        .arg("--password-stdin")
        .arg("--password-stdin")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .output()
        .unwrap();
    assert!(!out_dup_stdin.status.success());
    let err_dup_stdin = String::from_utf8_lossy(&out_dup_stdin.stderr);
    assert!(err_dup_stdin.contains("Duplicate --password-stdin argument provided"));

    // F7: Standalone --full-name without --bootstrap-admin
    let out_orphan_fn = Command::new(bin_path)
        .arg("--full-name")
        .arg("Orphan Name")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .output()
        .unwrap();
    assert!(!out_orphan_fn.status.success());
    let err_orphan_fn = String::from_utf8_lossy(&out_orphan_fn.stderr);
    assert!(err_orphan_fn.contains("--full-name can only be used with --bootstrap-admin"));

    // F8: Standalone --password-stdin without --bootstrap-admin
    let out_orphan_stdin = Command::new(bin_path)
        .arg("--password-stdin")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .output()
        .unwrap();
    assert!(!out_orphan_stdin.status.success());
    let err_orphan_stdin = String::from_utf8_lossy(&out_orphan_stdin.stderr);
    assert!(err_orphan_stdin.contains("--password-stdin can only be used with --bootstrap-admin"));

    let _ = fs::remove_file(db_path);
}

#[test]
fn test_cli_binary_bootstrap_admin_concurrent_processes() {
    let bin_path = env!("CARGO_BIN_EXE_merchant-os-cloud");
    let db_path = create_temp_db_path("cli_concurrent");

    // Pre-initialize database migrations so concurrent processes only compete on bootstrap
    let mig_output = Command::new(bin_path)
        .arg("--migrate")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .output()
        .expect("Must run --migrate");
    assert!(
        mig_output.status.success(),
        "Migration pre-flight must succeed: {:?}",
        mig_output
    );

    // Spawn two processes simultaneously trying to bootstrap different usernames against the same database
    let setup_secret_a = "test_setup_secret_concurrent_a_32_chars!";
    let setup_secret_b = "test_setup_secret_concurrent_b_32_chars!";

    let mut child_a = Command::new(bin_path)
        .arg("--bootstrap-admin")
        .arg("concurrent_admin_a")
        .arg("--setup-secret-stdin")
        .arg("--password-stdin")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Spawn child A");

    let mut child_b = Command::new(bin_path)
        .arg("--bootstrap-admin")
        .arg("concurrent_admin_b")
        .arg("--setup-secret-stdin")
        .arg("--password-stdin")
        .env("MERCHANT_OS_ENV", "development")
        .env("MERCHANT_OS_CLOUD_DB_PATH", db_path.to_str().unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Spawn child B");

    if let Some(mut stdin) = child_a.stdin.take() {
        let _ = stdin.write_all(format!("{}\nStr0ngP@ssw0rdA!\n", setup_secret_a).as_bytes());
    }
    if let Some(mut stdin) = child_b.stdin.take() {
        let _ = stdin.write_all(format!("{}\nStr0ngP@ssw0rdB!\n", setup_secret_b).as_bytes());
    }

    let out_a = child_a.wait_with_output().unwrap();
    let out_b = child_b.wait_with_output().unwrap();

    assert!(!String::from_utf8_lossy(&out_a.stdout).contains(setup_secret_a));
    assert!(!String::from_utf8_lossy(&out_a.stderr).contains(setup_secret_a));
    assert!(!String::from_utf8_lossy(&out_b.stdout).contains(setup_secret_b));
    assert!(!String::from_utf8_lossy(&out_b.stderr).contains(setup_secret_b));

    let success_count =
        (if out_a.status.success() { 1 } else { 0 }) + (if out_b.status.success() { 1 } else { 0 });
    let fail_count = (if !out_a.status.success() { 1 } else { 0 })
        + (if !out_b.status.success() { 1 } else { 0 });

    assert_eq!(success_count, 1, "Exactly one process must succeed");
    assert_eq!(fail_count, 1, "Exactly one process must fail");

    let failed_stderr = if !out_a.status.success() {
        String::from_utf8_lossy(&out_a.stderr)
    } else {
        String::from_utf8_lossy(&out_b.stderr)
    };
    assert!(failed_stderr.contains("Platform administrator already exists"));

    // Verify final database state: exactly 1 administrator created
    {
        let conn = Connection::open(&db_path).unwrap();
        let count: i64 = conn
            .query_row("SELECT count(*) FROM platform_admins", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            count, 1,
            "Exactly one administrator must exist in database after concurrent process execution"
        );
    }

    let _ = fs::remove_file(db_path);
}
