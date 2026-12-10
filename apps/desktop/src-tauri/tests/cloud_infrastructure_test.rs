use desktop_lib::cloud::config::{CloudConfig, Environment};
use desktop_lib::cloud::crypto;
use desktop_lib::cloud::db::CloudDatabaseManager;
use desktop_lib::cloud::models::*;
use desktop_lib::cloud::server::{redact_sensitive_query_params, CloudHttpServer};
use desktop_lib::cloud::service::CloudService;
use ed25519_dalek::Signer;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

// ================================================================================================
// 1. CONFIGURATION SYSTEM TESTS
// ================================================================================================

#[test]
fn test_dev_configuration_defaults() {
    let config = CloudConfig::default();
    assert_eq!(config.environment, Environment::Development);
    assert_eq!(config.host, "127.0.0.1");
    assert_eq!(config.port, 8080);
    assert!(!config.allowed_origins.is_empty());
    assert!(config.max_request_body_size_bytes >= 1024 * 1024);
    assert!(config.request_timeout_ms >= 1000);
    assert!(config.validate().is_ok(), "Dev default config must validate");
}

#[test]
fn test_test_configuration_memory_allowed() {
    let mut config = CloudConfig::default();
    config.environment = Environment::Test;
    config.database_path = ":memory:".to_string();
    assert!(config.validate().is_ok(), "Test config may use in-memory database");
}

#[test]
fn test_production_configuration_valid() {
    let config = CloudConfig {
        environment: Environment::Production,
        host: "0.0.0.0".to_string(),
        port: 8443,
        database_path: "/var/lib/merchantos/production_cloud.db".to_string(),
        allowed_origins: vec![
            "https://control.merchantos.com".to_string(),
            "https://app.merchantos.com".to_string(),
        ],
        max_request_body_size_bytes: 2 * 1024 * 1024,
        request_timeout_ms: 15_000,
        server_secret: "a_very_strong_random_secret_with_more_than_32_characters_12345".to_string(),
        log_level: "info".to_string(),
        trusted_proxies: vec!["10.0.0.1".to_string()],
        totp_encryption_key: Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string()),
        webauthn_rp_id: "merchantos.com".to_string(),
        webauthn_allowed_origins: vec!["https://control.merchantos.com".to_string()],
    };
    assert!(config.validate().is_ok(), "Valid production configuration must pass validation");
}

#[test]
fn test_production_configuration_missing_secret_fails() {
    let mut config = CloudConfig {
        environment: Environment::Production,
        host: "0.0.0.0".to_string(),
        port: 8443,
        database_path: "/var/lib/merchantos/production_cloud.db".to_string(),
        allowed_origins: vec!["https://control.merchantos.com".to_string()],
        max_request_body_size_bytes: 2 * 1024 * 1024,
        request_timeout_ms: 15_000,
        server_secret: "".to_string(), // Missing
        log_level: "info".to_string(),
        trusted_proxies: vec![],
        totp_encryption_key: Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string()),
        webauthn_rp_id: "merchantos.com".to_string(),
        webauthn_allowed_origins: vec!["https://control.merchantos.com".to_string()],
    };

    let err = config.validate().expect_err("Must reject missing secret");
    assert_eq!(err.field, "server_secret");

    // Short secret
    config.server_secret = "short_secret".to_string();
    let err2 = config.validate().expect_err("Must reject short secret");
    assert_eq!(err2.field, "server_secret");

    // Placeholder dev secret
    config.server_secret = "dev_insecure_secret_for_local_testing_only_32bytes".to_string();
    let err3 = config.validate().expect_err("Must reject dev placeholder secret in production");
    assert_eq!(err3.field, "server_secret");
}

#[test]
fn test_production_configuration_missing_database_fails() {
    let mut config = CloudConfig {
        environment: Environment::Production,
        host: "0.0.0.0".to_string(),
        port: 8443,
        database_path: "".to_string(), // Empty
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

    let err = config.validate().expect_err("Must reject empty database path");
    assert_eq!(err.field, "database_path");

    // In-memory forbidden in production
    config.database_path = ":memory:".to_string();
    let err2 = config.validate().expect_err("Must reject in-memory DB in production");
    assert_eq!(err2.field, "database_path");
}

#[test]
fn test_production_configuration_desktop_database_collision_prevented() {
    let config = CloudConfig {
        environment: Environment::Production,
        host: "0.0.0.0".to_string(),
        port: 8443,
        database_path: "C:\\Users\\merchant\\AppData\\Roaming\\merchant_os.db".to_string(),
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

    let err = config.validate().expect_err("Must reject collision with desktop database file");
    assert_eq!(err.field, "database_path");
    assert!(err.message.contains("desktop user's local database"));
}

#[test]
fn test_production_configuration_wildcard_cors_rejected() {
    let config = CloudConfig {
        environment: Environment::Production,
        host: "0.0.0.0".to_string(),
        port: 8443,
        database_path: "/data/cloud.db".to_string(),
        allowed_origins: vec!["*".to_string()], // Forbidden in prod
        max_request_body_size_bytes: 2 * 1024 * 1024,
        request_timeout_ms: 15_000,
        server_secret: "a_very_strong_random_secret_with_more_than_32_characters_12345".to_string(),
        log_level: "info".to_string(),
        trusted_proxies: vec![],
        totp_encryption_key: Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string()),
        webauthn_rp_id: "merchantos.com".to_string(),
        webauthn_allowed_origins: vec!["https://control.merchantos.com".to_string()],
    };

    let err = config.validate().expect_err("Must reject wildcard CORS origin in production");
    assert_eq!(err.field, "allowed_origins");
    assert!(err.message.contains("Wildcard CORS origin"));
}

#[test]
fn test_wildcard_cors_rejected_in_all_environments() {
    // 1. Development environment rejects '*' and padded '   *   '
    let mut dev_config = CloudConfig::default();
    dev_config.environment = Environment::Development;
    dev_config.allowed_origins = vec!["*".to_string()];
    let err = dev_config.validate().expect_err("Dev must reject wildcard");
    assert_eq!(err.field, "allowed_origins");
    assert!(err.message.contains("Wildcard CORS origin"));

    dev_config.allowed_origins = vec!["   *   ".to_string()];
    let err_padded = dev_config.validate().expect_err("Dev must reject padded wildcard");
    assert_eq!(err_padded.field, "allowed_origins");

    // 2. Test environment rejects '*' and padded ' * '
    let mut test_config = CloudConfig::default();
    test_config.environment = Environment::Test;
    test_config.database_path = ":memory:".to_string();
    test_config.allowed_origins = vec!["*".to_string()];
    let err_test = test_config.validate().expect_err("Test must reject wildcard");
    assert_eq!(err_test.field, "allowed_origins");

    test_config.allowed_origins = vec![" * ".to_string()];
    let err_test_padded = test_config.validate().expect_err("Test must reject padded wildcard");
    assert_eq!(err_test_padded.field, "allowed_origins");

    // 3. Production environment rejects '*' and padded '  *  '
    let mut prod_config = CloudConfig {
        environment: Environment::Production,
        host: "0.0.0.0".to_string(),
        port: 8443,
        database_path: "/data/cloud.db".to_string(),
        allowed_origins: vec!["*".to_string()],
        max_request_body_size_bytes: 2 * 1024 * 1024,
        request_timeout_ms: 15_000,
        server_secret: "a_very_strong_random_secret_with_more_than_32_characters_12345".to_string(),
        log_level: "info".to_string(),
        trusted_proxies: vec![],
        totp_encryption_key: Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string()),
        webauthn_rp_id: "merchantos.com".to_string(),
        webauthn_allowed_origins: vec!["https://control.merchantos.com".to_string()],
    };
    let err_prod = prod_config.validate().expect_err("Prod must reject wildcard");
    assert_eq!(err_prod.field, "allowed_origins");

    prod_config.allowed_origins = vec!["  *  ".to_string()];
    let err_prod_padded = prod_config.validate().expect_err("Prod must reject padded wildcard");
    assert_eq!(err_prod_padded.field, "allowed_origins");

    // 4. Explicit localhost dev origins remain valid
    let default_config = CloudConfig::default();
    assert!(default_config.validate().is_ok());
}

#[test]
fn test_production_configuration_insecure_http_origin_rejected() {
    let config = CloudConfig {
        environment: Environment::Production,
        host: "0.0.0.0".to_string(),
        port: 8443,
        database_path: "/data/cloud.db".to_string(),
        allowed_origins: vec!["http://insecure.merchantos.com".to_string()],
        max_request_body_size_bytes: 2 * 1024 * 1024,
        request_timeout_ms: 15_000,
        server_secret: "a_very_strong_random_secret_with_more_than_32_characters_12345".to_string(),
        log_level: "info".to_string(),
        trusted_proxies: vec![],
        totp_encryption_key: Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string()),
        webauthn_rp_id: "merchantos.com".to_string(),
        webauthn_allowed_origins: vec!["https://control.merchantos.com".to_string()],
    };

    let err = config.validate().expect_err("Must reject insecure HTTP origin in production");
    assert_eq!(err.field, "allowed_origins");
    assert!(err.message.contains("HTTPS"));
}

#[test]
fn test_safe_summary_redacts_server_secret() {
    let secret = "super_confidential_production_secret_key_12345";
    let mut config = CloudConfig::default();
    config.server_secret = secret.to_string();

    let summary = config.safe_summary();
    assert!(!summary.contains(secret), "Secret must NEVER appear in safe_summary");
    assert!(summary.contains("[REDACTED: 46 chars]"));
}

#[test]
fn test_redact_sensitive_query_params() {
    let path = "/api/v1/auth?token=my_secret_token_123&user=john&password=top_secret_pass";
    let redacted = redact_sensitive_query_params(path);

    assert!(!redacted.contains("my_secret_token_123"));
    assert!(!redacted.contains("top_secret_pass"));
    assert!(redacted.contains("token=[REDACTED]"));
    assert!(redacted.contains("password=[REDACTED]"));
    assert!(redacted.contains("user=john"));
}

// ================================================================================================
// 2. CLOUD DATABASE & READINESS TESTS
// ================================================================================================

#[test]
fn test_cloud_database_manager_isolated_open() {
    let db = CloudDatabaseManager::open_in_memory().expect("Open in-memory cloud DB");
    assert!(db.check_readiness().expect("Readiness probe"));

    // Verify all cloud tables exist
    db.with_connection(|conn| {
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name ASC")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();

        assert!(tables.contains(&"cloud_merchant_accounts".to_string()));
        assert!(tables.contains(&"cloud_businesses".to_string()));
        assert!(tables.contains(&"cloud_business_users".to_string()));
        assert!(tables.contains(&"cloud_devices".to_string()));
        assert!(tables.contains(&"cloud_sessions".to_string()));
        assert!(tables.contains(&"cloud_sync_events".to_string()));
        assert!(tables.contains(&"cloud_sync_cursors".to_string()));
        assert!(tables.contains(&"platform_admins".to_string()));
        assert!(tables.contains(&"platform_admin_sessions".to_string()));
        Ok(())
    })
    .unwrap();
}

// ================================================================================================
// 3. HTTP SERVER OPERATIONAL & SECURITY TESTS
// ================================================================================================

fn find_available_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("Bind ephemeral port");
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    port
}

fn spawn_test_server() -> (Arc<CloudHttpServer>, u16, Arc<CloudDatabaseManager>) {
    let port = find_available_port();
    let mut config = CloudConfig::default();
    config.port = port;
    config.environment = Environment::Test;
    config.database_path = ":memory:".to_string();

    let db = Arc::new(CloudDatabaseManager::open_in_memory().expect("Open test DB"));
    let server = Arc::new(CloudHttpServer::new(config, Arc::clone(&db)));
    let server_clone = Arc::clone(&server);

    std::thread::spawn(move || {
        let _ = server_clone.start();
    });

    // Wait for server to bind and start listening
    for _ in 0..50 {
        if TcpStream::connect(format!("127.0.0.1:{}", port)).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    (server, port, db)
}

fn send_raw_http(port: u16, request: &str) -> String {
    let mut stream = TcpStream::connect(format!("127.0.0.1:{}", port)).expect("Connect to server");
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    stream.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
    stream.write_all(request.as_bytes()).unwrap();

    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    response
}

#[test]
fn test_health_and_readiness_endpoints_over_http() {
    let (server, port, _) = spawn_test_server();

    // 1. Liveness Probe (/health/live)
    let live_req = "GET /health/live HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n";
    let live_resp = send_raw_http(port, live_req);
    assert!(live_resp.starts_with("HTTP/1.1 200 OK"), "Liveness must return 200 OK");
    assert!(live_resp.contains("\"status\":\"LIVE\""));
    assert!(live_resp.contains("X-Request-ID:"));

    // 2. Readiness Probe (/health/ready)
    let ready_req = "GET /health/ready HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n";
    let ready_resp = send_raw_http(port, ready_req);
    assert!(ready_resp.starts_with("HTTP/1.1 200 OK"), "Readiness must return 200 OK when DB ready");
    assert!(ready_resp.contains("\"status\":\"READY\""));
    assert!(ready_resp.contains("\"database\":\"CONNECTED\""));

    // 3. Service Version Info (/api/v1/health)
    let ver_req = "GET /api/v1/health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n";
    let ver_resp = send_raw_http(port, ver_req);
    assert!(ver_resp.starts_with("HTTP/1.1 200 OK"));
    assert!(ver_resp.contains("\"version\":\"0.1.0\""));
    assert!(ver_resp.contains("\"build\":\"BUILD_07\""));

    server.stop();
}

#[test]
fn test_request_body_size_limit_returns_413() {
    let port = find_available_port();
    let mut config = CloudConfig::default();
    config.port = port;
    config.environment = Environment::Test;
    config.max_request_body_size_bytes = 1024; // Small 1KB limit

    let db = Arc::new(CloudDatabaseManager::open_in_memory().unwrap());
    let server = Arc::new(CloudHttpServer::new(config, db));
    let s_clone = Arc::clone(&server);
    std::thread::spawn(move || { let _ = s_clone.start(); });

    for _ in 0..50 {
        if TcpStream::connect(format!("127.0.0.1:{}", port)).is_ok() { break; }
        std::thread::sleep(Duration::from_millis(20));
    }

    // Send payload of 4000 bytes > 1024
    let oversized_body = "x".repeat(4000);
    let req = format!(
        "POST /api/v1/auth/session HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        oversized_body.len(),
        oversized_body
    );

    let resp = send_raw_http(port, &req);
    assert!(resp.starts_with("HTTP/1.1 413 Payload Too Large"), "Must return 413 on oversized payload: {}", resp);
    assert!(resp.contains("PAYLOAD_TOO_LARGE"));

    server.stop();
}

#[test]
fn test_cors_options_preflight_and_origin_headers() {
    let (server, port, _) = spawn_test_server();

    // 1. OPTIONS Preflight
    let options_req = "OPTIONS /api/v1/account HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: http://localhost:5173\r\nConnection: close\r\n\r\n";
    let options_resp = send_raw_http(port, options_req);
    assert!(options_resp.starts_with("HTTP/1.1 204 No Content"));
    assert!(options_resp.contains("Access-Control-Allow-Origin: http://localhost:5173"));
    assert!(options_resp.contains("Access-Control-Allow-Methods: GET, POST, PUT, PATCH, DELETE, OPTIONS"));
    assert!(options_resp.contains("Access-Control-Allow-Headers: Authorization, Content-Type, X-Request-ID, X-Requested-With, X-CSRF-Token"));
    assert!(options_resp.contains("Access-Control-Allow-Credentials: true"));
    assert!(options_resp.contains("Access-Control-Max-Age: 86400"));
    assert!(options_resp.contains("Vary: Origin"));

    server.stop();
}

#[test]
fn test_http_authentication_enforcement() {
    let (server, port, _) = spawn_test_server();

    // GET /api/v1/me without token -> 401 Unauthorized
    let unauth_req = "GET /api/v1/me HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n";
    let resp = send_raw_http(port, unauth_req);
    assert!(resp.starts_with("HTTP/1.1 401 Unauthorized"));
    assert!(resp.contains("UNAUTHORIZED"));
    assert!(resp.contains("X-Request-ID:"));

    server.stop();
}

#[test]
fn test_http_authorization_and_session_lifecycle() {
    let (server, port, db) = spawn_test_server();
    let service = CloudService::new();
    let (signing_key, pub_key) = crypto::generate_ed25519_keypair();

    // Seed merchant account, business user, and device with enrolled public key
    db.with_connection(|conn| {
        service.create_merchant_account(conn, "macct_http_test", Some("HTTP Store"), CloudMerchantAccountStatus::Active).unwrap();
        service.create_business(conn, "biz_http_test", "macct_http_test", "Main Shop", CloudBusinessStatus::Active).unwrap();
        service.create_business_user_with_password(conn, "cbu_http_test", "macct_http_test", "biz_http_test", "user_owner", CloudUserRole::Owner, CloudBusinessUserStatus::Active, "TestOwnerPassword123!").unwrap();
        service.create_device_with_key_and_role(conn, "dev_http_test", "macct_http_test", CloudDeviceType::Desktop, "Pos Terminal", CloudDeviceStatus::Active, Some(&pub_key), Some(CloudUserRole::Owner)).unwrap();
        Ok(())
    }).unwrap();

    // 1. Verify legacy ID-only authentication endpoint POST /api/v1/auth/session is rejected with 401 Unauthorized
    let legacy_auth_payload = serde_json::json!({
        "merchantAccountId": "macct_http_test",
        "businessId": "biz_http_test",
        "userId": "user_owner",
        "deviceId": "dev_http_test"
    });
    let legacy_body_str = legacy_auth_payload.to_string();
    let legacy_req = format!(
        "POST /api/v1/auth/session HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        legacy_body_str.len(),
        legacy_body_str
    );
    let legacy_resp = send_raw_http(port, &legacy_req);
    assert!(legacy_resp.starts_with("HTTP/1.1 401 Unauthorized"), "Legacy ID-only endpoint must return 401: {}", legacy_resp);
    assert!(legacy_resp.contains("UNAUTHORIZED"));
    assert!(legacy_resp.contains("ID-only authentication has been eliminated"));

    // 2. Request authentication challenge via POST /api/v1/auth/challenge
    let chal_payload = serde_json::json!({
        "merchantAccountId": "macct_http_test",
        "deviceId": "dev_http_test",
        "userId": "user_owner"
    });
    let chal_body_str = chal_payload.to_string();
    let chal_req = format!(
        "POST /api/v1/auth/challenge HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        chal_body_str.len(),
        chal_body_str
    );
    let chal_resp = send_raw_http(port, &chal_req);
    assert!(chal_resp.starts_with("HTTP/1.1 200 OK"));
    let chal_json_start = chal_resp.find('{').unwrap();
    let chal_json: serde_json::Value = serde_json::from_str(&chal_resp[chal_json_start..]).unwrap();
    let challenge_nonce = chal_json["data"]["challenge"].as_str().unwrap();

    // 3. Sign challenge locally using device's Ed25519 private key
    let now = crypto::now_iso();
    let canonical = crypto::build_canonical_device_auth_payload(
        "macct_http_test",
        "dev_http_test",
        "user_owner",
        challenge_nonce,
        &now,
    ).unwrap();
    let signature = signing_key.sign(canonical.as_bytes());
    let sig_hex = hex::encode(signature.to_bytes());

    // 4. Verify challenge response requires both Ed25519 device proof AND enrolled human password
    // 4a. Verify device proof alone without password is rejected with 401 Unauthorized
    let missing_pwd_payload = serde_json::json!({
        "merchantAccountId": "macct_http_test",
        "deviceId": "dev_http_test",
        "challenge": challenge_nonce,
        "timestamp": now,
        "signature": sig_hex,
        "userId": "user_owner"
    });
    let missing_pwd_body = missing_pwd_payload.to_string();
    let missing_pwd_req = format!(
        "POST /api/v1/auth/verify-challenge HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        missing_pwd_body.len(),
        missing_pwd_body
    );
    let missing_pwd_resp = send_raw_http(port, &missing_pwd_req);
    assert!(missing_pwd_resp.starts_with("HTTP/1.1 401 Unauthorized"), "Device proof alone without password must return 401: {}", missing_pwd_resp);
    assert!(missing_pwd_resp.contains("Missing human user credential"));

    // 4b. Verify challenge response with both device signature and valid password succeeds with 200 OK
    let verify_payload = serde_json::json!({
        "merchantAccountId": "macct_http_test",
        "deviceId": "dev_http_test",
        "challenge": challenge_nonce,
        "timestamp": now,
        "signature": sig_hex,
        "userId": "user_owner",
        "password": "TestOwnerPassword123!"
    });
    let verify_body_str = verify_payload.to_string();
    let verify_req = format!(
        "POST /api/v1/auth/verify-challenge HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        verify_body_str.len(),
        verify_body_str
    );
    let verify_resp = send_raw_http(port, &verify_req);
    assert!(verify_resp.starts_with("HTTP/1.1 200 OK"), "Verify challenge must succeed: {}", verify_resp);
    let verify_json_start = verify_resp.find('{').unwrap();
    let verify_json: serde_json::Value = serde_json::from_str(&verify_resp[verify_json_start..]).unwrap();
    let token = verify_json["data"]["token"].as_str().unwrap();
    assert!(token.starts_with("tok_cloud_"));

    // 5. Access protected endpoint GET /api/v1/me with bearer token
    let me_req = format!(
        "GET /api/v1/me HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nConnection: close\r\n\r\n",
        token
    );
    let me_resp = send_raw_http(port, &me_req);
    assert!(me_resp.starts_with("HTTP/1.1 200 OK"));
    assert!(me_resp.contains("macct_http_test"));
    assert!(me_resp.contains("user_owner"));

    // 6. Logout session via POST /api/v1/auth/logout
    let logout_req = format!(
        "POST /api/v1/auth/logout HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        token
    );
    let logout_resp = send_raw_http(port, &logout_req);
    assert!(logout_resp.starts_with("HTTP/1.1 200 OK"));

    // 7. Accessing GET /api/v1/me after logout must be rejected with 401
    let revoked_resp = send_raw_http(port, &me_req);
    assert!(revoked_resp.starts_with("HTTP/1.1 401 Unauthorized"));

    server.stop();
}

#[test]
fn test_platform_admin_merchant_token_separation_over_http() {
    let (server, port, db) = spawn_test_server();
    let service = CloudService::new();

    // Create session
    let token = db.with_connection(|conn| {
        service.create_merchant_account(conn, "macct_sep_test", Some("Sep Store"), CloudMerchantAccountStatus::Active).unwrap();
        service.create_business(conn, "biz_sep_test", "macct_sep_test", "Sep Shop", CloudBusinessStatus::Active).unwrap();
        service.create_business_user(conn, "cbu_sep_test", "macct_sep_test", "biz_sep_test", "user_1", CloudUserRole::Owner, CloudBusinessUserStatus::Active).unwrap();
        service.create_device(conn, "dev_sep_test", "macct_sep_test", CloudDeviceType::Desktop, "Device 1", CloudDeviceStatus::Active).unwrap();

        let auth_res = service.create_test_session(conn, "macct_sep_test", "biz_sep_test", "cbu_sep_test", "dev_sep_test", CloudUserRole::Owner).unwrap();
        Ok(auth_res.token)
    }).unwrap();

    // Merchant token accessing admin endpoint /api/v1/admin/dashboard must be rejected with 403 Forbidden
    let admin_req = format!(
        "GET /api/v1/admin/dashboard HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nConnection: close\r\n\r\n",
        token
    );
    let resp = send_raw_http(port, &admin_req);
    assert!(resp.starts_with("HTTP/1.1 403 Forbidden"), "Merchant session must be rejected on admin route: {}", resp);
    assert!(resp.contains("Merchant sessions cannot access administrative endpoints"));

    server.stop();
}

#[test]
fn test_graceful_shutdown() {
    let (server, port, _) = spawn_test_server();
    assert!(server.is_running());

    server.stop();
    assert!(!server.is_running());

    // Give socket small moment to release
    std::thread::sleep(Duration::from_millis(100));

    // Subsequent connect attempt should fail or close
    let connect_res = TcpStream::connect_timeout(
        &format!("127.0.0.1:{}", port).parse().unwrap(),
        Duration::from_millis(200),
    );
    assert!(connect_res.is_err(), "Server must no longer accept connections after shutdown");
}
