use crate::cloud::api::CloudApiRouter;
use crate::cloud::config::{CloudConfig, Environment};
use crate::cloud::db::CloudDatabaseManager;
use crate::cloud::models::{CloudApiRequest, CloudApiResponse};
use crate::cloud::service::CloudService;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static REQUEST_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Standalone, production-grade HTTP/1.1 server for Merchant OS Cloud Services.
///
/// Runs independently of the Tauri desktop UI.
/// Provides HTTP routing, request limits, CORS enforcement, correlation IDs,
/// health/readiness endpoints, structured redacted logging, and graceful shutdown.
pub struct CloudHttpServer {
    config: CloudConfig,
    db: Arc<CloudDatabaseManager>,
    service: CloudService,
    is_running: Arc<AtomicBool>,
    start_time: Instant,
}

impl CloudHttpServer {
    pub fn new(config: CloudConfig, db: Arc<CloudDatabaseManager>) -> Self {
        Self {
            config,
            db,
            service: CloudService::new(),
            is_running: Arc::new(AtomicBool::new(false)),
            start_time: Instant::now(),
        }
    }

    pub fn is_running(&self) -> bool {
        self.is_running.load(Ordering::SeqCst)
    }

    pub fn shutdown_handle(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.is_running)
    }

    /// Stops the server gracefully.
    pub fn stop(&self) {
        if self.is_running.swap(false, Ordering::SeqCst) {
            println!("[CloudServer] Shutdown signal initiated. Stopping listener...");
            // Wake up blocking accept() call by connecting a dummy probe stream to own port
            let addr = format!("{}:{}", self.config.host, self.config.port);
            let _ = TcpStream::connect_timeout(
                &addr.parse().unwrap_or_else(|_| SocketAddr::from(([127, 0, 0, 1], self.config.port))),
                Duration::from_millis(200),
            );
        }
    }

    /// Starts the server and listens for incoming connections.
    /// Blocks until `stop()` is called or shutdown signal is received.
    pub fn start(&self) -> Result<(), String> {
        // Fail closed at startup if configuration (including WebAuthn RP ID/origins) is invalid
        self.config.validate().map_err(|e| e.to_string())?;

        let bind_addr = format!("{}:{}", self.config.host, self.config.port);
        let listener = TcpListener::bind(&bind_addr).map_err(|e| {
            format!("Failed to bind Cloud HTTP server to {}: {}", bind_addr, e)
        })?;

        // Configure listener non-blocking timeout if possible or keep standard
        self.is_running.store(true, Ordering::SeqCst);
        println!(
            "[CloudServer] Merchant OS Cloud Service listening on http://{} ({})",
            bind_addr, self.config.environment
        );
        println!("[CloudServer] Active configuration: {}", self.config.safe_summary());

        while self.is_running.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, peer_addr)) => {
                    if !self.is_running.load(Ordering::SeqCst) {
                        break;
                    }
                    let db = Arc::clone(&self.db);
                    let service = self.service.clone();
                    let config = self.config.clone();
                    let start_time = self.start_time;

                    std::thread::spawn(move || {
                        Self::handle_connection(stream, peer_addr, config, db, service, start_time);
                    });
                }
                Err(e) => {
                    if self.is_running.load(Ordering::SeqCst) {
                        eprintln!("[CloudServer] Accept error: {}", e);
                    }
                }
            }
        }

        println!("[CloudServer] Merchant OS Cloud Service listener terminated gracefully.");
        Ok(())
    }

    /// Handles a single TCP connection and processes the HTTP request.
    fn handle_connection(
        mut stream: TcpStream,
        peer_addr: SocketAddr,
        config: CloudConfig,
        db: Arc<CloudDatabaseManager>,
        service: CloudService,
        server_start: Instant,
    ) {
        let req_start = Instant::now();

        // 1. Configure socket read and write timeouts
        let timeout = Duration::from_millis(config.request_timeout_ms);
        let _ = stream.set_read_timeout(Some(timeout));
        let _ = stream.set_write_timeout(Some(timeout));

        // 2. Read and parse HTTP request
        let mut buffer = Vec::new();
        let mut temp_buf = [0u8; 4096];
        let mut headers_parsed = false;
        let mut content_length: usize = 0;
        let mut header_bytes_len = 0;

        loop {
            match stream.read(&mut temp_buf) {
                Ok(0) => break, // Connection closed by client
                Ok(n) => {
                    buffer.extend_from_slice(&temp_buf[..n]);

                    // Check if headers are fully received
                    if !headers_parsed {
                        if let Some(pos) = find_subsequence(&buffer, b"\r\n\r\n") {
                            headers_parsed = true;
                            header_bytes_len = pos + 4;

                            // Inspect and validate headers according to HTTP/1.1 specifications
                            match inspect_headers(&buffer[..pos]) {
                                Ok(inspection) => {
                                    content_length = inspection.content_length;

                                    // Enforce request size limit
                                    if content_length > config.max_request_body_size_bytes {
                                        let correlation_id = generate_correlation_id();
                                        let resp_body = serde_json::json!({
                                            "error": {
                                                "code": "PAYLOAD_TOO_LARGE",
                                                "message": format!(
                                                    "Request payload of {} bytes exceeds configured limit of {} bytes",
                                                    content_length, config.max_request_body_size_bytes
                                                ),
                                                "status": 413,
                                                "correlationId": correlation_id
                                            }
                                        });
                                        let resp = build_http_response(413, "Payload Too Large", &resp_body.to_string(), &correlation_id, None);
                                        let _ = stream.write_all(resp.as_bytes());
                                        let _ = stream.flush();
                                        drain_stream(&mut stream);
                                        return;
                                    }
                                }
                                Err((status, code, msg)) => {
                                    let correlation_id = generate_correlation_id();
                                    let resp_body = serde_json::json!({
                                        "error": {
                                            "code": code,
                                            "message": msg,
                                            "status": status,
                                            "correlationId": correlation_id
                                        }
                                    });
                                    let resp = build_http_response(status, http_status_reason(status), &resp_body.to_string(), &correlation_id, None);
                                    let _ = stream.write_all(resp.as_bytes());
                                    let _ = stream.flush();
                                    drain_stream(&mut stream);
                                    return;
                                }
                            }
                        }
                    }

                    // Check total buffer size protection
                    if buffer.len() > config.max_request_body_size_bytes + 16384 {
                        let correlation_id = generate_correlation_id();
                        let resp_body = serde_json::json!({
                            "error": {
                                "code": "PAYLOAD_TOO_LARGE",
                                "message": "Request size exceeded maximum server allowance",
                                "status": 413,
                                "correlationId": correlation_id
                            }
                        });
                        let resp = build_http_response(413, "Payload Too Large", &resp_body.to_string(), &correlation_id, None);
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                        drain_stream(&mut stream);
                        return;
                    }

                    // If headers parsed and full body received, stop reading
                    if headers_parsed && buffer.len() >= header_bytes_len + content_length {
                        break;
                    }
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => {
                    let correlation_id = generate_correlation_id();
                    let resp_body = serde_json::json!({
                        "error": {
                            "code": "REQUEST_TIMEOUT",
                            "message": "Connection timed out while reading request",
                            "status": 408,
                            "correlationId": correlation_id
                        }
                    });
                    let resp = build_http_response(408, "Request Timeout", &resp_body.to_string(), &correlation_id, None);
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                    return;
                }
                Err(_) => return,
            }
        }

        if buffer.is_empty() {
            return;
        }

        // 3. Parse HTTP request line and headers
        let (request_line, headers, body_str) = parse_raw_http(&buffer, content_length);
        let parts: Vec<&str> = request_line.split_whitespace().collect();
        if parts.len() < 2 || parts.len() > 3 {
            let correlation_id = generate_correlation_id();
            let resp = build_http_response(400, "Bad Request", r#"{"error":{"code":"BAD_REQUEST","message":"Malformed HTTP request line","status":400}}"#, &correlation_id, None);
            let _ = stream.write_all(resp.as_bytes());
            return;
        }

        let method = parts[0].to_uppercase();
        let path = parts[1];

        if path.chars().any(|c| c.is_ascii_control()) {
            let correlation_id = generate_correlation_id();
            let resp = build_http_response(400, "Bad Request", r#"{"error":{"code":"BAD_REQUEST","message":"Request path contains illegal control characters","status":400}}"#, &correlation_id, None);
            let _ = stream.write_all(resp.as_bytes());
            return;
        }

        // 4. Extract Correlation ID with strict sanitization (prevents HTTP response splitting / CRLF injection)
        let correlation_id = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("x-request-id"))
            .and_then(|(_, v)| sanitize_request_id(v))
            .unwrap_or_else(generate_correlation_id);

        // 5. Extract Client IP with trusted proxy check & IP character sanitization
        let is_trusted_peer = config.trusted_proxies.iter().any(|p| p == &peer_addr.ip().to_string());
        let client_ip = if is_trusted_peer {
            headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("x-forwarded-for"))
                .and_then(|(_, v)| v.split(',').next().map(|s| s.trim()))
                .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == ':'))
                .map(|s| s.to_string())
                .unwrap_or_else(|| peer_addr.ip().to_string())
        } else {
            peer_addr.ip().to_string()
        };

        // 6. CORS Validation
        let origin = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("origin"))
            .map(|(_, v)| v.trim().to_string());

        let cors_allowed_origin = check_cors(&config, origin.as_deref());

        // If Origin is present but prohibited in production, immediately reject all methods (including OPTIONS)
        if config.environment == Environment::Production && origin.is_some() && cors_allowed_origin.is_none() {
            let resp_body = serde_json::json!({
                "error": {
                    "code": "CORS_FORBIDDEN",
                    "message": "Origin not permitted by server policy",
                    "status": 403,
                    "correlationId": correlation_id
                }
            });
            let resp = build_http_response(403, "Forbidden", &resp_body.to_string(), &correlation_id, None);
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
            log_request(&client_ip, &method, path, 403, req_start.elapsed());
            return;
        }

        // Handle CORS Preflight OPTIONS
        if method == "OPTIONS" {
            let mut cors_headers = String::new();
            if let Some(allowed) = &cors_allowed_origin {
                cors_headers.push_str(&format!(
                    "Access-Control-Allow-Origin: {}\r\nAccess-Control-Allow-Methods: GET, POST, PUT, PATCH, DELETE, OPTIONS\r\nAccess-Control-Allow-Headers: Authorization, Content-Type, X-Request-ID, X-Requested-With, X-CSRF-Token\r\nAccess-Control-Allow-Credentials: true\r\nAccess-Control-Max-Age: 86400\r\nVary: Origin\r\n",
                    allowed
                ));
            }
            let resp = format!(
                "HTTP/1.1 204 No Content\r\nX-Request-ID: {}\r\n{}Content-Length: 0\r\nConnection: close\r\n\r\n",
                correlation_id, cors_headers
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
            log_request(&client_ip, &method, path, 204, req_start.elapsed());
            return;
        }

        // 7. Route Operational Endpoints
        let clean_path = path.split('?').next().unwrap_or(path).trim_end_matches('/');

        match (method.as_str(), clean_path) {
            ("GET", "/health/live") | ("GET", "/healthz") => {
                let uptime = server_start.elapsed().as_secs();
                let body = serde_json::json!({
                    "status": "LIVE",
                    "uptimeSeconds": uptime,
                    "environment": config.environment.as_str(),
                    "timestamp": current_iso_time()
                });
                let resp = build_http_response(200, "OK", &body.to_string(), &correlation_id, cors_allowed_origin.as_deref());
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
                log_request(&client_ip, &method, path, 200, req_start.elapsed());
                return;
            }

            ("GET", "/health/ready") => {
                let is_ready = db.check_readiness();
                let uptime = server_start.elapsed().as_secs();

                match is_ready {
                    Ok(true) => {
                        let body = serde_json::json!({
                            "status": "READY",
                            "database": "CONNECTED",
                            "uptimeSeconds": uptime,
                            "timestamp": current_iso_time()
                        });
                        let resp = build_http_response(200, "OK", &body.to_string(), &correlation_id, cors_allowed_origin.as_deref());
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                        log_request(&client_ip, &method, path, 200, req_start.elapsed());
                    }
                    _ => {
                        let body = serde_json::json!({
                            "status": "NOT_READY",
                            "database": "DISCONNECTED",
                            "error": "Database connectivity failed",
                            "uptimeSeconds": uptime,
                            "timestamp": current_iso_time()
                        });
                        let resp = build_http_response(503, "Service Unavailable", &body.to_string(), &correlation_id, cors_allowed_origin.as_deref());
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                        log_request(&client_ip, &method, path, 503, req_start.elapsed());
                    }
                }
                return;
            }

            ("GET", "/api/v1/health") => {
                let uptime = server_start.elapsed().as_secs();
                let body = serde_json::json!({
                    "status": "HEALTHY",
                    "service": "merchant-os-cloud",
                    "version": "0.1.0",
                    "build": "BUILD_07",
                    "environment": config.environment.as_str(),
                    "uptimeSeconds": uptime
                });
                let resp = build_http_response(200, "OK", &body.to_string(), &correlation_id, cors_allowed_origin.as_deref());
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
                log_request(&client_ip, &method, path, 200, req_start.elapsed());
                return;
            }

            _ => {}
        }

        // 8. Dispatch Core Cloud API Endpoints
        let (auth_header, is_cookie_auth) = if let Some((_, v)) = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("authorization")) {
            (Some(v.clone()), false)
        } else if let Some((_, v)) = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("x-hub-signature-256")) {
            (Some(v.clone()), false)
        } else if let Some((_, v)) = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("cookie")) {
            if let Some(tok) = crate::control_center::csrf::parse_session_cookie(v) {
                (Some(format!("Bearer {}", tok)), true)
            } else {
                (None, false)
            }
        } else {
            (None, false)
        };

        // If authenticated via cookie for admin state-changing endpoints, enforce strict CSRF & Origin
        if is_cookie_auth && clean_path.starts_with("/api/v1/admin") {
            let allowed_origins = config.allowed_origins.clone();
            if let Err(csrf_err) = crate::control_center::csrf::validate_cookie_csrf_and_origin(
                &method,
                true,
                &headers,
                &allowed_origins,
            ) {
                let err_resp = CloudApiResponse::err(403, "FORBIDDEN", &csrf_err.to_string());
                let resp = build_http_response_with_type(
                    err_resp.status_code,
                    http_status_reason(err_resp.status_code),
                    &serde_json::to_string(&err_resp).unwrap_or_default(),
                    "application/json",
                    &correlation_id,
                    cors_allowed_origin.as_deref(),
                    &[],
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
                log_request(&client_ip, &method, path, err_resp.status_code, req_start.elapsed());
                return;
            }
        }

        let parsed_json_body = if !body_str.trim().is_empty() {
            match serde_json::from_str::<serde_json::Value>(&body_str) {
                Ok(v) => Some(v),
                Err(e) => {
                    let msg = if clean_path.starts_with("/api/v1/admin") {
                        "Malformed JSON payload".to_string()
                    } else {
                        format!("Malformed JSON payload: {}", e)
                    };
                    let err_resp = CloudApiResponse::err(400, "BAD_REQUEST", &msg);
                    let resp = build_http_response(
                        err_resp.status_code,
                        http_status_reason(err_resp.status_code),
                        &serde_json::to_string(&err_resp).unwrap_or_default(),
                        &correlation_id,
                        cors_allowed_origin.as_deref(),
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                    log_request(&client_ip, &method, path, err_resp.status_code, req_start.elapsed());
                    return;
                }
            }
        } else {
            None
        };

        let cloud_req = CloudApiRequest {
            method: method.clone(),
            path: path.to_string(),
            token: auth_header,
            body: parsed_json_body,
            client_ip: Some(client_ip.clone()),
        };

        let mut api_resp: Option<CloudApiResponse> = None;
        let db_res = db.with_connection(|conn| {
            api_resp = Some(CloudApiRouter::dispatch_with_config(
                conn,
                &service,
                &cloud_req,
                &config,
            ));
            Ok(())
        });

        let final_resp = match db_res {
            Ok(()) => api_resp.unwrap_or_else(|| CloudApiResponse::err(500, "INTERNAL_ERROR", "Unexpected router failure")),
            Err(e) => {
                eprintln!("[CloudServer] Internal database operation failed: {}", e);
                CloudApiResponse::err(503, "DATABASE_ERROR", "Database service temporarily unavailable")
            }
        };

        let status = final_resp.status_code;
        let is_wa_webhook_get = clean_path == "/api/v1/whatsapp/webhook" && method == "GET" && status == 200;
        let resp = if is_wa_webhook_get {
            // Meta WhatsApp webhook verification requires returning the hub.challenge value
            // directly as plain text (text/plain), NOT wrapped in a JSON envelope.
            let challenge_str = final_resp
                .data
                .as_ref()
                .and_then(|v| v.as_str())
                .unwrap_or("");
            build_http_response_with_type(
                status,
                http_status_reason(status),
                challenge_str,
                "text/plain",
                &correlation_id,
                cors_allowed_origin.as_deref(),
                &[],
            )
        } else {
            let body_json = serde_json::to_string(&final_resp).unwrap_or_else(|_| "{}".to_string());
            let cookies = final_resp.all_set_cookies();
            build_http_response_with_cookies(
                status,
                http_status_reason(status),
                &body_json,
                &correlation_id,
                cors_allowed_origin.as_deref(),
                &cookies,
            )
        };

        let _ = stream.write_all(resp.as_bytes());
        let _ = stream.flush();
        log_request(&client_ip, &method, path, status, req_start.elapsed());
    }
}

// ================================================================================================
// HELPER UTILITIES
// ================================================================================================

struct HeaderInspection {
    content_length: usize,
    #[allow(dead_code)]
    has_content_length: bool,
    #[allow(dead_code)]
    has_transfer_encoding: bool,
}

/// Strict inspection and validation of HTTP/1.1 headers.
/// Enforces:
/// - RFC 7230 §3.2.4: No whitespace allowed between header field-name and colon.
/// - RFC 7230 §3.3.2: Rejection of conflicting or non-digit Content-Length headers.
/// - RFC 7230 §3.3.3: Rejection of conflicting Transfer-Encoding and Content-Length (HTTP Request Smuggling defense).
/// - Rejection of unsupported Transfer-Encoding.
/// - Rejection of control characters in header field names and values.
fn inspect_headers(headers_bytes: &[u8]) -> Result<HeaderInspection, (u16, &'static str, &'static str)> {
    let headers_str = match std::str::from_utf8(headers_bytes) {
        Ok(s) => s,
        Err(_) => return Err((400, "BAD_REQUEST", "Headers contain invalid non-UTF8 characters")),
    };

    let mut lines = headers_str.split("\r\n");
    let req_line = lines.next().unwrap_or("");
    let parts: Vec<&str> = req_line.split_whitespace().collect();
    if parts.len() < 2 || parts.len() > 3 {
        return Err((400, "BAD_REQUEST", "Malformed HTTP request line"));
    }
    if parts.len() == 3 && !parts[2].starts_with("HTTP/") {
        return Err((400, "BAD_REQUEST", "Unsupported or malformed HTTP protocol version"));
    }
    let method = parts[0];
    if !method.chars().all(|c| c.is_ascii_uppercase()) {
        return Err((400, "BAD_REQUEST", "Malformed HTTP method"));
    }

    let mut content_lengths: Vec<usize> = Vec::new();
    let mut has_transfer_encoding = false;

    for line in lines {
        if line.is_empty() {
            continue;
        }
        let colon_pos = match line.find(':') {
            Some(p) => p,
            None => return Err((400, "BAD_REQUEST", "Malformed header missing colon")),
        };

        // RFC 7230 §3.2.4: No whitespace allowed before colon
        let field_name = &line[..colon_pos];
        if field_name.ends_with(' ') || field_name.ends_with('\t') {
            return Err((400, "BAD_REQUEST", "Whitespace before colon in header name is forbidden"));
        }
        if !field_name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err((400, "BAD_REQUEST", "Illegal characters in header name"));
        }

        let field_val = line[colon_pos + 1..].trim();
        if field_val.chars().any(|c| c != '\t' && c.is_ascii_control()) {
            return Err((400, "BAD_REQUEST", "Illegal control characters in header value"));
        }

        if field_name.eq_ignore_ascii_case("transfer-encoding") {
            has_transfer_encoding = true;
        }

        if field_name.eq_ignore_ascii_case("content-length") {
            if field_val.is_empty() || !field_val.chars().all(|c| c.is_ascii_digit()) {
                return Err((400, "BAD_REQUEST", "Invalid Content-Length header: must be decimal digits"));
            }
            let parsed: usize = match field_val.parse() {
                Ok(v) => v,
                Err(_) => return Err((400, "BAD_REQUEST", "Content-Length integer overflow or parse error")),
            };
            content_lengths.push(parsed);
        }
    }

    // HTTP Request Smuggling defense: Conflicting Transfer-Encoding & Content-Length
    if has_transfer_encoding && !content_lengths.is_empty() {
        return Err((400, "BAD_REQUEST", "Conflicting Transfer-Encoding and Content-Length headers"));
    }

    // Reject chunked/unsupported Transfer-Encoding
    if has_transfer_encoding {
        return Err((501, "NOT_IMPLEMENTED", "Transfer-Encoding is not supported; use Content-Length"));
    }

    // Enforce consistency if multiple Content-Length headers are present
    if content_lengths.len() > 1 {
        let first = content_lengths[0];
        if content_lengths.iter().any(|&val| val != first) {
            return Err((400, "BAD_REQUEST", "Conflicting multiple Content-Length headers"));
        }
    }

    let cl = content_lengths.first().copied().unwrap_or(0);
    Ok(HeaderInspection {
        content_length: cl,
        has_content_length: !content_lengths.is_empty(),
        has_transfer_encoding,
    })
}

fn check_cors(config: &CloudConfig, origin: Option<&str>) -> Option<String> {
    let orig = origin?;
    let orig_clean = orig.trim().trim_end_matches('/');
    if orig_clean.is_empty() {
        return None;
    }

    if config.allowed_origins.iter().any(|allowed| {
        let allowed_clean = allowed.trim().trim_end_matches('/');
        !allowed_clean.is_empty() && allowed_clean != "*" && allowed_clean.eq_ignore_ascii_case(orig_clean)
    }) {
        Some(orig.to_string())
    } else {
        None
    }
}

fn build_http_response(
    status: u16,
    reason: &str,
    body: &str,
    correlation_id: &str,
    cors_origin: Option<&str>,
) -> String {
    build_http_response_with_type(
        status,
        reason,
        body,
        "application/json",
        correlation_id,
        cors_origin,
        &[],
    )
}

pub fn build_http_response_with_cookies(
    status: u16,
    reason: &str,
    body: &str,
    correlation_id: &str,
    cors_origin: Option<&str>,
    set_cookies: &[&str],
) -> String {
    build_http_response_with_type(
        status,
        reason,
        body,
        "application/json",
        correlation_id,
        cors_origin,
        set_cookies,
    )
}

fn build_http_response_with_type(
    status: u16,
    reason: &str,
    body: &str,
    content_type: &str,
    correlation_id: &str,
    cors_origin: Option<&str>,
    set_cookies: &[&str],
) -> String {
    let mut headers = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nX-Request-ID: {}\r\nConnection: close\r\n",
        status,
        reason,
        content_type,
        body.len(),
        correlation_id
    );

    if let Some(orig) = cors_origin {
        headers.push_str(&format!(
            "Access-Control-Allow-Origin: {}\r\nAccess-Control-Allow-Methods: GET, POST, PUT, PATCH, DELETE, OPTIONS\r\nAccess-Control-Allow-Headers: Authorization, Content-Type, X-Request-ID, X-Requested-With, X-CSRF-Token\r\nAccess-Control-Allow-Credentials: true\r\nVary: Origin\r\n",
            orig
        ));
    }

    for cookie in set_cookies {
        let clean_cookie = cookie.trim();
        if !clean_cookie.is_empty()
            && !clean_cookie
                .chars()
                .any(|c| c == '\r' || c == '\n' || c.is_ascii_control())
        {
            headers.push_str(&format!("Set-Cookie: {}\r\n", clean_cookie));
        }
    }

    headers.push_str("\r\n");
    headers.push_str(body);
    headers
}

fn http_status_reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        413 => "Payload Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        _ => "Unknown",
    }
}

pub fn sanitize_request_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }
    // Strict alphanumeric, hyphen, underscore only — eliminates CRLF / HTTP Response Splitting
    if trimmed.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        Some(trimmed.to_string())
    } else {
        None
    }
}

pub fn sanitize_for_log(s: &str) -> String {
    s.chars()
        .map(|c| if c == '\r' || c == '\n' || c.is_ascii_control() { '_' } else { c })
        .collect()
}

fn generate_correlation_id() -> String {
    let seq = REQUEST_COUNTER.fetch_add(1, Ordering::SeqCst);
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    format!("req_{}_{}", ms, seq)
}

fn current_iso_time() -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    format!("{}_epoch_ms", ms)
}

/// Structured, sanitized logging of incoming requests.
/// Strict redaction of secrets, tokens, passwords and log-injection defense.
fn log_request(client_ip: &str, method: &str, path: &str, status: u16, duration: Duration) {
    let sanitized_ip = sanitize_for_log(client_ip);
    let sanitized_method = sanitize_for_log(method);
    let sanitized_path = sanitize_for_log(&redact_sensitive_query_params(path));
    println!(
        "[CloudServer] {} {} \"{} {}\" {} in {}ms",
        current_iso_time(),
        sanitized_ip,
        sanitized_method,
        sanitized_path,
        status,
        duration.as_millis()
    );
}

pub fn redact_sensitive_query_params(path: &str) -> String {
    if let Some((base, query)) = path.split_once('?') {
        let sanitized_query: Vec<String> = query
            .split('&')
            .map(|pair| {
                if let Some((k, _)) = pair.split_once('=') {
                    let k_lower = k.to_lowercase();
                    if k_lower.contains("token")
                        || k_lower.contains("secret")
                        || k_lower.contains("key")
                        || k_lower.contains("pass")
                        || k_lower.contains("otp")
                        || k_lower.contains("auth")
                        || k_lower.contains("signature")
                        || k_lower.contains("credential")
                        || k_lower.contains("cookie")
                        || k_lower.contains("session")
                        || k_lower.contains("recovery")
                        || k_lower.contains("totp")
                    {
                        format!("{}=[REDACTED]", k)
                    } else {
                        pair.to_string()
                    }
                } else {
                    pair.to_string()
                }
            })
            .collect();
        format!("{}?{}", base, sanitized_query.join("&"))
    } else {
        path.to_string()
    }
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn parse_raw_http(buffer: &[u8], content_length: usize) -> (String, Vec<(String, String)>, String) {
    if let Some(pos) = find_subsequence(buffer, b"\r\n\r\n") {
        let headers_bytes = &buffer[..pos];
        let body_start = pos + 4;
        let body_end = (body_start + content_length).min(buffer.len());
        let body_bytes = &buffer[body_start..body_end];

        let headers_str = String::from_utf8_lossy(headers_bytes);
        let mut lines = headers_str.split("\r\n");

        let request_line = lines.next().unwrap_or("").to_string();
        let mut headers = Vec::new();

        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                headers.push((k.trim().to_string(), v.trim().to_string()));
            }
        }

        let body_str = String::from_utf8_lossy(body_bytes).to_string();
        (request_line, headers, body_str)
    } else {
        ("".to_string(), Vec::new(), "".to_string())
    }
}

/// Drains pending client bytes and shuts down stream gracefully.
/// Prevents TCP RST resets on Windows when client sends payload larger than server limit.
fn drain_stream(stream: &mut TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
    let mut buf = [0u8; 4096];
    let mut total_drained = 0;
    while total_drained < 65536 {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => total_drained += n,
        }
    }
    let _ = stream.shutdown(std::net::Shutdown::Both);
}
