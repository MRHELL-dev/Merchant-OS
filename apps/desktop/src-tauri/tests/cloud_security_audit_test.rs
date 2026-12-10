use desktop_lib::cloud::config::{CloudConfig, Environment};
use desktop_lib::cloud::db::CloudDatabaseManager;
use desktop_lib::cloud::models::*;
use desktop_lib::cloud::server::{
    redact_sensitive_query_params, sanitize_for_log, CloudHttpServer,
};
use desktop_lib::cloud::service::CloudService;
use desktop_lib::control_center::models::{PlatformAdminLoginInput, PlatformAdminRole};
use desktop_lib::control_center::service::ControlCenterService;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

// ================================================================================================
// TEST FIXTURES & HELPERS
// ================================================================================================

fn find_available_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("Bind ephemeral port");
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    port
}

fn spawn_test_server(custom_config: Option<CloudConfig>) -> (Arc<CloudHttpServer>, u16, Arc<CloudDatabaseManager>) {
    let port = find_available_port();
    let env = custom_config.as_ref().map(|c| c.environment).unwrap_or(Environment::Test);
    let mut config = custom_config.unwrap_or_default();
    config.port = port;
    config.environment = env;
    if env != Environment::Production {
        config.database_path = ":memory:".to_string();
    }

    let db = Arc::new(CloudDatabaseManager::open_in_memory().expect("Open in-memory test DB"));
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

fn send_raw_http(port: u16, raw_request: &str) -> String {
    let mut stream = TcpStream::connect(format!("127.0.0.1:{}", port)).expect("Connect to test server");
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    stream.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
    stream.write_all(raw_request.as_bytes()).expect("Write raw request");
    stream.flush().unwrap();

    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    response
}

fn seed_merchant(
    db: &CloudDatabaseManager,
    prefix: &str,
) -> (CloudMerchantAccount, CloudBusiness, CloudBusinessUser, CloudBusinessUser, CloudDevice, String) {
    let mut res = None;
    db.with_connection(|conn| {
        let service = CloudService::new();
        let acct = service.create_merchant_account(conn, &format!("acct_{}", prefix), Some(&format!("Store {}", prefix)), CloudMerchantAccountStatus::Active).unwrap();
        let biz = service.create_business(conn, &format!("biz_{}", prefix), &acct.id, &format!("Business {}", prefix), CloudBusinessStatus::Active).unwrap();
        let owner = service.create_business_user(conn, &format!("bu_owner_{}", prefix), &acct.id, &biz.id, &format!("usr_owner_{}", prefix), CloudUserRole::Owner, CloudBusinessUserStatus::Active).unwrap();
        let emp = service.create_business_user(conn, &format!("bu_emp_{}", prefix), &acct.id, &biz.id, &format!("usr_emp_{}", prefix), CloudUserRole::Employee, CloudBusinessUserStatus::Active).unwrap();
        let dev = service.create_device(conn, &format!("dev_{}", prefix), &acct.id, CloudDeviceType::Desktop, &format!("POS {}", prefix), CloudDeviceStatus::Active).unwrap();

        let session = service.create_test_session(conn, &acct.id, &biz.id, &owner.id, &dev.id, CloudUserRole::Owner).unwrap();

        res = Some((acct, biz, owner, emp, dev, session.token));
        Ok(())
    }).unwrap();

    res.unwrap()
}

// ================================================================================================
// 1. HTTP SERVER PARSING & FRAMING TESTS
// ================================================================================================

#[test]
fn test_http_malformed_request_line_rejected() {
    let (server, port, _) = spawn_test_server(None);

    let resp = send_raw_http(port, "GARBAGE_NO_METHOD_OR_PATH\r\n\r\n");
    assert!(resp.starts_with("HTTP/1.1 400 Bad Request"), "Must return 400 Bad Request: {}", resp);
    assert!(resp.contains("BAD_REQUEST"));

    server.stop();
}

#[test]
fn test_http_control_char_in_path_rejected() {
    let (server, port, _) = spawn_test_server(None);

    let resp = send_raw_http(port, "GET /api/v1/health\0illegal HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(resp.starts_with("HTTP/1.1 400 Bad Request"), "Null byte in path must be rejected: {}", resp);

    server.stop();
}

#[test]
fn test_http_whitespace_before_colon_in_header_rejected() {
    let (server, port, _) = spawn_test_server(None);

    // RFC 7230 §3.2.4: No whitespace allowed between header field-name and colon
    let resp = send_raw_http(port, "GET /health/live HTTP/1.1\r\nHost : localhost\r\n\r\n");
    assert!(resp.starts_with("HTTP/1.1 400 Bad Request"), "Header with space before colon must return 400: {}", resp);
    assert!(resp.contains("Whitespace before colon in header name is forbidden"));

    server.stop();
}

#[test]
fn test_http_control_char_in_header_rejected() {
    let (server, port, _) = spawn_test_server(None);

    let resp = send_raw_http(port, "GET /health/live HTTP/1.1\r\nHost: localhost\r\nX-Bad: test\x07val\r\n\r\n");
    assert!(resp.starts_with("HTTP/1.1 400 Bad Request"), "Header with control char must return 400: {}", resp);
    assert!(resp.contains("Illegal control characters"));

    server.stop();
}

#[test]
fn test_http_invalid_non_digit_content_length_rejected() {
    let (server, port, _) = spawn_test_server(None);

    let resp = send_raw_http(port, "POST /api/v1/auth/session HTTP/1.1\r\nHost: localhost\r\nContent-Length: not-a-number\r\n\r\n");
    assert!(resp.starts_with("HTTP/1.1 400 Bad Request"), "Non-digit Content-Length must return 400: {}", resp);
    assert!(resp.contains("must be decimal digits"));

    server.stop();
}

#[test]
fn test_http_conflicting_multiple_content_lengths_rejected() {
    let (server, port, _) = spawn_test_server(None);

    // RFC 7230 §3.3.2: Multiple differing Content-Length headers must be rejected
    let resp = send_raw_http(port, "POST /api/v1/auth/session HTTP/1.1\r\nHost: localhost\r\nContent-Length: 20\r\nContent-Length: 40\r\n\r\n");
    assert!(resp.starts_with("HTTP/1.1 400 Bad Request"), "Conflicting Content-Length must return 400: {}", resp);
    assert!(resp.contains("Conflicting multiple Content-Length headers"));

    server.stop();
}

#[test]
fn test_http_smuggling_conflicting_transfer_encoding_and_content_length() {
    let (server, port, _) = spawn_test_server(None);

    // RFC 7230 §3.3.3: Request smuggling prevention - reject conflicting CL and TE
    let resp = send_raw_http(
        port,
        "POST /api/v1/auth/session HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\nContent-Length: 10\r\n\r\n0\r\n\r\n",
    );
    assert!(resp.starts_with("HTTP/1.1 400 Bad Request"), "Conflicting CL and TE must return 400: {}", resp);
    assert!(resp.contains("Conflicting Transfer-Encoding and Content-Length headers"));

    server.stop();
}

#[test]
fn test_http_unsupported_transfer_encoding_rejected() {
    let (server, port, _) = spawn_test_server(None);

    let resp = send_raw_http(port, "POST /api/v1/auth/session HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n");
    assert!(resp.starts_with("HTTP/1.1 501 Not Implemented"), "Chunked TE must return 501: {}", resp);
    assert!(resp.contains("Transfer-Encoding is not supported"));

    server.stop();
}

#[test]
fn test_http_request_body_slicing_ignores_pipelined_trailing_bytes() {
    let (server, port, _) = spawn_test_server(None);

    let json_body = r#"{"test":"valid"}"#;
    let extra_pipelined_bytes = "EXTRA_PIPELINED_DATA_THAT_SHOULD_BE_IGNORED";
    let raw = format!(
        "POST /api/v1/echo HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\nContent-Type: application/json\r\n\r\n{}{}",
        json_body.len(),
        json_body,
        extra_pipelined_bytes
    );

    let resp = send_raw_http(port, &raw);
    // The endpoint returns 404 because /api/v1/echo is unknown, but notice it DOES NOT fail with malformed JSON 400!
    assert!(resp.contains("404 Not Found") || resp.contains("NOT_FOUND"), "Body was correctly sliced to content length: {}", resp);

    server.stop();
}

#[test]
fn test_http_client_early_disconnect_does_not_crash_server() {
    let (server, port, _) = spawn_test_server(None);

    // Open connection, send partial header line, and immediately close
    {
        let mut stream = TcpStream::connect(format!("127.0.0.1:{}", port)).expect("Connect stream");
        let _ = stream.write_all(b"GET /health/li");
        let _ = stream.flush();
        // Socket closed on drop
    }

    // Verify server is still alive and responsive to subsequent requests
    let health_resp = send_raw_http(port, "GET /health/live HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(health_resp.contains("200 OK"), "Server must remain functional after client disconnect");

    server.stop();
}

#[test]
fn test_http_concurrent_requests_handled_safely() {
    let (server, port, _) = spawn_test_server(None);

    let mut handles = Vec::new();
    for i in 0..10 {
        handles.push(std::thread::spawn(move || {
            let req = format!("GET /health/live HTTP/1.1\r\nHost: localhost\r\nX-Request-ID: thread_{}\r\n\r\n", i);
            let resp = send_raw_http(port, &req);
            assert!(resp.contains("200 OK"), "Concurrent request {} failed: {}", i, resp);
        }));
    }

    for h in handles {
        h.join().unwrap();
    }

    server.stop();
}

// ================================================================================================
// 2. CRLF INJECTION & HTTP RESPONSE SPLITTING DEFENSE
// ================================================================================================

#[test]
fn test_http_response_splitting_crlf_injection_neutralized() {
    let (server, port, _) = spawn_test_server(None);

    // 1. Attacker attempts to send invalid request ID with illegal characters
    let malicious_req = "GET /health/live HTTP/1.1\r\nHost: localhost\r\nX-Request-ID: attack;injected_header=evil\r\n\r\n";
    let resp = send_raw_http(port, malicious_req);

    // In our implementation, sanitize_request_id strictly enforces [a-zA-Z0-9_-].
    // If invalid, it discards and generates a safe req_<ms>_<seq> ID.
    assert!(!resp.contains("injected_header=evil"), "Malicious injected content must NOT appear in response headers");
    assert!(resp.contains("X-Request-ID: req_"), "Must fall back to safe generated correlation ID: {}", resp);

    // 2. Legitimate request ID is safely preserved
    let legit_req = "GET /health/live HTTP/1.1\r\nHost: localhost\r\nX-Request-ID: legit-id_456\r\n\r\n";
    let legit_resp = send_raw_http(port, legit_req);
    assert!(legit_resp.contains("X-Request-ID: legit-id_456"), "Legitimate correlation ID must be preserved: {}", legit_resp);

    server.stop();
}

#[test]
fn test_http_excessively_long_request_id_replaced() {
    let (server, port, _) = spawn_test_server(None);

    let huge_id = "A".repeat(500);
    let req = format!("GET /health/live HTTP/1.1\r\nHost: localhost\r\nX-Request-ID: {}\r\n\r\n", huge_id);
    let resp = send_raw_http(port, &req);

    assert!(!resp.contains(&huge_id), "Excessively long request ID must be replaced");
    assert!(resp.contains("X-Request-ID: req_"), "Must fall back to generated ID");

    server.stop();
}

// ================================================================================================
// 3. LOG INJECTION & SECRET REDACTION TESTS
// ================================================================================================

#[test]
fn test_sensitive_query_parameters_strictly_redacted() {
    let path = "/api/v1/test?token=SECRET_TOKEN_12345&password=SUPER_SECRET_PASS&auth=BEARER_SECRET&user=john_doe";
    let redacted = redact_sensitive_query_params(path);

    assert!(!redacted.contains("SECRET_TOKEN_12345"));
    assert!(!redacted.contains("SUPER_SECRET_PASS"));
    assert!(!redacted.contains("BEARER_SECRET"));
    assert!(redacted.contains("token=[REDACTED]"));
    assert!(redacted.contains("password=[REDACTED]"));
    assert!(redacted.contains("auth=[REDACTED]"));
    assert!(redacted.contains("user=john_doe"));
}

#[test]
fn test_log_injection_newlines_stripped() {
    let forged = "127.0.0.1\r\n[CloudServer] Fake Injected Log Line\nAnother Line";
    let sanitized = sanitize_for_log(forged);

    assert!(!sanitized.contains('\r'));
    assert!(!sanitized.contains('\n'));
    assert_eq!(sanitized, "127.0.0.1__[CloudServer] Fake Injected Log Line_Another Line");
}

// ================================================================================================
// 4. AUTHENTICATION & AUTHORIZATION OVER REAL HTTP
// ================================================================================================

#[test]
fn test_http_missing_auth_returns_401() {
    let (server, port, _) = spawn_test_server(None);

    let resp = send_raw_http(port, "GET /api/v1/me HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(resp.contains("401 Unauthorized"), "Missing auth must return 401: {}", resp);
    assert!(resp.contains("UNAUTHORIZED"));

    server.stop();
}

#[test]
fn test_http_random_invalid_token_returns_401() {
    let (server, port, _) = spawn_test_server(None);

    let resp = send_raw_http(port, "GET /api/v1/me HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer totally_bogus_token_12345\r\n\r\n");
    assert!(resp.contains("401 Unauthorized"), "Invalid token must return 401: {}", resp);

    server.stop();
}

#[test]
fn test_http_employee_cannot_list_users_returns_403() {
    let (server, port, db) = spawn_test_server(None);
    let (acct, biz, _, emp, dev, _) = seed_merchant(&db, "emp_auth");

    // Authenticate employee
    let mut emp_token = String::new();
    db.with_connection(|conn| {
        let service = CloudService::new();
        let session = service.create_test_session(conn, &acct.id, &biz.id, &emp.id, &dev.id, CloudUserRole::Employee).unwrap();
        emp_token = session.token;
        Ok(())
    }).unwrap();

    let req = format!(
        "GET /api/v1/account/users HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\n\r\n",
        emp_token
    );
    let resp = send_raw_http(port, &req);
    assert!(resp.contains("403 Forbidden"), "Employee listing users must return 403 Forbidden: {}", resp);
    assert!(resp.contains("FORBIDDEN"));

    server.stop();
}

#[test]
fn test_http_merchant_cannot_access_platform_admin_returns_403() {
    let (server, port, db) = spawn_test_server(None);
    let (_, _, _, _, _, token) = seed_merchant(&db, "merch_admin");

    let req = format!(
        "GET /api/v1/admin/dashboard HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\n\r\n",
        token
    );
    let resp = send_raw_http(port, &req);
    assert!(resp.contains("403 Forbidden"), "Merchant token accessing admin must return 403: {}", resp);
    assert!(resp.contains("Merchant sessions cannot access administrative endpoints"));

    server.stop();
}

#[test]
fn test_http_platform_admin_cannot_access_merchant_routes_returns_403() {
    use desktop_lib::control_center::models::TotpLoginInput;
    use desktop_lib::control_center::totp::{
        base32_decode, compute_totp_code_at_timestep, now_epoch_secs,
    };

    let (server, port, db) = spawn_test_server(None);

    // Create platform admin, confirm initial TOTP MFA, and complete 2-stage MFA login
    let mut admin_token = String::new();
    let mut preauth_token = String::new();
    db.with_connection(|conn| {
        let service = ControlCenterService::new();
        let admin = service.create_platform_admin(
            conn,
            "padmin_super_1",
            "superadmin",
            "SecureAdminPassword123!",
            "Super Administrator",
            PlatformAdminRole::PlatformAdmin,
        ).unwrap();
        let enroll = service.enroll_totp(conn, &admin.id, "Merchant OS").unwrap();
        let secret_bytes = base32_decode(&enroll.secret).unwrap();
        let step = now_epoch_secs() / 30;
        let confirm_code = compute_totp_code_at_timestep(&secret_bytes, step - 1, 6).unwrap();
        service.verify_and_confirm_totp(conn, &admin.id, &confirm_code, None).unwrap();

        let preauth = service.login(conn, PlatformAdminLoginInput {
            username: admin.username.clone(),
            password: "SecureAdminPassword123!".to_string(),
        }, None).unwrap();
        preauth_token = preauth.preauth_token.clone();

        let login_code = compute_totp_code_at_timestep(&secret_bytes, step, 6).unwrap();
        let login = service.totp_login(conn, TotpLoginInput {
            username: None,
            password: None,
            preauth_token: Some(preauth.preauth_token),
            code: login_code,
        }, None).unwrap();
        admin_token = login.token;
        Ok(())
    }).unwrap();

    let req = format!(
        "GET /api/v1/me HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\n\r\n",
        admin_token
    );
    let resp = send_raw_http(port, &req);
    assert!(resp.contains("403 Forbidden"), "Admin token on merchant endpoint must return 403: {}", resp);
    assert!(resp.contains("Platform admin sessions cannot access merchant shop endpoints"));

    // Pre-authentication token must also be rejected on merchant endpoints
    let preauth_req = format!(
        "GET /api/v1/me HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\n\r\n",
        preauth_token
    );
    let preauth_resp = send_raw_http(port, &preauth_req);
    assert!(preauth_resp.contains("403 Forbidden"), "Pre-auth token on merchant endpoint must return 403: {}", preauth_resp);

    server.stop();
}

#[test]
fn test_http_suspended_merchant_account_denies_sync() {
    let (server, port, db) = spawn_test_server(None);
    let (acct, _, _, _, _, token) = seed_merchant(&db, "susp_sync");

    // Suspend the merchant account
    db.with_connection(|conn| {
        conn.execute("UPDATE cloud_merchant_accounts SET status = 'SUSPENDED' WHERE id = ?1", rusqlite::params![acct.id]).unwrap();
        Ok(())
    }).unwrap();

    let req = format!(
        "GET /api/v1/sync/status HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\n\r\n",
        token
    );
    let resp = send_raw_http(port, &req);
    assert!(resp.contains("403 Forbidden") || resp.contains("ACCOUNT_INACTIVE"), "Suspended account must return 403: {}", resp);

    server.stop();
}

#[test]
fn test_http_expired_subscription_blocks_sync() {
    let (server, port, db) = spawn_test_server(None);
    let (acct, _, _, _, _, token) = seed_merchant(&db, "exp_sub");

    // Insert an expired subscription
    db.with_connection(|conn| {
        conn.execute(
            "INSERT INTO cloud_subscriptions (id, merchant_account_id, plan_code, status, started_at, expires_at, created_at, updated_at)
             VALUES (?1, ?2, 'PRO', 'EXPIRED', '2025-01-01T00:00:00Z', '2025-02-01T00:00:00Z', '2025-01-01T00:00:00Z', '2025-02-01T00:00:00Z')",
            rusqlite::params![format!("sub_{}", acct.id), acct.id],
        ).unwrap();
        Ok(())
    }).unwrap();

    let req = format!(
        "GET /api/v1/sync/pull?cursor=0 HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\n\r\n",
        token
    );
    let resp = send_raw_http(port, &req);
    assert!(resp.contains("403 Forbidden"), "Expired subscription must block sync pull: {}", resp);
    assert!(resp.contains("subscription has expired") || resp.contains("FORBIDDEN"));

    server.stop();
}

// ================================================================================================
// 5. MERCHANT ACCOUNT ISOLATION OVER REAL HTTP
// ================================================================================================

#[test]
fn test_http_merchant_account_isolation_data_access() {
    let (server, port, db) = spawn_test_server(None);
    let (_acct_a, _, _, _, _, token_a) = seed_merchant(&db, "alpha");
    let (_acct_b, _, _, _, _, token_b) = seed_merchant(&db, "beta");

    // Account A fetches its businesses
    let req_a = format!("GET /api/v1/account/businesses HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\n\r\n", token_a);
    let resp_a = send_raw_http(port, &req_a);
    assert!(resp_a.contains(&format!("biz_{}", "alpha")));
    assert!(!resp_a.contains(&format!("biz_{}", "beta")), "Account A must NOT see Account B's business");

    // Account B fetches its businesses
    let req_b = format!("GET /api/v1/account/businesses HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\n\r\n", token_b);
    let resp_b = send_raw_http(port, &req_b);
    assert!(resp_b.contains(&format!("biz_{}", "beta")));
    assert!(!resp_b.contains(&format!("biz_{}", "alpha")), "Account B must NOT see Account A's business");

    server.stop();
}

#[test]
fn test_http_cross_account_sync_push_rejected() {
    let (server, port, db) = spawn_test_server(None);
    let (_acct_a, biz_a, _, _, dev_a, token_a) = seed_merchant(&db, "cross_a");
    let (acct_b, _, _, _, _, _) = seed_merchant(&db, "cross_b");

    // Device A attempts to push an event claiming to be for Account B
    let push_body = serde_json::json!({
        "deviceId": dev_a.id,
        "events": [
            {
                "eventId": "evt_cross_1",
                "merchantAccountId": acct_b.id, // Foreign account!
                "businessId": biz_a.id,
                "deviceId": dev_a.id,
                "originDeviceId": dev_a.id,
                "entityType": "CUSTOMER",
                "entityId": "cust_1",
                "operation": "CREATE",
                "payload": "{}",
                "schemaVersion": 1,
                "createdAt": "2026-10-10T12:00:00Z"
            }
        ]
    }).to_string();

    let req = format!(
        "POST /api/v1/sync/push HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        token_a, push_body.len(), push_body
    );

    let resp = send_raw_http(port, &req);
    assert!(resp.contains("CROSS_ACCOUNT_FORBIDDEN"), "Cross account push must be rejected: {}", resp);

    server.stop();
}

// ================================================================================================
// 6. CORS & REVERSE PROXY TESTS
// ================================================================================================

#[test]
fn test_http_cors_unlisted_origin_in_dev_test_rejected() {
    let mut config = CloudConfig::default();
    config.allowed_origins = vec!["http://localhost:5173".to_string()];
    let (server, port, _) = spawn_test_server(Some(config));

    // Request with unapproved origin
    let req = "GET /health/live HTTP/1.1\r\nHost: localhost\r\nOrigin: http://evil-site.com\r\n\r\n";
    let resp = send_raw_http(port, req);

    assert!(!resp.contains("Access-Control-Allow-Origin: http://evil-site.com"), "Unlisted origin must NOT receive allow-origin header");

    server.stop();
}

#[test]
fn test_http_trusted_proxy_forwarded_for_resolution() {
    let mut config = CloudConfig::default();
    config.trusted_proxies = vec!["127.0.0.1".to_string()]; // 127.0.0.1 is trusted proxy
    let (server, port, _) = spawn_test_server(Some(config));

    let req = "GET /health/live HTTP/1.1\r\nHost: localhost\r\nX-Forwarded-For: 203.0.113.195\r\n\r\n";
    let resp = send_raw_http(port, req);
    assert!(resp.contains("200 OK"));

    server.stop();
}

#[test]
fn test_http_untrusted_peer_ignores_forwarded_for() {
    let mut config = CloudConfig::default();
    config.trusted_proxies = vec!["10.0.0.1".to_string()]; // 127.0.0.1 is NOT in trusted proxies
    let (server, port, _) = spawn_test_server(Some(config));

    let req = "GET /health/live HTTP/1.1\r\nHost: localhost\r\nX-Forwarded-For: 198.51.100.1\r\n\r\n";
    let resp = send_raw_http(port, req);
    assert!(resp.contains("200 OK"));

    server.stop();
}

// ================================================================================================
// 7. PRODUCTION CONFIGURATION FAIL-CLOSED VALIDATION
// ================================================================================================

#[test]
fn test_production_fail_closed_weak_secrets() {
    let mut config = CloudConfig::default();
    config.environment = Environment::Production;
    config.database_path = "/data/prod.db".to_string();
    config.allowed_origins = vec!["https://app.example.com".to_string()];
    config.webauthn_rp_id = "example.com".to_string();
    config.webauthn_allowed_origins = vec!["https://app.example.com".to_string()];
    config.totp_encryption_key = Some(
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string(),
    );

    // Weak secret 1: placeholder
    config.server_secret = "dev_insecure_random_key_that_is_32_characters_long".to_string();
    assert!(config.validate().is_err());

    // Weak secret 2: password
    config.server_secret = "my_super_secure_admin_password_12345678".to_string();
    assert!(config.validate().is_err());

    // Weak secret 3: default
    config.server_secret = "this_is_the_default_secret_string_32chars".to_string();
    assert!(config.validate().is_err());

    // Valid synthetic secret
    config.server_secret = "e4d909c290d0fb1ca068ffaddf22cbd0a60ffc3e60c8e70685764d2849e7a834".to_string();
    assert!(config.validate().is_ok());
}

#[test]
fn test_production_fail_closed_desktop_db_path() {
    let mut config = CloudConfig::default();
    config.environment = Environment::Production;
    config.server_secret = "e4d909c290d0fb1ca068ffaddf22cbd0a60ffc3e60c8e70685764d2849e7a834".to_string();
    config.allowed_origins = vec!["https://app.example.com".to_string()];

    config.database_path = "C:\\Users\\merchant\\AppData\\Roaming\\merchant_os.db".to_string();
    let err = config.validate().unwrap_err();
    assert_eq!(err.field, "database_path");

    config.database_path = "../data/dev_merchant_os.db".to_string();
    let err2 = config.validate().unwrap_err();
    assert_eq!(err2.field, "database_path");
}

#[test]
fn test_production_fail_closed_wildcard_cors() {
    let mut config = CloudConfig::default();
    config.environment = Environment::Production;
    config.database_path = "/data/prod.db".to_string();
    config.server_secret = "e4d909c290d0fb1ca068ffaddf22cbd0a60ffc3e60c8e70685764d2849e7a834".to_string();
    config.allowed_origins = vec!["*".to_string()];

    let err = config.validate().unwrap_err();
    assert_eq!(err.field, "allowed_origins");
    assert!(err.message.contains("Wildcard CORS"));
}

#[test]
fn test_production_fail_closed_insecure_http_origin() {
    let mut config = CloudConfig::default();
    config.environment = Environment::Production;
    config.database_path = "/data/prod.db".to_string();
    config.server_secret = "e4d909c290d0fb1ca068ffaddf22cbd0a60ffc3e60c8e70685764d2849e7a834".to_string();
    config.allowed_origins = vec!["http://insecure-domain.com".to_string()];

    let err = config.validate().unwrap_err();
    assert_eq!(err.field, "allowed_origins");
    assert!(err.message.contains("must use secure HTTPS"));
}

// ================================================================================================
// 8. HEALTH & READINESS ENDPOINTS OVER HTTP
// ================================================================================================

#[test]
fn test_http_health_live_endpoint() {
    let (server, port, _) = spawn_test_server(None);

    let resp = send_raw_http(port, "GET /health/live HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(resp.contains("200 OK"));
    assert!(resp.contains(r#""status":"LIVE""#));

    server.stop();
}

#[test]
fn test_http_health_ready_healthy() {
    let (server, port, _) = spawn_test_server(None);

    let resp = send_raw_http(port, "GET /health/ready HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(resp.contains("200 OK"));
    assert!(resp.contains(r#""status":"READY""#));
    assert!(resp.contains(r#""database":"CONNECTED""#));

    server.stop();
}

#[test]
fn test_http_health_api_v1_version() {
    let (server, port, _) = spawn_test_server(None);

    let resp = send_raw_http(port, "GET /api/v1/health HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(resp.contains("200 OK"));
    assert!(resp.contains(r#""service":"merchant-os-cloud""#));
    assert!(resp.contains(r#""version":"0.1.0""#));
    assert!(!resp.contains("database_path"));
    assert!(!resp.contains("secret"));

    server.stop();
}

// ================================================================================================
// 9. TASK C2.1.1 — REAL HTTP ADMIN SESSION & TOKEN CONFIDENTIALITY TESTS
// ================================================================================================

fn split_http_response(raw: &str) -> (&str, Vec<&str>, &str) {
    let (head, body) = raw
        .split_once("\r\n\r\n")
        .expect("HTTP response must contain CRLF CRLF header/body boundary");
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let headers: Vec<&str> = lines.collect();
    (status_line, headers, body)
}

fn find_header_values<'a>(headers: &[&'a str], name: &str) -> Vec<&'a str> {
    let prefix = format!("{}:", name.to_ascii_lowercase());
    headers
        .iter()
        .filter_map(|line| {
            let lower = line.to_ascii_lowercase();
            if lower.starts_with(&prefix) {
                Some(line[prefix.len()..].trim())
            } else {
                None
            }
        })
        .collect()
}

fn seed_platform_admin_for_http(db: &CloudDatabaseManager) {
    db.with_connection(|conn| {
        let service = ControlCenterService::new();
        service
            .create_platform_admin(
                conn,
                "padmin_http_1",
                "superadmin",
                "SecureAdminPassword123!",
                "HTTP Platform Administrator",
                PlatformAdminRole::PlatformAdmin,
            )
            .expect("Seed platform admin");
        Ok(())
    })
    .unwrap();
}

fn seed_platform_admin_with_totp_for_http(db: &CloudDatabaseManager) -> String {
    use desktop_lib::control_center::totp::{
        base32_decode, compute_totp_code_at_timestep, now_epoch_secs,
    };

    let mut secret_base32 = String::new();
    db.with_connection(|conn| {
        let service = ControlCenterService::new();
        service
            .create_platform_admin(
                conn,
                "padmin_http_1",
                "superadmin",
                "SecureAdminPassword123!",
                "HTTP Platform Administrator",
                PlatformAdminRole::PlatformAdmin,
            )
            .expect("Seed platform admin");
        let enroll = service
            .enroll_totp(conn, "padmin_http_1", "Merchant OS")
            .expect("Enroll TOTP");
        let secret_bytes = base32_decode(&enroll.secret).unwrap();
        let step = now_epoch_secs() / 30;
        let confirm_code = compute_totp_code_at_timestep(&secret_bytes, step - 1, 6).unwrap();
        service
            .verify_and_confirm_totp(conn, "padmin_http_1", &confirm_code, None)
            .expect("Confirm TOTP");
        secret_base32 = enroll.secret;
        Ok(())
    })
    .unwrap();
    secret_base32
}

#[test]
fn test_http_c2_1_1_admin_login_cookie_delivery_and_json_confidentiality() {
    use desktop_lib::control_center::totp::{
        base32_decode, compute_totp_code_at_timestep, now_epoch_secs,
    };

    let mut config = CloudConfig::default();
    config.allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    config.webauthn_rp_id = "merchantos.local".to_string();
    config.webauthn_allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    let (server, port, db) = spawn_test_server(Some(config));
    let totp_secret = seed_platform_admin_with_totp_for_http(&db);

    // 1. Stage A Password login over real TCP HTTP MUST NOT issue session or cookie
    let login_body = serde_json::json!({
        "username": "superadmin",
        "password": "SecureAdminPassword123!",
    })
    .to_string();
    let login_req = format!(
        "POST /api/v1/admin/auth/login HTTP/1.1\r\nHost: localhost\r\nOrigin: https://admin.merchantos.local\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        login_body.len(),
        login_body
    );
    let raw_login_resp = send_raw_http(port, &login_req);
    let (status_line, preauth_headers, preauth_json) = split_http_response(&raw_login_resp);
    assert_eq!(status_line, "HTTP/1.1 200 OK");
    assert!(
        find_header_values(&preauth_headers, "set-cookie").is_empty(),
        "Stage A password login MUST NOT emit Set-Cookie"
    );
    assert!(!preauth_json.contains("tok_admin_"));
    let parsed_preauth: serde_json::Value = serde_json::from_str(preauth_json).unwrap();
    assert_eq!(parsed_preauth["data"]["authStatus"], "MFA_REQUIRED");
    let preauth_token = parsed_preauth["data"]["preauthToken"]
        .as_str()
        .expect("preauthToken must be present")
        .to_string();
    assert!(preauth_token.starts_with("tok_preauth_"));

    // Pre-auth token must be rejected by protected endpoints
    let preauth_abuse_resp = send_raw_http(
        port,
        &format!(
            "GET /api/v1/admin/auth/session HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\n\r\n",
            preauth_token
        ),
    );
    let (abuse_status, _, _) = split_http_response(&preauth_abuse_resp);
    assert_eq!(abuse_status, "HTTP/1.1 403 Forbidden");

    // 2. Stage B TOTP verification over real TCP HTTP issues genuine HttpOnly __Host- cookie
    let secret_bytes = base32_decode(&totp_secret).unwrap();
    let totp_code = compute_totp_code_at_timestep(&secret_bytes, now_epoch_secs() / 30, 6).unwrap();
    let mfa_body = serde_json::json!({
        "preauthToken": preauth_token,
        "code": totp_code,
    })
    .to_string();
    let mfa_req = format!(
        "POST /api/v1/admin/auth/totp/login HTTP/1.1\r\nHost: localhost\r\nOrigin: https://admin.merchantos.local\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        mfa_body.len(),
        mfa_body
    );
    let raw_mfa_resp = send_raw_http(port, &mfa_req);
    let (mfa_status, headers, json_body) = split_http_response(&raw_mfa_resp);
    assert_eq!(mfa_status, "HTTP/1.1 200 OK");

    let set_cookies = find_header_values(&headers, "set-cookie");
    assert_eq!(set_cookies.len(), 1, "MFA completion must emit exactly one HTTP Set-Cookie header");
    let cookie_header = set_cookies[0];
    assert!(cookie_header.starts_with("__Host-cc_admin_session=tok_admin_"));
    assert!(cookie_header.contains("; Path=/"));
    assert!(cookie_header.contains("; Max-Age=43200"));
    assert!(cookie_header.contains("; HttpOnly"));
    assert!(cookie_header.contains("; Secure"));
    assert!(cookie_header.contains("; SameSite=Strict"));
    assert!(!cookie_header.contains("Domain="));

    let session_token = desktop_lib::control_center::csrf::parse_session_cookie(cookie_header)
        .expect("Set-Cookie header must contain parseable admin session token");
    let session_token_hash = desktop_lib::cloud::crypto::hash_cloud_token(&session_token);

    // 3. Verify HTTP JSON body exposes ZERO raw tokens, Set-Cookie strings, or token hashes
    assert!(!json_body.contains("\"token\""));
    assert!(!json_body.contains("tok_admin_"));
    assert!(!json_body.contains(&session_token));
    assert!(!json_body.contains("setCookie"));
    assert!(!json_body.contains("set_cookie"));
    assert!(!json_body.contains("__Host-cc_admin_session"));
    assert!(!json_body.contains("sessionTokenHash"));
    assert!(!json_body.contains("session_token_hash"));
    assert!(!json_body.contains(&session_token_hash));
    assert!(!json_body.contains("passwordHash"));
    assert!(!json_body.contains("SecureAdminPassword123!"));

    let parsed_login: serde_json::Value = serde_json::from_str(json_body).unwrap();
    assert_eq!(parsed_login["statusCode"], 200);
    assert_eq!(parsed_login["data"]["admin"]["username"], "superadmin");
    assert_eq!(parsed_login["data"]["session"]["status"], "ACTIVE");
    assert!(parsed_login["data"].get("token").is_none());
    assert!(parsed_login["data"]["session"].get("sessionTokenHash").is_none());

    // 4. Verify cookie-authenticated GET /api/v1/admin/auth/session & GET /api/v1/admin/me
    let session_req = format!(
        "GET /api/v1/admin/auth/session HTTP/1.1\r\nHost: localhost\r\nCookie: __Host-cc_admin_session={}\r\n\r\n",
        session_token
    );
    let raw_session_resp = send_raw_http(port, &session_req);
    let (sess_status, _, sess_body) = split_http_response(&raw_session_resp);
    assert_eq!(sess_status, "HTTP/1.1 200 OK");
    assert!(!sess_body.contains(&session_token));
    assert!(!sess_body.contains("tok_admin_"));
    assert!(!sess_body.contains("sessionTokenHash"));
    assert!(!sess_body.contains(&session_token_hash));
    assert!(!sess_body.contains("passwordHash"));
    let parsed_sess: serde_json::Value = serde_json::from_str(sess_body).unwrap();
    assert_eq!(parsed_sess["data"]["admin"]["username"], "superadmin");
    assert_eq!(parsed_sess["data"]["session"]["status"], "ACTIVE");
    assert!(parsed_sess["data"]["session"].get("sessionTokenHash").is_none());

    let me_req = format!(
        "GET /api/v1/admin/me HTTP/1.1\r\nHost: localhost\r\nCookie: __Host-cc_admin_session={}\r\n\r\n",
        session_token
    );
    let raw_me_resp = send_raw_http(port, &me_req);
    let (me_status, _, me_body) = split_http_response(&raw_me_resp);
    assert_eq!(me_status, "HTTP/1.1 200 OK");
    assert!(!me_body.contains(&session_token));
    assert!(!me_body.contains("sessionTokenHash"));
    assert!(!me_body.contains("passwordHash"));

    // 5. Verify cookie-authenticated POST /api/v1/admin/auth/logout with CSRF protection
    let logout_req = format!(
        "POST /api/v1/admin/auth/logout HTTP/1.1\r\nHost: localhost\r\nOrigin: https://admin.merchantos.local\r\nX-Requested-With: MerchantOS-Admin-Portal\r\nCookie: __Host-cc_admin_session={}\r\nContent-Length: 0\r\n\r\n",
        session_token
    );
    let raw_logout_resp = send_raw_http(port, &logout_req);
    let (logout_status, logout_headers, logout_body) = split_http_response(&raw_logout_resp);
    assert_eq!(logout_status, "HTTP/1.1 200 OK");
    let logout_cookies = find_header_values(&logout_headers, "set-cookie");
    assert_eq!(logout_cookies.len(), 1);
    assert!(logout_cookies[0].starts_with("__Host-cc_admin_session=;"));
    assert!(logout_cookies[0].contains("Max-Age=0"));
    assert!(!logout_body.contains("setCookie"));
    assert!(!logout_body.contains("__Host-cc_admin_session"));
    assert!(!logout_body.contains(&session_token));

    // 6. Verify revoked cookie is immediately rejected on subsequent session check
    let post_logout_resp = send_raw_http(port, &session_req);
    let (post_status, _, post_body) = split_http_response(&post_logout_resp);
    assert_eq!(post_status, "HTTP/1.1 401 Unauthorized");
    assert!(!post_body.contains(&session_token));
    assert!(!post_body.contains(&session_token_hash));

    server.stop();
}

#[test]
fn test_http_c2_1_1_admin_mfa_and_recovery_complete_cookie_only_over_http() {
    use desktop_lib::control_center::models::PlatformAdminPasskey;
    use desktop_lib::control_center::totp::{
        base32_decode, compute_totp_code_at_timestep, decrypt_totp_secret_at_rest, now_epoch_secs,
        resolve_totp_encryption_key,
    };
    use p256::ecdsa::signature::Signer as _;
    use sha2::{Digest, Sha256};

    let mut config = CloudConfig::default();
    config.allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    config.webauthn_rp_id = "merchantos.local".to_string();
    config.webauthn_allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    let (server, port, db) = spawn_test_server(Some(config));
    seed_platform_admin_for_http(&db);

    // Seed TOTP, WebAuthn ES256 passkey, and Recovery code directly in DB
    let signing_key = p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key_hex = hex::encode(signing_key.verifying_key().to_encoded_point(false).as_bytes());
    let recov_code = "MOS-RC-HTTP-C211-CONF-TEST";
    let mut totp_code = String::new();
    let mut enrolled_totp_secret = String::new();

    db.with_connection(|conn| {
        let admin_service = ControlCenterService::new();
        let enroll = admin_service
            .enroll_totp(conn, "padmin_http_1", "Merchant OS")
            .unwrap();
        enrolled_totp_secret = enroll.secret.clone();

        let stored_totp = admin_service
            .repo()
            .get_totp_by_admin_id(conn, "padmin_http_1")
            .unwrap()
            .unwrap();
        let master_key = resolve_totp_encryption_key().unwrap();
        let decrypted = decrypt_totp_secret_at_rest(&stored_totp.secret_encrypted, &master_key).unwrap();
        let step = now_epoch_secs() / 30;
        let secret_bytes = base32_decode(&decrypted).unwrap();
        let confirm_code = compute_totp_code_at_timestep(&secret_bytes, step - 1, 6).unwrap();
        admin_service
            .verify_and_confirm_totp(conn, "padmin_http_1", &confirm_code, None)
            .unwrap();
        totp_code = compute_totp_code_at_timestep(&secret_bytes, step, 6).unwrap();

        admin_service
            .repo()
            .create_passkey(
                conn,
                &PlatformAdminPasskey {
                    id: "passkey_http_1".to_string(),
                    admin_id: "padmin_http_1".to_string(),
                    credential_id: "cred_http_es256".to_string(),
                    public_key: pub_key_hex,
                    algorithm: "ES256".to_string(),
                    sign_count: 1,
                    device_name: "HTTP YubiKey".to_string(),
                    created_at: desktop_lib::cloud::crypto::now_iso(),
                    last_used_at: None,
                    is_revoked: false,
                    revoked_at: None,
                },
            )
            .unwrap();

        let recov_hash = desktop_lib::cloud::crypto::hash_recovery_code(recov_code);
        admin_service
            .repo()
            .insert_recovery_codes(conn, "padmin_http_1", &[recov_hash])
            .unwrap();
        Ok(())
    })
    .unwrap();

    // Helper: Stage A password login over HTTP -> preauthToken
    let issue_preauth = || -> String {
        let body = serde_json::json!({
            "username": "superadmin",
            "password": "SecureAdminPassword123!",
        })
        .to_string();
        let req = format!(
            "POST /api/v1/admin/auth/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let raw = send_raw_http(port, &req);
        let (st, hdrs, json_str) = split_http_response(&raw);
        assert_eq!(st, "HTTP/1.1 200 OK");
        assert!(find_header_values(&hdrs, "set-cookie").is_empty());
        let parsed: serde_json::Value = serde_json::from_str(json_str).unwrap();
        parsed["data"]["preauthToken"].as_str().unwrap().to_string()
    };

    // A. Stage A + TOTP Login over real HTTP
    let totp_preauth = issue_preauth();
    let totp_body = serde_json::json!({
        "preauthToken": totp_preauth,
        "code": totp_code,
    })
    .to_string();
    let totp_req = format!(
        "POST /api/v1/admin/auth/totp/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        totp_body.len(),
        totp_body
    );
    let totp_raw = send_raw_http(port, &totp_req);
    let (totp_status, totp_headers, totp_json) = split_http_response(&totp_raw);
    assert_eq!(totp_status, "HTTP/1.1 200 OK");
    let totp_cookies = find_header_values(&totp_headers, "set-cookie");
    assert_eq!(totp_cookies.len(), 1);
    let totp_tok = desktop_lib::control_center::csrf::parse_session_cookie(totp_cookies[0]).unwrap();
    assert!(totp_tok.starts_with("tok_admin_"));
    assert!(!totp_json.contains("\"token\""));
    assert!(!totp_json.contains("tok_admin_"));
    assert!(!totp_json.contains("setCookie"));
    assert!(!totp_json.contains("sessionTokenHash"));
    assert!(!totp_json.contains(&enrolled_totp_secret));
    assert!(!totp_json.contains(&totp_code));

    // B. Stage A + WebAuthn Login Verify over real HTTP
    let wa_preauth = issue_preauth();
    let chal_body = serde_json::json!({ "preauthToken": wa_preauth }).to_string();
    let chal_req = format!(
        "POST /api/v1/admin/auth/webauthn/login/challenge HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        chal_body.len(),
        chal_body
    );
    let chal_raw = send_raw_http(port, &chal_req);
    let (chal_status, _, chal_json_str) = split_http_response(&chal_raw);
    assert_eq!(chal_status, "HTTP/1.1 200 OK");
    let chal_json: serde_json::Value = serde_json::from_str(chal_json_str).unwrap();
    let challenge = chal_json["data"]["challenge"].as_str().unwrap().to_string();

    let client_data_json = serde_json::json!({
        "type": "webauthn.get",
        "challenge": challenge,
        "origin": "https://admin.merchantos.local",
    })
    .to_string();
    let mut auth_data = Vec::new();
    auth_data.extend_from_slice(&Sha256::digest(b"merchantos.local"));
    auth_data.push(0x01);
    auth_data.extend_from_slice(&2u32.to_be_bytes());
    let mut signed_msg = auth_data.clone();
    signed_msg.extend_from_slice(&Sha256::digest(client_data_json.as_bytes()));
    let sig: p256::ecdsa::Signature = signing_key.sign(&signed_msg);

    let wa_verify_body = serde_json::json!({
        "preauthToken": wa_preauth,
        "challenge": challenge,
        "credentialId": "cred_http_es256",
        "clientDataJson": client_data_json,
        "authenticatorData": hex::encode(&auth_data),
        "signature": hex::encode(sig.to_der().as_bytes()),
    })
    .to_string();
    let wa_req = format!(
        "POST /api/v1/admin/auth/webauthn/login/verify HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        wa_verify_body.len(),
        wa_verify_body
    );
    let wa_raw = send_raw_http(port, &wa_req);
    let (wa_status, wa_headers, wa_json) = split_http_response(&wa_raw);
    assert_eq!(wa_status, "HTTP/1.1 200 OK");
    let wa_cookies = find_header_values(&wa_headers, "set-cookie");
    assert_eq!(wa_cookies.len(), 1);
    assert!(desktop_lib::control_center::csrf::parse_session_cookie(wa_cookies[0])
        .unwrap()
        .starts_with("tok_admin_"));
    assert!(!wa_json.contains("\"token\""));
    assert!(!wa_json.contains("tok_admin_"));
    assert!(!wa_json.contains("setCookie"));
    assert!(!wa_json.contains("sessionTokenHash"));

    // C. Recovery Complete -> Restricted Recovery MFA Re-Enrollment -> Confirmed Session over real HTTP
    let rec_verify_body = serde_json::json!({
        "username": "superadmin",
        "recoveryCode": recov_code,
    })
    .to_string();
    let rec_verify_req = format!(
        "POST /api/v1/admin/auth/recovery/verify HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        rec_verify_body.len(),
        rec_verify_body
    );
    let rv_raw = send_raw_http(port, &rec_verify_req);
    let (rv_status, _, rv_json_str) = split_http_response(&rv_raw);
    assert_eq!(rv_status, "HTTP/1.1 200 OK");
    let rv_json: serde_json::Value = serde_json::from_str(rv_json_str).unwrap();
    let recov_token = rv_json["data"]["recoveryToken"].as_str().unwrap().to_string();

    let rec_comp_body = serde_json::json!({
        "recoveryToken": recov_token,
        "newPassword": "NewRecoveredSecurePassword456!",
    })
    .to_string();
    let rec_comp_req = format!(
        "POST /api/v1/admin/auth/recovery/complete HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        rec_comp_body.len(),
        rec_comp_body
    );
    let rc_raw = send_raw_http(port, &rec_comp_req);
    let (rc_status, rc_headers, rc_json) = split_http_response(&rc_raw);
    assert_eq!(rc_status, "HTTP/1.1 200 OK");
    // Decision 4: Recovery complete MUST NOT emit Set-Cookie or full admin session
    assert!(find_header_values(&rc_headers, "set-cookie").is_empty());
    assert!(!rc_json.contains("tok_admin_"));
    assert!(!rc_json.contains("NewRecoveredSecurePassword456!"));
    assert!(!rc_json.contains(recov_code));
    let rc_parsed: serde_json::Value = serde_json::from_str(rc_json).unwrap();
    assert_eq!(rc_parsed["data"]["authStatus"], "MFA_ENROLLMENT_REQUIRED");
    let recov_mfa_token = rc_parsed["data"]["recoveryMfaToken"]
        .as_str()
        .unwrap()
        .to_string();

    // Recovery MFA token MUST NOT access protected endpoints
    let recov_abuse_raw = send_raw_http(
        port,
        &format!(
            "GET /api/v1/admin/dashboard HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\n\r\n",
            recov_mfa_token
        ),
    );
    let (recov_abuse_status, _, _) = split_http_response(&recov_abuse_raw);
    assert_eq!(recov_abuse_status, "HTTP/1.1 403 Forbidden");

    // Re-enroll TOTP via restricted recovery route & confirm OTP -> ONLY NOW emit Set-Cookie
    let rec_enroll_body = serde_json::json!({ "recoveryMfaToken": recov_mfa_token }).to_string();
    let rec_enroll_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/recovery/totp/enroll HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            rec_enroll_body.len(),
            rec_enroll_body
        ),
    );
    let (re_status, re_headers, re_json) = split_http_response(&rec_enroll_raw);
    assert_eq!(re_status, "HTTP/1.1 200 OK");
    assert!(find_header_values(&re_headers, "set-cookie").is_empty());
    let re_parsed: serde_json::Value = serde_json::from_str(re_json).unwrap();
    let new_totp_secret = re_parsed["data"]["secret"].as_str().unwrap().to_string();
    let new_totp_code = compute_totp_code_at_timestep(
        &base32_decode(&new_totp_secret).unwrap(),
        now_epoch_secs() / 30,
        6,
    )
    .unwrap();

    let rec_confirm_body = serde_json::json!({
        "recoveryMfaToken": recov_mfa_token,
        "code": new_totp_code,
    })
    .to_string();
    let rec_confirm_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/recovery/totp/confirm HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            rec_confirm_body.len(),
            rec_confirm_body
        ),
    );
    let (rf_status, rf_headers, rf_json) = split_http_response(&rec_confirm_raw);
    assert_eq!(rf_status, "HTTP/1.1 200 OK");
    let rf_cookies = find_header_values(&rf_headers, "set-cookie");
    assert_eq!(rf_cookies.len(), 1);
    let rf_tok = desktop_lib::control_center::csrf::parse_session_cookie(rf_cookies[0]).unwrap();
    assert!(rf_tok.starts_with("tok_admin_"));
    assert!(!rf_json.contains("\"token\""));
    assert!(!rf_json.contains("tok_admin_"));
    assert!(!rf_json.contains("setCookie"));
    assert!(!rf_json.contains("sessionTokenHash"));
    assert!(!rf_json.contains(&new_totp_secret));

    server.stop();
}

#[test]
fn test_http_c2_1_1_multiple_set_cookie_headers_and_json_exclusion() {
    use desktop_lib::cloud::server::build_http_response_with_cookies;

    let resp = CloudApiResponse::ok_with_cookies(
        serde_json::json!({ "ok": true }),
        vec![
            "__Host-cc_admin_session=tok_admin_abc; Path=/; Max-Age=43200; HttpOnly; Secure; SameSite=Strict".to_string(),
            "__Host-cc_csrf_hint=1; Path=/; Secure; SameSite=Strict".to_string(),
            "malicious=bad\r\nX-Injected: evil".to_string(),
        ],
    );

    // JSON serialization must exclude BOTH set_cookie and set_cookies
    let serialized = serde_json::to_string(&resp).unwrap();
    assert!(!serialized.contains("setCookie"));
    assert!(!serialized.contains("setCookies"));
    assert!(!serialized.contains("tok_admin_abc"));

    // Wire HTTP formatting emits multiple legitimate Set-Cookie headers while stripping CRLF injection
    let raw_http = build_http_response_with_cookies(
        200,
        "OK",
        &serialized,
        "req_multi_cookie",
        None,
        &resp.all_set_cookies(),
    );
    let (_, headers, body) = split_http_response(&raw_http);
    let set_cookies = find_header_values(&headers, "set-cookie");
    assert_eq!(set_cookies.len(), 2);
    assert!(set_cookies[0].starts_with("__Host-cc_admin_session=tok_admin_abc"));
    assert!(set_cookies[1].starts_with("__Host-cc_csrf_hint=1"));
    assert!(!raw_http.contains("X-Injected: evil"));
    assert_eq!(body, serialized);
}

#[test]
fn test_http_c2_1_1_admin_auth_errors_and_cookie_boundary_isolation() {
    use desktop_lib::control_center::totp::{
        base32_decode, compute_totp_code_at_timestep, now_epoch_secs,
    };

    let mut config = CloudConfig::default();
    config.allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    config.webauthn_rp_id = "merchantos.local".to_string();
    config.webauthn_allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    let (server, port, db) = spawn_test_server(Some(config));
    let totp_secret = seed_platform_admin_with_totp_for_http(&db);
    let (_, _, _, _, _, merchant_token) = seed_merchant(&db, "c211_boundary");

    // 1. Malformed auth JSON / type mismatch does not echo secret values or DB errors
    let bad_type_body = r#"{"username":"superadmin","password":12345,"secretProbe":"SuperSecretLeakProbe99"}"#;
    let bad_req = format!(
        "POST /api/v1/admin/auth/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        bad_type_body.len(),
        bad_type_body
    );
    let bad_raw = send_raw_http(port, &bad_req);
    let (bad_status, bad_headers, bad_json) = split_http_response(&bad_raw);
    assert_eq!(bad_status, "HTTP/1.1 400 Bad Request");
    assert!(find_header_values(&bad_headers, "set-cookie").is_empty());
    assert!(!bad_json.contains("SuperSecretLeakProbe99"));
    assert!(!bad_json.contains("sqlite"));

    // 2. Invalid credentials must return safe 401 without secrets/hashes/cookies
    let wrong_pw = serde_json::json!({
        "username": "superadmin",
        "password": "WrongPasswordSecretProbe!",
    })
    .to_string();
    let wrong_req = format!(
        "POST /api/v1/admin/auth/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        wrong_pw.len(),
        wrong_pw
    );
    let unauth_raw = send_raw_http(port, &wrong_req);
    let (unauth_status, unauth_headers, unauth_json) = split_http_response(&unauth_raw);
    assert_eq!(unauth_status, "HTTP/1.1 401 Unauthorized");
    assert!(find_header_values(&unauth_headers, "set-cookie").is_empty());
    assert!(!unauth_json.contains("WrongPasswordSecretProbe!"));
    assert!(!unauth_json.contains("tok_admin_"));
    assert!(!unauth_json.contains("session_token_hash"));
    assert!(!unauth_json.contains("sqlite"));

    // 3. Merchant token smuggled inside admin cookie header MUST be rejected with 403 Forbidden
    let smuggle_req = format!(
        "GET /api/v1/admin/auth/session HTTP/1.1\r\nHost: localhost\r\nCookie: __Host-cc_admin_session={}\r\n\r\n",
        merchant_token
    );
    let smuggle_raw = send_raw_http(port, &smuggle_req);
    let (smuggle_status, _, smuggle_json) = split_http_response(&smuggle_raw);
    assert_eq!(smuggle_status, "HTTP/1.1 403 Forbidden");
    assert!(!smuggle_json.contains(&merchant_token));

    // 4. Valid 2-stage MFA admin cookie MUST be rejected with 403 Forbidden on merchant /api/v1/me
    let valid_login = serde_json::json!({
        "username": "superadmin",
        "password": "SecureAdminPassword123!",
    })
    .to_string();
    let login_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            valid_login.len(),
            valid_login
        ),
    );
    let (_, pre_headers, pre_body) = split_http_response(&login_raw);
    assert!(find_header_values(&pre_headers, "set-cookie").is_empty());
    let pre_json: serde_json::Value = serde_json::from_str(pre_body).unwrap();
    let preauth_tok = pre_json["data"]["preauthToken"].as_str().unwrap().to_string();

    let totp_code = compute_totp_code_at_timestep(
        &base32_decode(&totp_secret).unwrap(),
        now_epoch_secs() / 30,
        6,
    )
    .unwrap();
    let mfa_body = serde_json::json!({
        "preauthToken": preauth_tok,
        "code": totp_code,
    })
    .to_string();
    let mfa_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/totp/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            mfa_body.len(),
            mfa_body
        ),
    );
    let (_, login_headers, _) = split_http_response(&mfa_raw);
    let admin_cookie = find_header_values(&login_headers, "set-cookie")[0];
    let admin_tok = desktop_lib::control_center::csrf::parse_session_cookie(admin_cookie).unwrap();

    let cross_req = format!(
        "GET /api/v1/me HTTP/1.1\r\nHost: localhost\r\nCookie: __Host-cc_admin_session={}\r\n\r\n",
        admin_tok
    );
    let cross_raw = send_raw_http(port, &cross_req);
    let (cross_status, _, cross_json) = split_http_response(&cross_raw);
    assert_eq!(cross_status, "HTTP/1.1 403 Forbidden");
    assert!(cross_json.contains("Platform admin sessions cannot access merchant shop endpoints"));
    assert!(!cross_json.contains(&admin_tok));

    server.stop();
}

// ================================================================================================
// 10. PHASE C2.1.2 — REAL TCP HTTP MANDATORY MFA ENFORCEMENT SECURITY TESTS
// ================================================================================================

#[test]
fn test_http_c2_1_2_mandatory_mfa_enforcement_and_bypass_prevention() {
    use desktop_lib::control_center::totp::{
        base32_decode, compute_totp_code_at_timestep, now_epoch_secs,
    };

    let mut config = CloudConfig::default();
    config.allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    config.webauthn_rp_id = "merchantos.local".to_string();
    config.webauthn_allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    let (server, port, db) = spawn_test_server(Some(config));
    seed_platform_admin_for_http(&db); // 0 MFA factors enrolled!

    // 1. Network login MUST be rejected (403 Forbidden) before initial CLI MFA enrollment is confirmed
    let login_body = serde_json::json!({
        "username": "superadmin",
        "password": "SecureAdminPassword123!",
    })
    .to_string();
    let login_req = format!(
        "POST /api/v1/admin/auth/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        login_body.len(),
        login_body
    );
    let pre_enroll_raw = send_raw_http(port, &login_req);
    let (pre_status, pre_headers, pre_json) = split_http_response(&pre_enroll_raw);
    assert_eq!(pre_status, "HTTP/1.1 403 Forbidden");
    assert!(find_header_values(&pre_headers, "set-cookie").is_empty());
    assert!(!pre_json.contains("tok_admin_"));
    assert!(!pre_json.contains("tok_preauth_"));

    // 2. Complete out-of-band initial TOTP enrollment & confirmation
    let mut totp_secret = String::new();
    db.with_connection(|conn| {
        let svc = ControlCenterService::new();
        let enroll = svc
            .initiate_cli_initial_totp_enrollment(
                conn,
                "superadmin",
                "SecureAdminPassword123!",
                "Merchant OS",
            )
            .unwrap();
        let step = now_epoch_secs() / 30;
        let code = compute_totp_code_at_timestep(&base32_decode(&enroll.secret).unwrap(), step - 1, 6)
            .unwrap();
        svc.confirm_cli_initial_totp_enrollment(conn, "superadmin", &code)
            .unwrap();
        totp_secret = enroll.secret;
        Ok(())
    })
    .unwrap();

    // 3. Password-only login returns restricted preauth token ONLY (no cookie, no DB session)
    let stage_a_raw = send_raw_http(port, &login_req);
    let (stage_a_status, stage_a_headers, stage_a_json) = split_http_response(&stage_a_raw);
    assert_eq!(stage_a_status, "HTTP/1.1 200 OK");
    assert!(find_header_values(&stage_a_headers, "set-cookie").is_empty());
    let stage_a_val: serde_json::Value = serde_json::from_str(stage_a_json).unwrap();
    let preauth_token = stage_a_val["data"]["preauthToken"]
        .as_str()
        .unwrap()
        .to_string();

    // Verify 0 active admin sessions exist before MFA succeeds
    db.with_connection(|conn| {
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM platform_admin_sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0, "No full admin session may exist before MFA succeeds");
        Ok(())
    })
    .unwrap();

    // 4. Pre-auth token rejected by protected admin endpoints AND merchant endpoints
    for (path, expected) in [
        ("/api/v1/admin/dashboard", "HTTP/1.1 403 Forbidden"),
        ("/api/v1/admin/me", "HTTP/1.1 403 Forbidden"),
        ("/api/v1/admin/auth/session", "HTTP/1.1 403 Forbidden"),
        ("/api/v1/me", "HTTP/1.1 403 Forbidden"),
    ] {
        let probe = send_raw_http(
            port,
            &format!(
                "GET {} HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\n\r\n",
                path, preauth_token
            ),
        );
        let (st, _, _) = split_http_response(&probe);
        assert_eq!(st, expected, "Pre-auth token must be rejected on {}", path);
    }

    // 5. Standalone passwordless WebAuthn challenge & verify MUST be rejected (401)
    let wa_chal_body = serde_json::json!({ "username": "superadmin" }).to_string();
    let wa_chal_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/webauthn/login/challenge HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            wa_chal_body.len(),
            wa_chal_body
        ),
    );
    let (wa_chal_st, _, _) = split_http_response(&wa_chal_raw);
    assert_eq!(wa_chal_st, "HTTP/1.1 401 Unauthorized");

    let wa_verify_body = serde_json::json!({
        "challenge": "fake_chal",
        "credentialId": "fake_cred",
        "clientDataJson": "{}",
        "authenticatorData": "00",
        "signature": "00",
    })
    .to_string();
    let wa_verify_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/webauthn/login/verify HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            wa_verify_body.len(),
            wa_verify_body
        ),
    );
    let (wa_ver_st, wa_ver_hdrs, _) = split_http_response(&wa_verify_raw);
    assert_eq!(wa_ver_st, "HTTP/1.1 401 Unauthorized");
    assert!(find_header_values(&wa_ver_hdrs, "set-cookie").is_empty());

    // 6. Direct TOTP login without preauthToken (bypassing Stage A) MUST be rejected (401)
    let valid_code = compute_totp_code_at_timestep(
        &base32_decode(&totp_secret).unwrap(),
        now_epoch_secs() / 30,
        6,
    )
    .unwrap();
    let direct_totp_body = serde_json::json!({
        "username": "superadmin",
        "password": "SecureAdminPassword123!",
        "code": valid_code,
    })
    .to_string();
    let direct_totp_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/totp/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            direct_totp_body.len(),
            direct_totp_body
        ),
    );
    let (dt_st, dt_hdrs, _) = split_http_response(&direct_totp_raw);
    assert_eq!(dt_st, "HTTP/1.1 401 Unauthorized");
    assert!(find_header_values(&dt_hdrs, "set-cookie").is_empty());

    // 7. Complete Stage B with valid preauthToken + valid TOTP code -> full HttpOnly session
    let mfa_body = serde_json::json!({
        "preauthToken": preauth_token,
        "code": valid_code,
    })
    .to_string();
    let mfa_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/totp/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            mfa_body.len(),
            mfa_body
        ),
    );
    let (mfa_st, mfa_hdrs, _) = split_http_response(&mfa_raw);
    assert_eq!(mfa_st, "HTTP/1.1 200 OK");
    let cookie = find_header_values(&mfa_hdrs, "set-cookie")[0];
    let admin_tok = desktop_lib::control_center::csrf::parse_session_cookie(cookie).unwrap();

    // 8. Replay of consumed preauthToken MUST fail
    let replay_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/totp/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            mfa_body.len(),
            mfa_body
        ),
    );
    let (rep_st, rep_hdrs, _) = split_http_response(&replay_raw);
    assert_eq!(rep_st, "HTTP/1.1 401 Unauthorized");
    assert!(find_header_values(&rep_hdrs, "set-cookie").is_empty());

    // 9. Attempting to delete the final active MFA factor over HTTP MUST be rejected (400 Bad Request)
    let del_raw = send_raw_http(
        port,
        &format!(
            "DELETE /api/v1/admin/auth/authenticators/totp HTTP/1.1\r\nHost: localhost\r\nOrigin: https://admin.merchantos.local\r\nX-Requested-With: MerchantOS-Admin-Portal\r\nCookie: __Host-cc_admin_session={}\r\n\r\n",
            admin_tok
        ),
    );
    let (del_st, _, del_json) = split_http_response(&del_raw);
    assert_eq!(del_st, "HTTP/1.1 400 Bad Request");
    assert!(del_json.contains("final active MFA factor"));

    server.stop();
}

// ================================================================================================
// 11. AUD-H1 — WEBAUTHN PRODUCTION ORIGIN & RP ID CONFIGURATION SECURITY TESTS
// ================================================================================================

fn build_valid_prod_config() -> CloudConfig {
    CloudConfig {
        environment: Environment::Production,
        host: "0.0.0.0".to_string(),
        port: 8443,
        database_path: "/var/lib/merchantos/production_cloud.db".to_string(),
        allowed_origins: vec!["https://admin.merchantos.com".to_string()],
        max_request_body_size_bytes: 2 * 1024 * 1024,
        request_timeout_ms: 15_000,
        server_secret: "e4d909c290d0fb1ca068ffaddf22cbd0a60ffc3e60c8e70685764d2849e7a834".to_string(),
        log_level: "info".to_string(),
        trusted_proxies: vec!["127.0.0.1".to_string()],
        totp_encryption_key: Some(
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string(),
        ),
        webauthn_rp_id: "merchantos.com".to_string(),
        webauthn_allowed_origins: vec!["https://admin.merchantos.com".to_string()],
    }
}

#[test]
fn test_aud_h1_production_webauthn_config_validation_matrix() {
    // 1. Valid production HTTPS origin + consistent multi-label RP ID succeeds
    let valid_cfg = build_valid_prod_config();
    assert!(
        valid_cfg.validate().is_ok(),
        "Valid production HTTPS origin and RP ID must pass"
    );

    // 2. Invalid production HTTP origin rejected
    let mut http_cfg = build_valid_prod_config();
    http_cfg.webauthn_allowed_origins = vec!["http://admin.merchantos.com".to_string()];
    let err_http = http_cfg
        .validate()
        .expect_err("Production HTTP WebAuthn origin must fail closed");
    assert_eq!(err_http.field, "webauthn_allowed_origins");
    assert!(err_http.message.contains("HTTPS"));

    // 3. Production localhost rejection (both HTTP, HTTPS, and RP ID)
    let mut lh_http = build_valid_prod_config();
    lh_http.webauthn_rp_id = "localhost".to_string();
    lh_http.webauthn_allowed_origins = vec!["http://localhost:5173".to_string()];
    assert_eq!(lh_http.validate().unwrap_err().field, "webauthn_rp_id");

    let mut lh_origin = build_valid_prod_config();
    lh_origin.webauthn_allowed_origins = vec![
        "https://admin.merchantos.com".to_string(),
        "https://localhost:5173".to_string(),
    ];
    let err_lh = lh_origin
        .validate()
        .expect_err("Production localhost origin must be rejected");
    assert_eq!(err_lh.field, "webauthn_allowed_origins");

    // 4. Production 127.0.0.1 rejection (both RP ID and origin)
    let mut ip_rp = build_valid_prod_config();
    ip_rp.webauthn_rp_id = "127.0.0.1".to_string();
    ip_rp.webauthn_allowed_origins = vec!["https://127.0.0.1:8443".to_string()];
    assert_eq!(ip_rp.validate().unwrap_err().field, "webauthn_rp_id");

    let mut ip_origin = build_valid_prod_config();
    ip_origin.webauthn_allowed_origins = vec!["https://127.0.0.1:8443".to_string()];
    assert_eq!(
        ip_origin.validate().unwrap_err().field,
        "webauthn_allowed_origins"
    );

    // Also reject merchantos.local / *.local in production
    let mut local_cfg = build_valid_prod_config();
    local_cfg.webauthn_rp_id = "merchantos.local".to_string();
    local_cfg.webauthn_allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    assert_eq!(local_cfg.validate().unwrap_err().field, "webauthn_rp_id");

    // 5. Missing production RP ID fails closed
    let mut missing_rp = build_valid_prod_config();
    missing_rp.webauthn_rp_id = "   ".to_string();
    assert_eq!(missing_rp.validate().unwrap_err().field, "webauthn_rp_id");

    // 6. Missing production allowed origins fails closed
    let mut missing_origins = build_valid_prod_config();
    missing_origins.webauthn_allowed_origins = vec![];
    assert_eq!(
        missing_origins.validate().unwrap_err().field,
        "webauthn_allowed_origins"
    );

    // Wildcard origin strictly rejected
    let mut wildcard_origins = build_valid_prod_config();
    wildcard_origins.webauthn_allowed_origins = vec!["*".to_string()];
    assert_eq!(
        wildcard_origins.validate().unwrap_err().field,
        "webauthn_allowed_origins"
    );

    // 7. Invalid RP ID / origin relationship rejected
    let mut evil_suffix = build_valid_prod_config();
    evil_suffix.webauthn_rp_id = "merchantos.com".to_string();
    evil_suffix.webauthn_allowed_origins = vec!["https://evil-merchantos.com".to_string()];
    assert_eq!(
        evil_suffix.validate().unwrap_err().field,
        "webauthn_allowed_origins"
    );

    let mut parent_origin = build_valid_prod_config();
    parent_origin.webauthn_rp_id = "admin.merchantos.com".to_string();
    parent_origin.webauthn_allowed_origins = vec!["https://merchantos.com".to_string()];
    assert_eq!(
        parent_origin.validate().unwrap_err().field,
        "webauthn_allowed_origins"
    );

    let mut unrelated = build_valid_prod_config();
    unrelated.webauthn_rp_id = "merchantos.com".to_string();
    unrelated.webauthn_allowed_origins = vec!["https://other.example.org".to_string()];
    assert_eq!(
        unrelated.validate().unwrap_err().field,
        "webauthn_allowed_origins"
    );
}

#[test]
fn test_aud_h1_cli_validate_fails_closed_when_production_webauthn_env_missing() {
    use std::process::Command;
    let bin = env!("CARGO_BIN_EXE_merchant-os-cloud");

    // Missing MERCHANT_OS_WEBAUTHN_RP_ID in production MUST fail closed (never inherit localhost)
    let missing_rp = Command::new(bin)
        .arg("--validate")
        .env("MERCHANT_OS_ENV", "production")
        .env("MERCHANT_OS_CLOUD_DB_PATH", "/tmp/prod_aud_h1.db")
        .env(
            "MERCHANT_OS_SERVER_SECRET",
            "e4d909c290d0fb1ca068ffaddf22cbd0a60ffc3e60c8e70685764d2849e7a834",
        )
        .env("MERCHANT_OS_ALLOWED_ORIGINS", "https://admin.merchantos.com")
        .env(
            "MOS_TOTP_ENCRYPTION_KEY",
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )
        .env("MERCHANT_OS_WEBAUTHN_ALLOWED_ORIGINS", "https://admin.merchantos.com")
        .env_remove("MERCHANT_OS_WEBAUTHN_RP_ID")
        .output()
        .expect("Run --validate missing RP ID");
    assert!(
        !missing_rp.status.success(),
        "Production --validate without MERCHANT_OS_WEBAUTHN_RP_ID must exit non-zero"
    );
    let stderr_rp = String::from_utf8_lossy(&missing_rp.stderr);
    assert!(stderr_rp.contains("webauthn_rp_id"));

    // Missing MERCHANT_OS_WEBAUTHN_ALLOWED_ORIGINS in production MUST fail closed
    let missing_orig = Command::new(bin)
        .arg("--validate")
        .env("MERCHANT_OS_ENV", "production")
        .env("MERCHANT_OS_CLOUD_DB_PATH", "/tmp/prod_aud_h1.db")
        .env(
            "MERCHANT_OS_SERVER_SECRET",
            "e4d909c290d0fb1ca068ffaddf22cbd0a60ffc3e60c8e70685764d2849e7a834",
        )
        .env("MERCHANT_OS_ALLOWED_ORIGINS", "https://admin.merchantos.com")
        .env(
            "MOS_TOTP_ENCRYPTION_KEY",
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )
        .env("MERCHANT_OS_WEBAUTHN_RP_ID", "merchantos.com")
        .env_remove("MERCHANT_OS_WEBAUTHN_ALLOWED_ORIGINS")
        .output()
        .expect("Run --validate missing WebAuthn origins");
    assert!(
        !missing_orig.status.success(),
        "Production --validate without MERCHANT_OS_WEBAUTHN_ALLOWED_ORIGINS must exit non-zero"
    );
    let stderr_orig = String::from_utf8_lossy(&missing_orig.stderr);
    assert!(stderr_orig.contains("webauthn_allowed_origins"));

    // Production localhost origin via env var MUST fail closed
    let prod_localhost = Command::new(bin)
        .arg("--validate")
        .env("MERCHANT_OS_ENV", "production")
        .env("MERCHANT_OS_CLOUD_DB_PATH", "/tmp/prod_aud_h1.db")
        .env(
            "MERCHANT_OS_SERVER_SECRET",
            "e4d909c290d0fb1ca068ffaddf22cbd0a60ffc3e60c8e70685764d2849e7a834",
        )
        .env("MERCHANT_OS_ALLOWED_ORIGINS", "https://admin.merchantos.com")
        .env(
            "MOS_TOTP_ENCRYPTION_KEY",
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )
        .env("MERCHANT_OS_WEBAUTHN_RP_ID", "localhost")
        .env("MERCHANT_OS_WEBAUTHN_ALLOWED_ORIGINS", "http://localhost:5173")
        .output()
        .expect("Run --validate prod localhost");
    assert!(!prod_localhost.status.success());
}

#[test]
fn test_aud_h1_development_explicit_localhost_and_unconfigured_origin_rejection() {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine as _;
    use desktop_lib::control_center::totp::{
        base32_decode, compute_totp_code_at_timestep, now_epoch_secs,
    };

    // 8. Explicit development localhost config passes validation
    let mut dev_cfg = CloudConfig::default();
    dev_cfg.environment = Environment::Development;
    dev_cfg.webauthn_rp_id = "localhost".to_string();
    dev_cfg.webauthn_allowed_origins = vec!["http://localhost:5173".to_string()];
    assert!(dev_cfg.validate().is_ok());

    // Explicit development 127.0.0.1 config also passes when RP ID matches
    let mut dev_ip_cfg = CloudConfig::default();
    dev_ip_cfg.environment = Environment::Development;
    dev_ip_cfg.webauthn_rp_id = "127.0.0.1".to_string();
    dev_ip_cfg.webauthn_allowed_origins = vec!["http://127.0.0.1:5173".to_string()];
    assert!(dev_ip_cfg.validate().is_ok());

    // Wildcard rejected in verify_client_data even if passed directly
    let wildcard_cdj = serde_json::json!({
        "type": "webauthn.get",
        "challenge": "chal_abc",
        "origin": "https://evil.example.com",
    })
    .to_string();
    assert!(
        desktop_lib::control_center::webauthn::verify_client_data(
            wildcard_cdj.as_bytes(),
            "webauthn.get",
            "chal_abc",
            &["*".to_string()],
        )
        .is_err(),
        "Wildcard '*' must never be accepted by verify_client_data"
    );

    // 9. Unconfigured development origin (http://localhost:3000) is REJECTED over real HTTP
    //    when server only configures http://localhost:5173!
    let mut srv_cfg = CloudConfig::default();
    srv_cfg.allowed_origins = vec!["http://localhost:5173".to_string()];
    srv_cfg.webauthn_rp_id = "localhost".to_string();
    srv_cfg.webauthn_allowed_origins = vec!["http://localhost:5173".to_string()];
    let (server, port, db) = spawn_test_server(Some(srv_cfg));
    let totp_secret = seed_platform_admin_with_totp_for_http(&db);

    // Authenticate via TOTP to obtain admin session cookie
    let stage_a_body = serde_json::json!({
        "username": "superadmin",
        "password": "SecureAdminPassword123!",
    })
    .to_string();
    let stage_a_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            stage_a_body.len(),
            stage_a_body
        ),
    );
    let (_, _, stage_a_json) = split_http_response(&stage_a_raw);
    let preauth_tok = serde_json::from_str::<serde_json::Value>(stage_a_json).unwrap()["data"]
        ["preauthToken"]
        .as_str()
        .unwrap()
        .to_string();

    let otp = compute_totp_code_at_timestep(
        &base32_decode(&totp_secret).unwrap(),
        now_epoch_secs() / 30,
        6,
    )
    .unwrap();
    let stage_b_body = serde_json::json!({ "preauthToken": preauth_tok, "code": otp }).to_string();
    let stage_b_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/totp/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            stage_b_body.len(),
            stage_b_body
        ),
    );
    let (sb_st, sb_hdrs, _) = split_http_response(&stage_b_raw);
    assert_eq!(sb_st, "HTTP/1.1 200 OK");
    let admin_tok = desktop_lib::control_center::csrf::parse_session_cookie(
        find_header_values(&sb_hdrs, "set-cookie")[0],
    )
    .unwrap();

    // Request registration challenge -> rp.id MUST be configured "localhost"
    let reg_chal_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/webauthn/register/challenge HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\nContent-Length: 0\r\n\r\n",
            admin_tok
        ),
    );
    let (rc_st, _, rc_json) = split_http_response(&reg_chal_raw);
    assert_eq!(rc_st, "HTTP/1.1 200 OK");
    let rc_val: serde_json::Value = serde_json::from_str(rc_json).unwrap();
    assert_eq!(rc_val["data"]["rp"]["id"], "localhost");
    let reg_challenge = rc_val["data"]["challenge"].as_str().unwrap().to_string();

    // Submit registration from UNCONFIGURED localhost port (http://localhost:3000) -> MUST be rejected!
    let signing_key =
        p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key = signing_key.verifying_key().to_encoded_point(false);
    let cred_bytes = b"cred_dev_unconfigured_port";
    let att_cbor = desktop_lib::control_center::webauthn::build_test_attestation_object(
        "localhost",
        cred_bytes,
        "ES256",
        pub_key.as_bytes(),
        0,
    )
    .unwrap();
    let bad_dev_origin_body = serde_json::json!({
        "challenge": reg_challenge,
        "credentialId": URL_SAFE_NO_PAD.encode(cred_bytes),
        "clientDataJson": serde_json::json!({
            "type": "webauthn.create",
            "challenge": reg_challenge,
            "origin": "http://localhost:3000",
        }).to_string(),
        "attestationObject": URL_SAFE_NO_PAD.encode(&att_cbor),
        "algorithm": "ES256",
        "deviceName": "Dev Key Wrong Port",
    })
    .to_string();
    let bad_reg_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/webauthn/register/verify HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            admin_tok,
            bad_dev_origin_body.len(),
            bad_dev_origin_body
        ),
    );
    let (bad_st, _, bad_json) = split_http_response(&bad_reg_raw);
    assert_eq!(
        bad_st, "HTTP/1.1 400 Bad Request",
        "Unconfigured dev origin http://localhost:3000 must be rejected: {}",
        bad_json
    );
    assert!(bad_json.contains("origin mismatch"));

    server.stop();
}

#[test]
fn test_aud_h1_http_webauthn_registration_and_auth_use_configured_rp_id_and_reject_untrusted_origins() {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine as _;
    use desktop_lib::control_center::totp::{
        base32_decode, compute_totp_code_at_timestep, now_epoch_secs,
    };
    use p256::ecdsa::signature::Signer as _;
    use sha2::{Digest, Sha256};

    // Configure custom production-style RP ID and HTTPS origin (NOT merchantos.local, NOT localhost!)
    let mut config = CloudConfig::default();
    config.allowed_origins = vec!["https://admin.corp.example.com".to_string()];
    config.webauthn_rp_id = "corp.example.com".to_string();
    config.webauthn_allowed_origins = vec!["https://admin.corp.example.com".to_string()];
    let (server, port, db) = spawn_test_server(Some(config));
    let totp_secret = seed_platform_admin_with_totp_for_http(&db);

    // Stage A + TOTP login to get admin session for passkey registration
    let stage_a = |port: u16| -> String {
        let body = serde_json::json!({
            "username": "superadmin",
            "password": "SecureAdminPassword123!",
        })
        .to_string();
        let raw = send_raw_http(
            port,
            &format!(
                "POST /api/v1/admin/auth/login HTTP/1.1\r\nHost: api.corp.example.com\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                body.len(),
                body
            ),
        );
        let (st, _, json) = split_http_response(&raw);
        assert_eq!(st, "HTTP/1.1 200 OK");
        serde_json::from_str::<serde_json::Value>(json).unwrap()["data"]["preauthToken"]
            .as_str()
            .unwrap()
            .to_string()
    };

    let preauth_1 = stage_a(port);
    let otp = compute_totp_code_at_timestep(
        &base32_decode(&totp_secret).unwrap(),
        now_epoch_secs() / 30,
        6,
    )
    .unwrap();
    let totp_body = serde_json::json!({ "preauthToken": preauth_1, "code": otp }).to_string();
    let totp_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/totp/login HTTP/1.1\r\nHost: api.corp.example.com\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            totp_body.len(),
            totp_body
        ),
    );
    let (t_st, t_hdrs, _) = split_http_response(&totp_raw);
    assert_eq!(t_st, "HTTP/1.1 200 OK");
    let admin_tok = desktop_lib::control_center::csrf::parse_session_cookie(
        find_header_values(&t_hdrs, "set-cookie")[0],
    )
    .unwrap();

    // 11a. Registration challenge MUST return configured RP ID "corp.example.com" (NOT merchantos.local)
    let get_reg_challenge = || -> String {
        let raw = send_raw_http(
            port,
            &format!(
                "POST /api/v1/admin/auth/webauthn/register/challenge HTTP/1.1\r\nHost: api.corp.example.com\r\nAuthorization: Bearer {}\r\nContent-Length: 0\r\n\r\n",
                admin_tok
            ),
        );
        let (st, _, json) = split_http_response(&raw);
        assert_eq!(st, "HTTP/1.1 200 OK");
        let parsed: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(parsed["data"]["rp"]["id"], "corp.example.com");
        parsed["data"]["challenge"].as_str().unwrap().to_string()
    };

    let signing_key =
        p256::ecdsa::SigningKey::random(&mut argon2::password_hash::rand_core::OsRng);
    let pub_key_sec1 = signing_key.verifying_key().to_encoded_point(false);
    let cred_bytes = b"cred_corp_example_prod_key";
    let cred_b64 = URL_SAFE_NO_PAD.encode(cred_bytes);

    // 10a. Registration with untrusted browser origin (https://evil.example.com) MUST fail
    let reg_chal_evil = get_reg_challenge();
    let att_valid_rp = desktop_lib::control_center::webauthn::build_test_attestation_object(
        "corp.example.com",
        cred_bytes,
        "ES256",
        pub_key_sec1.as_bytes(),
        0,
    )
    .unwrap();
    let reg_evil_body = serde_json::json!({
        "challenge": reg_chal_evil,
        "credentialId": cred_b64,
        "clientDataJson": serde_json::json!({
            "type": "webauthn.create",
            "challenge": reg_chal_evil,
            "origin": "https://evil.example.com",
        }).to_string(),
        "attestationObject": URL_SAFE_NO_PAD.encode(&att_valid_rp),
        "algorithm": "ES256",
        "deviceName": "Evil Origin Key",
    })
    .to_string();
    let reg_evil_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/webauthn/register/verify HTTP/1.1\r\nHost: api.corp.example.com\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            admin_tok,
            reg_evil_body.len(),
            reg_evil_body
        ),
    );
    assert_eq!(split_http_response(&reg_evil_raw).0, "HTTP/1.1 400 Bad Request");

    // 10b. Registration with localhost origin MUST fail under corp.example.com config
    let reg_chal_lh = get_reg_challenge();
    let reg_lh_body = serde_json::json!({
        "challenge": reg_chal_lh,
        "credentialId": cred_b64,
        "clientDataJson": serde_json::json!({
            "type": "webauthn.create",
            "challenge": reg_chal_lh,
            "origin": "http://localhost:5173",
        }).to_string(),
        "attestationObject": URL_SAFE_NO_PAD.encode(&att_valid_rp),
        "algorithm": "ES256",
        "deviceName": "Localhost Origin Key",
    })
    .to_string();
    let reg_lh_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/webauthn/register/verify HTTP/1.1\r\nHost: api.corp.example.com\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            admin_tok,
            reg_lh_body.len(),
            reg_lh_body
        ),
    );
    assert_eq!(split_http_response(&reg_lh_raw).0, "HTTP/1.1 400 Bad Request");

    // 11b. Registration with wrong rpIdHash ("merchantos.local") MUST fail even with valid origin
    let reg_chal_wrong_rp = get_reg_challenge();
    let att_wrong_rp = desktop_lib::control_center::webauthn::build_test_attestation_object(
        "merchantos.local",
        cred_bytes,
        "ES256",
        pub_key_sec1.as_bytes(),
        0,
    )
    .unwrap();
    let reg_wrong_rp_body = serde_json::json!({
        "challenge": reg_chal_wrong_rp,
        "credentialId": cred_b64,
        "clientDataJson": serde_json::json!({
            "type": "webauthn.create",
            "challenge": reg_chal_wrong_rp,
            "origin": "https://admin.corp.example.com",
        }).to_string(),
        "attestationObject": URL_SAFE_NO_PAD.encode(&att_wrong_rp),
        "algorithm": "ES256",
        "deviceName": "Wrong RP Key",
    })
    .to_string();
    let reg_wrong_rp_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/webauthn/register/verify HTTP/1.1\r\nHost: api.corp.example.com\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            admin_tok,
            reg_wrong_rp_body.len(),
            reg_wrong_rp_body
        ),
    );
    assert_eq!(split_http_response(&reg_wrong_rp_raw).0, "HTTP/1.1 400 Bad Request");

    // 11c. Registration with configured RP ID ("corp.example.com") + configured HTTPS origin SUCCEEDS!
    let reg_chal_ok = get_reg_challenge();
    let reg_ok_body = serde_json::json!({
        "challenge": reg_chal_ok,
        "credentialId": cred_b64,
        "clientDataJson": serde_json::json!({
            "type": "webauthn.create",
            "challenge": reg_chal_ok,
            "origin": "https://admin.corp.example.com",
        }).to_string(),
        "attestationObject": URL_SAFE_NO_PAD.encode(&att_valid_rp),
        "algorithm": "ES256",
        "deviceName": "Corp Prod YubiKey",
    })
    .to_string();
    let reg_ok_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/webauthn/register/verify HTTP/1.1\r\nHost: api.corp.example.com\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            admin_tok,
            reg_ok_body.len(),
            reg_ok_body
        ),
    );
    assert_eq!(split_http_response(&reg_ok_raw).0, "HTTP/1.1 200 OK");

    // 12. WebAuthn Authentication over HTTP using configured RP ID & allowed origin
    let preauth_wa = stage_a(port);
    let get_auth_challenge = || -> String {
        let body = serde_json::json!({ "preauthToken": preauth_wa }).to_string();
        let raw = send_raw_http(
            port,
            &format!(
                "POST /api/v1/admin/auth/webauthn/login/challenge HTTP/1.1\r\nHost: api.corp.example.com\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                body.len(),
                body
            ),
        );
        let (st, _, json) = split_http_response(&raw);
        assert_eq!(st, "HTTP/1.1 200 OK");
        let parsed: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(parsed["data"]["rpId"], "corp.example.com");
        parsed["data"]["challenge"].as_str().unwrap().to_string()
    };

    let build_auth_payload = |chal: &str, origin: &str, rp_id_for_hash: &str, sign_count: u32| {
        let cdj = serde_json::json!({
            "type": "webauthn.get",
            "challenge": chal,
            "origin": origin,
        })
        .to_string();
        let mut auth_data = Vec::new();
        auth_data.extend_from_slice(&Sha256::digest(rp_id_for_hash.as_bytes()));
        auth_data.push(0x01);
        auth_data.extend_from_slice(&sign_count.to_be_bytes());
        let mut msg = Vec::new();
        msg.extend_from_slice(&auth_data);
        msg.extend_from_slice(&Sha256::digest(cdj.as_bytes()));
        let sig: p256::ecdsa::Signature = signing_key.sign(&msg);
        serde_json::json!({
            "preauthToken": preauth_wa,
            "challenge": chal,
            "credentialId": cred_b64,
            "clientDataJson": cdj,
            "authenticatorData": hex::encode(&auth_data),
            "signature": hex::encode(sig.to_der().as_bytes()),
        })
        .to_string()
    };

    // 10c. Authentication with untrusted browser origin (http://localhost:5173) MUST fail with 401 and NO Set-Cookie
    let auth_chal_lh = get_auth_challenge();
    let bad_auth_body = build_auth_payload(&auth_chal_lh, "http://localhost:5173", "corp.example.com", 1);
    let bad_auth_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/webauthn/login/verify HTTP/1.1\r\nHost: api.corp.example.com\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            bad_auth_body.len(),
            bad_auth_body
        ),
    );
    let (ba_st, ba_hdrs, _) = split_http_response(&bad_auth_raw);
    assert_eq!(ba_st, "HTTP/1.1 401 Unauthorized");
    assert!(find_header_values(&ba_hdrs, "set-cookie").is_empty());

    // 12a. Authentication with wrong rpIdHash ("merchantos.local") MUST fail with 401 and NO Set-Cookie
    let auth_chal_wrong_rp = get_auth_challenge();
    let wrong_rp_auth_body = build_auth_payload(
        &auth_chal_wrong_rp,
        "https://admin.corp.example.com",
        "merchantos.local",
        1,
    );
    let wrong_rp_auth_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/webauthn/login/verify HTTP/1.1\r\nHost: api.corp.example.com\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            wrong_rp_auth_body.len(),
            wrong_rp_auth_body
        ),
    );
    let (wr_st, wr_hdrs, _) = split_http_response(&wrong_rp_auth_raw);
    assert_eq!(wr_st, "HTTP/1.1 401 Unauthorized");
    assert!(find_header_values(&wr_hdrs, "set-cookie").is_empty());

    // 12b. Authentication with configured RP ID ("corp.example.com") + configured origin SUCCEEDS and issues cookie!
    let auth_chal_ok = get_auth_challenge();
    let ok_auth_body = build_auth_payload(
        &auth_chal_ok,
        "https://admin.corp.example.com",
        "corp.example.com",
        1,
    );
    let ok_auth_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/webauthn/login/verify HTTP/1.1\r\nHost: api.corp.example.com\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            ok_auth_body.len(),
            ok_auth_body
        ),
    );
    let (ok_st, ok_hdrs, ok_json) = split_http_response(&ok_auth_raw);
    assert_eq!(ok_st, "HTTP/1.1 200 OK");
    let ok_cookies = find_header_values(&ok_hdrs, "set-cookie");
    assert_eq!(ok_cookies.len(), 1);
    assert!(ok_cookies[0].starts_with("__Host-cc_admin_session=tok_admin_"));
    assert!(!ok_json.contains("tok_admin_"));

    server.stop();
}

// ================================================================================================
// 12. AUD-H3 — HTTP STEP 1 RECOVERY TOKEN HASHING & CONFIDENTIALITY VERIFICATION
// ================================================================================================

#[test]
fn test_http_aud_h3_recovery_token_hashed_in_sqlite_and_never_leaks_hash_over_http() {
    let mut config = CloudConfig::default();
    config.allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    config.webauthn_rp_id = "merchantos.local".to_string();
    config.webauthn_allowed_origins = vec!["https://admin.merchantos.local".to_string()];
    let (server, port, db) = spawn_test_server(Some(config));
    let _ = seed_platform_admin_with_totp_for_http(&db);

    let recov_code = "MOS-RC-AUDH3-HTTP-VERI-TEST";
    db.with_connection(|conn| {
        let admin_service = ControlCenterService::new();
        let rc_hash = desktop_lib::cloud::crypto::hash_recovery_code(recov_code);
        admin_service
            .repo()
            .insert_recovery_codes(conn, "padmin_http_1", &[rc_hash])
            .unwrap();
        Ok(())
    })
    .unwrap();

    // 1. POST /api/v1/admin/auth/recovery/verify -> returns raw recoveryToken ONLY, never its hash
    let verify_body = serde_json::json!({
        "username": "superadmin",
        "recoveryCode": recov_code,
    })
    .to_string();
    let verify_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/recovery/verify HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            verify_body.len(),
            verify_body
        ),
    );
    let (v_st, v_hdrs, v_json) = split_http_response(&verify_raw);
    assert_eq!(v_st, "HTTP/1.1 200 OK");
    assert!(find_header_values(&v_hdrs, "set-cookie").is_empty());

    let parsed_v: serde_json::Value = serde_json::from_str(v_json).unwrap();
    let raw_recov_tok = parsed_v["data"]["recoveryToken"]
        .as_str()
        .expect("Step 1 must return recoveryToken")
        .to_string();
    assert!(raw_recov_tok.starts_with("tok_recov_"));
    let expected_hash = desktop_lib::cloud::crypto::hash_cloud_token(&raw_recov_tok);

    // HTTP JSON response must NEVER expose the SHA-256 hash
    assert!(!v_json.contains(&expected_hash));

    // Verify query redaction scrubs recovery token if ever placed in URL
    let redacted = redact_sensitive_query_params(&format!(
        "/api/v1/admin/auth/recovery/complete?recoveryToken={}",
        raw_recov_tok
    ));
    assert!(!redacted.contains(&raw_recov_tok));
    assert!(redacted.contains("[REDACTED]"));

    // 2. Inspect SQLite directly: raw token MUST NOT be persisted; SHA-256 hash MUST be stored
    db.with_connection(|conn| {
        let stored: String = conn
            .query_row(
                "SELECT challenge_token FROM platform_admin_auth_challenges
                 WHERE challenge_type = 'RECOVERY' AND admin_id = 'padmin_http_1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stored, expected_hash);
        assert_ne!(stored, raw_recov_tok);
        Ok(())
    })
    .unwrap();

    // 3. Submitting the raw SHA-256 hash over HTTP MUST fail (401) and not leak hash/token
    let hash_as_tok_body = serde_json::json!({
        "recoveryToken": expected_hash,
        "newPassword": "AttackerNewPassword123!",
    })
    .to_string();
    let hash_as_tok_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/recovery/complete HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            hash_as_tok_body.len(),
            hash_as_tok_body
        ),
    );
    let (ht_st, _, ht_json) = split_http_response(&hash_as_tok_raw);
    assert_eq!(ht_st, "HTTP/1.1 401 Unauthorized");
    assert!(!ht_json.contains(&expected_hash));
    assert!(!ht_json.contains(&raw_recov_tok));

    // 4. Submitting the valid raw recovery token over HTTP completes Step 2 without exposing hashes
    let comp_body = serde_json::json!({
        "recoveryToken": raw_recov_tok,
        "newPassword": "HttpAudH3NewPassword123!",
    })
    .to_string();
    let comp_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/recovery/complete HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            comp_body.len(),
            comp_body
        ),
    );
    let (c_st, c_hdrs, c_json) = split_http_response(&comp_raw);
    assert_eq!(c_st, "HTTP/1.1 200 OK");
    assert!(find_header_values(&c_hdrs, "set-cookie").is_empty());
    assert!(!c_json.contains(&raw_recov_tok));
    assert!(!c_json.contains(&expected_hash));
    let parsed_c: serde_json::Value = serde_json::from_str(c_json).unwrap();
    let recov_mfa_tok = parsed_c["data"]["recoveryMfaToken"].as_str().unwrap();
    let recov_mfa_hash = desktop_lib::cloud::crypto::hash_cloud_token(recov_mfa_tok);
    assert!(!c_json.contains(&recov_mfa_hash));

    // Verify Step 1 challenge is now consumed (is_used = 1) in SQLite and replay fails with 401
    db.with_connection(|conn| {
        let is_used: i64 = conn
            .query_row(
                "SELECT is_used FROM platform_admin_auth_challenges WHERE challenge_token = ?1",
                rusqlite::params![&expected_hash],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(is_used, 1);
        Ok(())
    })
    .unwrap();

    let replay_raw = send_raw_http(
        port,
        &format!(
            "POST /api/v1/admin/auth/recovery/complete HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            comp_body.len(),
            comp_body
        ),
    );
    assert_eq!(split_http_response(&replay_raw).0, "HTTP/1.1 401 Unauthorized");

    server.stop();
}

#[test]
fn test_aud_m4_cors_preflight_and_csrf_server_integration() {
    let mut config = CloudConfig::default();
    config.allowed_origins = vec![
        "https://control.merchantos.example.com".to_string(),
        "http://localhost:5173".to_string(),
    ];
    let (server, port, _) = spawn_test_server(Some(config));

    // 1. OPTIONS preflight with allowed origin returns credentials, methods, max-age, and all required headers
    let options_req = "OPTIONS /api/v1/admin/auth/login HTTP/1.1\r\nHost: localhost\r\nOrigin: https://control.merchantos.example.com\r\nAccess-Control-Request-Method: POST\r\nAccess-Control-Request-Headers: Content-Type, X-Requested-With, X-CSRF-Token\r\nConnection: close\r\n\r\n";
    let options_resp = send_raw_http(port, options_req);
    assert!(options_resp.starts_with("HTTP/1.1 204 No Content"), "Preflight must return 204: {}", options_resp);
    assert!(options_resp.contains("Access-Control-Allow-Origin: https://control.merchantos.example.com"));
    assert!(options_resp.contains("Access-Control-Allow-Credentials: true"));
    assert!(options_resp.contains("Access-Control-Allow-Methods: GET, POST, PUT, PATCH, DELETE, OPTIONS"));
    assert!(options_resp.contains("Access-Control-Allow-Headers: Authorization, Content-Type, X-Request-ID, X-Requested-With, X-CSRF-Token"));
    assert!(options_resp.contains("Access-Control-Max-Age: 86400"));
    assert!(options_resp.contains("Vary: Origin"));

    // 2. In Test environment, OPTIONS preflight with unlisted origin returns 204 with NO allow headers
    let evil_options_req = "OPTIONS /api/v1/admin/auth/login HTTP/1.1\r\nHost: localhost\r\nOrigin: https://evil.attacker.com\r\nConnection: close\r\n\r\n";
    let evil_options_resp = send_raw_http(port, evil_options_req);
    assert!(evil_options_resp.starts_with("HTTP/1.1 204 No Content"));
    assert!(!evil_options_resp.contains("Access-Control-Allow-Origin"));
    assert!(!evil_options_resp.contains("Access-Control-Allow-Credentials"));

    // 3. Normal API response with CORS origin returns Vary: Origin and Access-Control-Allow-Credentials: true
    let health_req = "GET /health/live HTTP/1.1\r\nHost: localhost\r\nOrigin: https://control.merchantos.example.com\r\nConnection: close\r\n\r\n";
    let health_resp = send_raw_http(port, health_req);
    assert!(health_resp.contains("200 OK"));
    assert!(health_resp.contains("Access-Control-Allow-Origin: https://control.merchantos.example.com"));
    assert!(health_resp.contains("Access-Control-Allow-Credentials: true"));
    assert!(health_resp.contains("Vary: Origin"));

    server.stop();
}

#[test]
fn test_aud_m4_production_cors_preflight_unapproved_origin_rejected() {
    let mut config = build_valid_prod_config();
    config.host = "127.0.0.1".to_string();
    config.allowed_origins = vec!["https://control.merchantos.example.com".to_string()];
    config.webauthn_rp_id = "merchantos.example.com".to_string();
    config.webauthn_allowed_origins = vec!["https://control.merchantos.example.com".to_string()];
    let (server, port, _) = spawn_test_server(Some(config));

    // OPTIONS preflight with unapproved origin in Production returns 403 Forbidden
    let evil_req = "OPTIONS /api/v1/admin/auth/login HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://evil.attacker.com\r\nConnection: close\r\n\r\n";
    let evil_resp = send_raw_http(port, evil_req);
    assert!(evil_resp.starts_with("HTTP/1.1 403 Forbidden"), "Production must return 403 for unapproved origin OPTIONS: {}", evil_resp);
    assert!(evil_resp.contains("CORS_FORBIDDEN"));

    server.stop();
}

#[test]
fn test_aud_m4_dev_and_test_cors_rejects_arbitrary_origins() {
    let mut config = CloudConfig::default();
    config.allowed_origins = vec!["http://localhost:5173".to_string()];
    let (server, port, _) = spawn_test_server(Some(config));

    // 1. Unlisted origin receives NO Access-Control-Allow-* headers on OPTIONS preflight
    let evil_options = send_raw_http(
        port,
        "OPTIONS /api/v1/admin/auth/login HTTP/1.1\r\nHost: localhost\r\nOrigin: http://evil.attacker.com\r\nConnection: close\r\n\r\n",
    );
    assert!(evil_options.starts_with("HTTP/1.1 204 No Content"));
    assert!(!evil_options.contains("Access-Control-Allow-Origin"));
    assert!(!evil_options.contains("Access-Control-Allow-Credentials"));

    // 2. Unlisted origin receives NO Access-Control-Allow-* headers on normal GET
    let evil_get = send_raw_http(
        port,
        "GET /health/live HTTP/1.1\r\nHost: localhost\r\nOrigin: http://evil.attacker.com\r\nConnection: close\r\n\r\n",
    );
    assert!(evil_get.contains("200 OK"));
    assert!(!evil_get.contains("Access-Control-Allow-Origin"));
    assert!(!evil_get.contains("Access-Control-Allow-Credentials"));

    // 3. Listed origin receives explicit Access-Control-Allow-* headers
    let good_get = send_raw_http(
        port,
        "GET /health/live HTTP/1.1\r\nHost: localhost\r\nOrigin: http://localhost:5173\r\nConnection: close\r\n\r\n",
    );
    assert!(good_get.contains("200 OK"));
    assert!(good_get.contains("Access-Control-Allow-Origin: http://localhost:5173"));
    assert!(good_get.contains("Access-Control-Allow-Credentials: true"));
    assert!(good_get.contains("Vary: Origin"));

    server.stop();
}

#[test]
fn test_aud_m4_cookie_authenticated_get_protected_from_unlisted_origin() {
    use desktop_lib::control_center::totp::{
        base32_decode, compute_totp_code_at_timestep, now_epoch_secs,
    };

    let mut config = CloudConfig::default();
    config.allowed_origins = vec!["http://localhost:5173".to_string()];
    config.webauthn_rp_id = "localhost".to_string();
    config.webauthn_allowed_origins = vec!["http://localhost:5173".to_string()];
    let (server, port, db) = spawn_test_server(Some(config));
    let totp_secret = seed_platform_admin_with_totp_for_http(&db);

    // 1. Authenticate admin through Stage A and Stage B
    let login_body = serde_json::json!({
        "username": "superadmin",
        "password": "SecureAdminPassword123!",
    })
    .to_string();
    let login_req = format!(
        "POST /api/v1/admin/auth/login HTTP/1.1\r\nHost: localhost\r\nOrigin: http://localhost:5173\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        login_body.len(),
        login_body
    );
    let raw_login = send_raw_http(port, &login_req);
    let (_, _, preauth_json) = split_http_response(&raw_login);
    let parsed_preauth: serde_json::Value = serde_json::from_str(preauth_json).unwrap();
    let preauth_token = parsed_preauth["data"]["preauthToken"].as_str().unwrap();

    let secret_bytes = base32_decode(&totp_secret).unwrap();
    let totp_code = compute_totp_code_at_timestep(&secret_bytes, now_epoch_secs() / 30, 6).unwrap();
    let mfa_body = serde_json::json!({
        "preauthToken": preauth_token,
        "code": totp_code,
    })
    .to_string();
    let mfa_req = format!(
        "POST /api/v1/admin/auth/totp/login HTTP/1.1\r\nHost: localhost\r\nOrigin: http://localhost:5173\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        mfa_body.len(),
        mfa_body
    );
    let raw_mfa = send_raw_http(port, &mfa_req);
    let (_, headers, _) = split_http_response(&raw_mfa);
    let set_cookies = find_header_values(&headers, "set-cookie");
    let session_token = desktop_lib::control_center::csrf::parse_session_cookie(set_cookies[0]).unwrap();

    // 2. Cookie-authenticated GET from UNLISTED origin (e.g. cross-origin attack from evil-attacker.com)
    // Server processes the authenticated request, but MUST NOT include CORS allow headers
    let evil_req = format!(
        "GET /api/v1/admin/auth/session HTTP/1.1\r\nHost: localhost\r\nOrigin: http://evil-attacker.com\r\nCookie: __Host-cc_admin_session={}\r\nConnection: close\r\n\r\n",
        session_token
    );
    let evil_resp = send_raw_http(port, &evil_req);
    let (evil_status, evil_headers, _) = split_http_response(&evil_resp);
    assert_eq!(evil_status, "HTTP/1.1 200 OK");
    assert!(
        find_header_values(&evil_headers, "access-control-allow-origin").is_empty(),
        "Must NOT allow unlisted origin cross-origin read: {}",
        evil_resp
    );
    assert!(
        find_header_values(&evil_headers, "access-control-allow-credentials").is_empty(),
        "Must NOT allow credentials for unlisted origin: {}",
        evil_resp
    );

    // 3. Cookie-authenticated GET from LISTED origin
    let good_req = format!(
        "GET /api/v1/admin/auth/session HTTP/1.1\r\nHost: localhost\r\nOrigin: http://localhost:5173\r\nCookie: __Host-cc_admin_session={}\r\nConnection: close\r\n\r\n",
        session_token
    );
    let good_resp = send_raw_http(port, &good_req);
    let (good_status, good_headers, _) = split_http_response(&good_resp);
    assert_eq!(good_status, "HTTP/1.1 200 OK");
    assert_eq!(
        find_header_values(&good_headers, "access-control-allow-origin"),
        vec!["http://localhost:5173"]
    );
    assert_eq!(
        find_header_values(&good_headers, "access-control-allow-credentials"),
        vec!["true"]
    );

    server.stop();
}
