use crate::cloud::config::CloudConfig;
use crate::cloud::models::*;
use crate::cloud::service::CloudService;
use crate::control_center::models::*;
use crate::control_center::service::ControlCenterService;
use crate::sync::models::*;
use crate::sync::service::SyncService;
use rusqlite::Connection;

/// Core Cloud API Router dispatching versioned `/api/v1/` control plane endpoints.
pub struct CloudApiRouter;

impl CloudApiRouter {
    pub fn dispatch(
        conn: &Connection,
        service: &CloudService,
        req: &CloudApiRequest,
    ) -> CloudApiResponse {
        Self::dispatch_with_config(conn, service, req, &CloudConfig::default())
    }

    pub fn dispatch_with_config(
        conn: &Connection,
        service: &CloudService,
        req: &CloudApiRequest,
        config: &CloudConfig,
    ) -> CloudApiResponse {
        let method = req.method.trim().to_uppercase();
        let path = req.path.trim();

        // Normalizing path
        let path_clean = path.split('?').next().unwrap_or(path).trim_end_matches('/');

        // Route administrative endpoints (/api/v1/admin/*)
        if path_clean.starts_with("/api/v1/admin") {
            return Self::dispatch_admin(conn, service, req, path_clean, &method, config);
        }

        match (method.as_str(), path_clean) {
            // ====================================================================================
            // PUBLIC / AUTHENTICATION ENDPOINTS
            // ====================================================================================
            ("POST", "/api/v1/auth/session") => {
                if let Some(body) = &req.body {
                    if let Ok(input) = serde_json::from_value::<CreateCloudSessionInput>(body.clone()) {
                        service.record_audit(
                            conn,
                            &input.merchant_account_id,
                            Some(&input.user_id),
                            Some(&input.device_id),
                            "AUTH_LEGACY_REJECTED",
                            "SESSION",
                            None,
                            Some("ID-only authentication has been eliminated"),
                            None,
                        );
                    }
                }
                CloudApiResponse::err(
                    401,
                    "UNAUTHORIZED",
                    "ID-only authentication has been eliminated. Authenticate using Ed25519 challenge-response via /api/v1/auth/challenge and /api/v1/auth/verify-challenge.",
                )
            }

            ("POST", "/api/v1/auth/logout") => {
                // Token can be supplied in Authorization token field or body
                let token = match &req.token {
                    Some(t) if !t.trim().is_empty() => t.trim().to_string(),
                    _ => {
                        if let Some(b) = &req.body {
                            if let Ok(logout_in) =
                                serde_json::from_value::<CloudLogoutInput>(b.clone())
                            {
                                logout_in.token
                            } else {
                                return CloudApiResponse::err(
                                    401,
                                    "UNAUTHORIZED",
                                    "Missing session token",
                                );
                            }
                        } else {
                            return CloudApiResponse::err(
                                401,
                                "UNAUTHORIZED",
                                "Missing session token",
                            );
                        }
                    }
                };

                let clean_token = Self::extract_bearer_token(&token);
                match service.logout(conn, &clean_token, None) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            ("POST", "/api/v1/bootstrap/claim") => {
                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: ClaimBootstrapInput = match serde_json::from_value(body.clone()) {
                    Ok(i) => i,
                    Err(e) => {
                        return CloudApiResponse::err(
                            400,
                            "BAD_REQUEST",
                            &format!("Malformed payload: {}", e),
                        )
                    }
                };

                match service.claim_bootstrap_device_enrollment(conn, input, None) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            ("POST", "/api/v1/pairing/request") => {
                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: CloudPairingRequestInput = match serde_json::from_value(body.clone()) {
                    Ok(i) => i,
                    Err(e) => {
                        return CloudApiResponse::err(
                            400,
                            "BAD_REQUEST",
                            &format!("Malformed payload: {}", e),
                        )
                    }
                };

                match service.request_device_pairing(conn, input, None) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            ("POST", "/api/v1/pairing/claim") => {
                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: CloudPairingClaimInput = match serde_json::from_value(body.clone()) {
                    Ok(i) => i,
                    Err(e) => {
                        return CloudApiResponse::err(
                            400,
                            "BAD_REQUEST",
                            &format!("Malformed payload: {}", e),
                        )
                    }
                };

                match service.claim_device_pairing(conn, input, None) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            ("POST", "/api/v1/auth/challenge") => {
                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: CloudAuthChallengeRequestInput =
                    match serde_json::from_value(body.clone()) {
                        Ok(i) => i,
                        Err(e) => {
                            return CloudApiResponse::err(
                                400,
                                "BAD_REQUEST",
                                &format!("Malformed payload: {}", e),
                            )
                        }
                    };

                match service.request_auth_challenge(
                    conn,
                    &input.merchant_account_id,
                    &input.device_id,
                    &input.user_id,
                ) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            ("POST", "/api/v1/auth/verify-challenge") => {
                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: CloudVerifyChallengeInput = match serde_json::from_value(body.clone()) {
                    Ok(i) => i,
                    Err(e) => {
                        return CloudApiResponse::err(
                            400,
                            "BAD_REQUEST",
                            &format!("Malformed payload: {}", e),
                        )
                    }
                };

                match service.authenticate_with_challenge(conn, input, None) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            // ====================================================================================
            // AUTHENTICATED / CONTROL PLANE ENDPOINTS
            // ====================================================================================
            ("POST", "/api/v1/pairing/approve") => {
                let ctx = match Self::authenticate_request(conn, service, req) {
                    Ok(ctx) => ctx,
                    Err(err_resp) => return err_resp,
                };

                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: CloudPairingApproveInput = match serde_json::from_value(body.clone()) {
                    Ok(i) => i,
                    Err(e) => {
                        return CloudApiResponse::err(
                            400,
                            "BAD_REQUEST",
                            &format!("Malformed payload: {}", e),
                        )
                    }
                };

                match service.approve_device_pairing(conn, &ctx, input, None) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            ("GET", "/api/v1/me") => {
                let ctx = match Self::authenticate_request(conn, service, req) {
                    Ok(ctx) => ctx,
                    Err(err_resp) => return err_resp,
                };

                match service.get_me(conn, &ctx) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            ("GET", "/api/v1/account") => {
                let ctx = match Self::authenticate_request(conn, service, req) {
                    Ok(ctx) => ctx,
                    Err(err_resp) => return err_resp,
                };

                match service.get_account_overview(conn, &ctx) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            ("GET", "/api/v1/account/businesses") => {
                let ctx = match Self::authenticate_request(conn, service, req) {
                    Ok(ctx) => ctx,
                    Err(err_resp) => return err_resp,
                };

                match service.get_businesses(conn, &ctx) {
                    Ok(res) => CloudApiResponse::ok(CloudBusinessesResponse { businesses: res }),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            ("GET", "/api/v1/account/users") => {
                let ctx = match Self::authenticate_request(conn, service, req) {
                    Ok(ctx) => ctx,
                    Err(err_resp) => return err_resp,
                };

                match service.get_business_users(conn, &ctx) {
                    Ok(res) => CloudApiResponse::ok(CloudUsersResponse { users: res }),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            ("GET", "/api/v1/account/devices") => {
                let ctx = match Self::authenticate_request(conn, service, req) {
                    Ok(ctx) => ctx,
                    Err(err_resp) => return err_resp,
                };

                match service.get_devices(conn, &ctx) {
                    Ok(res) => CloudApiResponse::ok(CloudDevicesResponse { devices: res }),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            ("POST", "/api/v1/account/devices/revoke") => {
                let ctx = match Self::authenticate_request(conn, service, req) {
                    Ok(ctx) => ctx,
                    Err(err_resp) => return err_resp,
                };

                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: CloudRevokeDeviceInput = match serde_json::from_value(body.clone()) {
                    Ok(i) => i,
                    Err(e) => {
                        return CloudApiResponse::err(
                            400,
                            "BAD_REQUEST",
                            &format!("Malformed payload: {}", e),
                        )
                    }
                };

                match service.revoke_device(conn, &ctx, input, None) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            ("POST", "/api/v1/account/users/credential") => {
                let ctx = match Self::authenticate_request(conn, service, req) {
                    Ok(ctx) => ctx,
                    Err(err_resp) => return err_resp,
                };

                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: EnrollUserCredentialInput = match serde_json::from_value(body.clone()) {
                    Ok(i) => i,
                    Err(e) => {
                        return CloudApiResponse::err(
                            400,
                            "BAD_REQUEST",
                            &format!("Malformed payload: {}", e),
                        )
                    }
                };

                match service.enroll_user_credential(conn, &ctx, &input.user_id, &input.password) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            ("POST", "/api/v1/account/password") => {
                let ctx = match Self::authenticate_request(conn, service, req) {
                    Ok(ctx) => ctx,
                    Err(err_resp) => return err_resp,
                };

                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: ChangeUserPasswordInput = match serde_json::from_value(body.clone()) {
                    Ok(i) => i,
                    Err(e) => {
                        return CloudApiResponse::err(
                            400,
                            "BAD_REQUEST",
                            &format!("Malformed payload: {}", e),
                        )
                    }
                };

                match service.change_user_password(
                    conn,
                    &ctx,
                    &input.current_password,
                    &input.new_password,
                ) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            ("GET", "/api/v1/account/subscription") => {
                let ctx = match Self::authenticate_request(conn, service, req) {
                    Ok(ctx) => ctx,
                    Err(err_resp) => return err_resp,
                };

                match service.get_subscription(conn, &ctx) {
                    Ok(res) => {
                        CloudApiResponse::ok(CloudSubscriptionResponse { subscription: res })
                    }
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            // ====================================================================================
            // CLOUD SYNC PROTOCOL ENDPOINTS (BUILD 06C)
            // ====================================================================================
            ("POST", "/api/v1/sync/push") => {
                let ctx = match Self::authenticate_request(conn, service, req) {
                    Ok(ctx) => ctx,
                    Err(err_resp) => return err_resp,
                };

                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: SyncPushRequest = match serde_json::from_value(body.clone()) {
                    Ok(i) => i,
                    Err(e) => {
                        return CloudApiResponse::err(
                            400,
                            "BAD_REQUEST",
                            &format!("Malformed sync push payload: {}", e),
                        )
                    }
                };

                let sync_service = SyncService::new();
                match sync_service.process_push(conn, &ctx, input) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            ("POST", "/api/v1/sync/pull") => {
                let ctx = match Self::authenticate_request(conn, service, req) {
                    Ok(ctx) => ctx,
                    Err(err_resp) => return err_resp,
                };

                let input: SyncPullRequest = if let Some(b) = &req.body {
                    serde_json::from_value(b.clone()).unwrap_or(SyncPullRequest {
                        cursor: 0,
                        limit: None,
                    })
                } else {
                    let cursor = Self::parse_query_param(&req.path, "cursor")
                        .and_then(|c| c.parse().ok())
                        .unwrap_or(0);
                    let limit =
                        Self::parse_query_param(&req.path, "limit").and_then(|l| l.parse().ok());
                    SyncPullRequest { cursor, limit }
                };

                let sync_service = SyncService::new();
                match sync_service.process_pull(conn, &ctx, input.cursor, input.limit) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            ("GET", "/api/v1/sync/pull") => {
                let ctx = match Self::authenticate_request(conn, service, req) {
                    Ok(ctx) => ctx,
                    Err(err_resp) => return err_resp,
                };

                let cursor = Self::parse_query_param(&req.path, "cursor")
                    .and_then(|c| c.parse().ok())
                    .unwrap_or(0);
                let limit =
                    Self::parse_query_param(&req.path, "limit").and_then(|l| l.parse().ok());

                let sync_service = SyncService::new();
                match sync_service.process_pull(conn, &ctx, cursor, limit) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            ("POST", "/api/v1/sync/ack") => {
                let ctx = match Self::authenticate_request(conn, service, req) {
                    Ok(ctx) => ctx,
                    Err(err_resp) => return err_resp,
                };

                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: SyncAckRequest = match serde_json::from_value(body.clone()) {
                    Ok(i) => i,
                    Err(e) => {
                        return CloudApiResponse::err(
                            400,
                            "BAD_REQUEST",
                            &format!("Malformed sync ack payload: {}", e),
                        )
                    }
                };

                let sync_service = SyncService::new();
                match sync_service.process_ack(conn, &ctx, input) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            ("GET", "/api/v1/sync/status") => {
                let ctx = match Self::authenticate_request(conn, service, req) {
                    Ok(ctx) => ctx,
                    Err(err_resp) => return err_resp,
                };

                let sync_service = SyncService::new();
                match sync_service.get_status(conn, &ctx) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.to_string(),
                    ),
                }
            }

            // ====================================================================================
            // WHATSAPP BUSINESS CLOUD API WEBHOOK ENDPOINTS
            // ====================================================================================
            ("GET", "/api/v1/whatsapp/webhook") => {
                let wa_service = crate::whatsapp::WhatsAppService::new();
                let config = match wa_service.get_config(conn) {
                    Ok(c) => c,
                    Err(e) => return CloudApiResponse::err(500, "CONFIG_ERROR", &e.to_string()),
                };

                // Parse query string from req.path
                let query_str = req.path.split_once('?').map(|x| x.1).unwrap_or("");
                let mut mode = None;
                let mut token = None;
                let mut challenge = None;

                for pair in query_str.split('&') {
                    if let Some((k, v)) = pair.split_once('=') {
                        match k {
                            "hub.mode" => mode = Some(v),
                            "hub.verify_token" => token = Some(v),
                            "hub.challenge" => challenge = Some(v),
                            _ => {}
                        }
                    }
                }

                let expected_token = config
                    .webhook_verify_token
                    .as_deref()
                    .unwrap_or("merchant_os_wa_webhook");

                match wa_service.verify_webhook(expected_token, mode, token, challenge) {
                    Ok(ch) => CloudApiResponse::ok(ch),
                    Err(_) => CloudApiResponse::err(403, "FORBIDDEN", "Webhook verification failed"),
                }
            }

            ("POST", "/api/v1/whatsapp/webhook") => {
                let wa_service = crate::whatsapp::WhatsAppService::new();

                // Determine raw body bytes
                let raw_body_bytes = match &req.body {
                    Some(b) => match serde_json::to_vec(b) {
                        Ok(bytes) => bytes,
                        Err(e) => {
                            return CloudApiResponse::err(
                                400,
                                "BAD_REQUEST",
                                &format!("Malformed JSON body: {}", e),
                            )
                        }
                    },
                    None => return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body"),
                };

                // The signature header can be passed in req.token
                let sig_header = req.token.as_deref();

                // Get a default system/operator user_id
                let default_user_id: String = conn
                    .query_row(
                        "SELECT id FROM users ORDER BY created_at ASC LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap_or_else(|_| "system_wa_webhook".to_string());

                match wa_service.process_webhook(conn, &default_user_id, &raw_body_bytes, sig_header) {
                    Ok(resp) => CloudApiResponse::ok(resp),
                    Err(crate::whatsapp::WhatsAppError::OrderingDisabled) => {
                        CloudApiResponse::err(403, "ORDERING_DISABLED", "WhatsApp ordering is disabled")
                    }
                    Err(crate::whatsapp::WhatsAppError::InvalidSignature) => {
                        CloudApiResponse::err(401, "INVALID_SIGNATURE", "Invalid HMAC-SHA256 signature")
                    }
                    Err(e) => CloudApiResponse::err(400, "WEBHOOK_ERROR", &e.to_string()),
                }
            }

            _ => CloudApiResponse::err(
                404,
                "NOT_FOUND",
                &format!("Endpoint {} {} not found", method, path),
            ),
        }
    }

    /// Dispatches platform administrative endpoints under `/api/v1/admin/*`.
    fn dispatch_admin(
        conn: &Connection,
        service: &CloudService,
        req: &CloudApiRequest,
        path_clean: &str,
        method: &str,
        config: &CloudConfig,
    ) -> CloudApiResponse {
        let admin_service = ControlCenterService::new();
        let rp_id = config.webauthn_rp_id.trim();
        let allowed_origins = &config.webauthn_allowed_origins;
        let default_origin = allowed_origins.first().map(|s| s.as_str()).unwrap_or("");
        let client_ip = req.client_ip.as_deref();

        // 1. PUBLIC ADMIN AUTH ENDPOINTS
        match (method, path_clean) {
            ("POST", "/api/v1/admin/auth/login") => {
                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: PlatformAdminLoginInput = match serde_json::from_value(body.clone()) {
                    Ok(i) => i,
                    Err(_) => {
                        return CloudApiResponse::err(
                            400,
                            "BAD_REQUEST",
                            "Malformed authentication request payload",
                        )
                    }
                };

                match admin_service.login(conn, input, client_ip) {
                    Ok(preauth_res) => {
                        // Stage A password verification NEVER issues a full session or Set-Cookie.
                        return CloudApiResponse::ok(preauth_res);
                    }
                    Err(err) => {
                        return CloudApiResponse::err(
                            err.http_status_code(),
                            err.error_code(),
                            &err.safe_http_message(),
                        )
                    }
                }
            }

            ("POST", "/api/v1/admin/auth/logout") => {
                let token = match &req.token {
                    Some(t) if !t.trim().is_empty() => t.trim().to_string(),
                    _ => {
                        if let Some(b) = &req.body {
                            if let Ok(logout_in) =
                                serde_json::from_value::<CloudLogoutInput>(b.clone())
                            {
                                logout_in.token
                            } else {
                                return CloudApiResponse::err(
                                    401,
                                    "UNAUTHORIZED",
                                    "Missing session token",
                                );
                            }
                        } else {
                            return CloudApiResponse::err(
                                401,
                                "UNAUTHORIZED",
                                "Missing session token",
                            );
                        }
                    }
                };

                let clean_token = Self::extract_bearer_token(&token);
                match admin_service.logout(conn, &clean_token, client_ip) {
                    Ok(_) => {
                        let clear_cookie = crate::control_center::csrf::format_clear_session_cookie();
                        return CloudApiResponse::ok_with_cookie(
                            serde_json::json!({ "success": true, "message": "Logged out successfully" }),
                            &clear_cookie,
                        );
                    }
                    Err(err) => {
                        return CloudApiResponse::err(
                            err.http_status_code(),
                            err.error_code(),
                            &err.safe_http_message(),
                        )
                    }
                }
            }

            ("POST", "/api/v1/admin/auth/webauthn/login/challenge") => {
                if config.validate_webauthn().is_err() {
                    return CloudApiResponse::err(
                        500,
                        "INTERNAL_ERROR",
                        "WebAuthn authentication is not validly configured on this server",
                    );
                }

                let preauth_token = req
                    .body
                    .as_ref()
                    .and_then(|b| serde_json::from_value::<WebauthnLoginChallengeInput>(b.clone()).ok())
                    .and_then(|i| i.preauth_token)
                    .unwrap_or_default();

                if preauth_token.trim().is_empty() {
                    return CloudApiResponse::err(
                        401,
                        "UNAUTHORIZED",
                        "Unauthorized: Password verification and a valid pre-authentication token are required before WebAuthn authentication",
                    );
                }

                match admin_service.generate_webauthn_login_challenge(
                    conn,
                    &preauth_token,
                    rp_id,
                    default_origin,
                    client_ip,
                ) {
                    Ok(res) => return CloudApiResponse::ok(res),
                    Err(err) => {
                        return CloudApiResponse::err(
                            err.http_status_code(),
                            err.error_code(),
                            &err.safe_http_message(),
                        )
                    }
                }
            }

            ("POST", "/api/v1/admin/auth/webauthn/login/verify") => {
                if config.validate_webauthn().is_err() {
                    return CloudApiResponse::err(
                        500,
                        "INTERNAL_ERROR",
                        "WebAuthn authentication is not validly configured on this server",
                    );
                }

                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: WebauthnLoginVerifyInput = match serde_json::from_value(body.clone()) {
                    Ok(i) => i,
                    Err(_) => {
                        return CloudApiResponse::err(
                            400,
                            "BAD_REQUEST",
                            "Malformed authentication request payload",
                        )
                    }
                };

                match admin_service.verify_webauthn_login(
                    conn,
                    input,
                    rp_id,
                    allowed_origins,
                    client_ip,
                ) {
                    Ok(res) => {
                        let cookie =
                            crate::control_center::csrf::format_session_cookie(&res.token, 43200);
                        return CloudApiResponse::ok_with_cookie(
                            HttpAdminLoginResponse::from(res),
                            &cookie,
                        );
                    }
                    Err(err) => {
                        return CloudApiResponse::err(
                            err.http_status_code(),
                            err.error_code(),
                            &err.safe_http_message(),
                        )
                    }
                }
            }

            ("POST", "/api/v1/admin/auth/totp/login") => {
                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: TotpLoginInput = match serde_json::from_value(body.clone()) {
                    Ok(i) => i,
                    Err(_) => {
                        return CloudApiResponse::err(
                            400,
                            "BAD_REQUEST",
                            "Malformed authentication request payload",
                        )
                    }
                };

                match admin_service.totp_login(conn, input, client_ip) {
                    Ok(res) => {
                        let cookie =
                            crate::control_center::csrf::format_session_cookie(&res.token, 43200);
                        return CloudApiResponse::ok_with_cookie(
                            HttpAdminLoginResponse::from(res),
                            &cookie,
                        );
                    }
                    Err(err) => {
                        return CloudApiResponse::err(
                            err.http_status_code(),
                            err.error_code(),
                            &err.safe_http_message(),
                        )
                    }
                }
            }

            ("POST", "/api/v1/admin/auth/recovery/verify") => {
                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: RecoveryVerifyInput = match serde_json::from_value(body.clone()) {
                    Ok(i) => i,
                    Err(_) => {
                        return CloudApiResponse::err(
                            400,
                            "BAD_REQUEST",
                            "Malformed authentication request payload",
                        )
                    }
                };

                match admin_service.initiate_recovery(conn, input, client_ip) {
                    Ok(res) => return CloudApiResponse::ok(res),
                    Err(err) => {
                        return CloudApiResponse::err(
                            err.http_status_code(),
                            err.error_code(),
                            &err.safe_http_message(),
                        )
                    }
                }
            }

            ("POST", "/api/v1/admin/auth/recovery/complete") => {
                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: RecoveryCompleteInput = match serde_json::from_value(body.clone()) {
                    Ok(i) => i,
                    Err(_) => {
                        return CloudApiResponse::err(
                            400,
                            "BAD_REQUEST",
                            "Malformed authentication request payload",
                        )
                    }
                };

                let token = input
                    .recovery_token
                    .or_else(|| req.token.as_ref().map(|t| Self::extract_bearer_token(t)))
                    .unwrap_or_default();

                match admin_service.complete_recovery(conn, &token, &input.new_password, client_ip) {
                    Ok(res) => {
                        // Decision 4: Recovery password reset NEVER issues a full session or Set-Cookie.
                        // Operator must establish and confirm a new MFA factor first.
                        return CloudApiResponse::ok(res);
                    }
                    Err(err) => {
                        return CloudApiResponse::err(
                            err.http_status_code(),
                            err.error_code(),
                            &err.safe_http_message(),
                        )
                    }
                }
            }

            ("POST", "/api/v1/admin/auth/recovery/totp/enroll") => {
                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };
                let input: RecoveryTotpEnrollInput = match serde_json::from_value(body.clone()) {
                    Ok(i) => i,
                    Err(_) => {
                        return CloudApiResponse::err(
                            400,
                            "BAD_REQUEST",
                            "Malformed authentication request payload",
                        )
                    }
                };
                match admin_service.enroll_totp_via_recovery(
                    conn,
                    &input.recovery_mfa_token,
                    "Merchant OS",
                    client_ip,
                ) {
                    Ok(res) => return CloudApiResponse::ok(res),
                    Err(err) => {
                        return CloudApiResponse::err(
                            err.http_status_code(),
                            err.error_code(),
                            &err.safe_http_message(),
                        )
                    }
                }
            }

            ("POST", "/api/v1/admin/auth/recovery/totp/confirm") => {
                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };
                let input: RecoveryTotpConfirmInput = match serde_json::from_value(body.clone()) {
                    Ok(i) => i,
                    Err(_) => {
                        return CloudApiResponse::err(
                            400,
                            "BAD_REQUEST",
                            "Malformed authentication request payload",
                        )
                    }
                };
                match admin_service.confirm_totp_via_recovery(
                    conn,
                    &input.recovery_mfa_token,
                    &input.code,
                    client_ip,
                ) {
                    Ok(res) => {
                        let cookie =
                            crate::control_center::csrf::format_session_cookie(&res.token, 43200);
                        return CloudApiResponse::ok_with_cookie(
                            HttpAdminLoginResponse::from(res),
                            &cookie,
                        );
                    }
                    Err(err) => {
                        return CloudApiResponse::err(
                            err.http_status_code(),
                            err.error_code(),
                            &err.safe_http_message(),
                        )
                    }
                }
            }

            ("POST", "/api/v1/admin/auth/recovery/webauthn/register/challenge") => {
                if config.validate_webauthn().is_err() {
                    return CloudApiResponse::err(
                        500,
                        "INTERNAL_ERROR",
                        "WebAuthn authentication is not validly configured on this server",
                    );
                }
                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };
                let input: RecoveryWebauthnRegisterChallengeInput =
                    match serde_json::from_value(body.clone()) {
                        Ok(i) => i,
                        Err(_) => {
                            return CloudApiResponse::err(
                                400,
                                "BAD_REQUEST",
                                "Malformed authentication request payload",
                            )
                        }
                    };
                match admin_service.generate_webauthn_register_challenge_via_recovery(
                    conn,
                    &input.recovery_mfa_token,
                    rp_id,
                    default_origin,
                    client_ip,
                ) {
                    Ok(res) => return CloudApiResponse::ok(res),
                    Err(err) => {
                        return CloudApiResponse::err(
                            err.http_status_code(),
                            err.error_code(),
                            &err.safe_http_message(),
                        )
                    }
                }
            }

            ("POST", "/api/v1/admin/auth/recovery/webauthn/register/verify") => {
                if config.validate_webauthn().is_err() {
                    return CloudApiResponse::err(
                        500,
                        "INTERNAL_ERROR",
                        "WebAuthn authentication is not validly configured on this server",
                    );
                }
                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };
                let input: RecoveryWebauthnRegisterVerifyInput =
                    match serde_json::from_value(body.clone()) {
                        Ok(i) => i,
                        Err(_) => {
                            return CloudApiResponse::err(
                                400,
                                "BAD_REQUEST",
                                "Malformed authentication request payload",
                            )
                        }
                    };
                match admin_service.verify_webauthn_register_via_recovery(
                    conn,
                    input,
                    rp_id,
                    allowed_origins,
                    client_ip,
                ) {
                    Ok(res) => {
                        let cookie =
                            crate::control_center::csrf::format_session_cookie(&res.token, 43200);
                        return CloudApiResponse::ok_with_cookie(
                            HttpAdminLoginResponse::from(res),
                            &cookie,
                        );
                    }
                    Err(err) => {
                        return CloudApiResponse::err(
                            err.http_status_code(),
                            err.error_code(),
                            &err.safe_http_message(),
                        )
                    }
                }
            }

            _ => {}
        }

        // 2. AUTHENTICATED PLATFORM ADMIN VERIFICATION
        let raw_token = match &req.token {
            Some(t) if !t.trim().is_empty() => Self::extract_bearer_token(t),
            _ => {
                return CloudApiResponse::err(
                    401,
                    "UNAUTHORIZED",
                    "Missing authorization bearer token",
                )
            }
        };

        // Strict rejection of merchant sessions attempting admin access (prevents privilege escalation)
        if raw_token.starts_with("tok_cloud_")
            || raw_token.starts_with("tok_session_")
            || service.validate_session(conn, &raw_token).is_ok()
        {
            return CloudApiResponse::err(
                403,
                "FORBIDDEN",
                "Merchant sessions cannot access administrative endpoints",
            );
        }

        let admin_ctx = match admin_service.validate_session(conn, &raw_token) {
            Ok(ctx) => ctx,
            Err(err) => {
                return CloudApiResponse::err(
                    err.http_status_code(),
                    err.error_code(),
                    &err.safe_http_message(),
                )
            }
        };

        // 3. DISPATCH SECURE ADMIN ACTIONS
        match (method, path_clean) {
            ("GET", "/api/v1/admin/me") => CloudApiResponse::ok(&admin_ctx.admin),

            ("GET", "/api/v1/admin/auth/session") => {
                CloudApiResponse::ok(HttpAdminSessionContext::from(&admin_ctx))
            }

            ("POST", "/api/v1/admin/auth/webauthn/register/challenge") => {
                if config.validate_webauthn().is_err() {
                    return CloudApiResponse::err(
                        500,
                        "INTERNAL_ERROR",
                        "WebAuthn authentication is not validly configured on this server",
                    );
                }
                match admin_service.generate_webauthn_register_challenge(
                    conn,
                    &admin_ctx.admin.id,
                    rp_id,
                    default_origin,
                ) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.safe_http_message(),
                    ),
                }
            }

            ("POST", "/api/v1/admin/auth/webauthn/register/verify") => {
                if config.validate_webauthn().is_err() {
                    return CloudApiResponse::err(
                        500,
                        "INTERNAL_ERROR",
                        "WebAuthn authentication is not validly configured on this server",
                    );
                }
                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: WebauthnRegisterVerifyInput =
                    match serde_json::from_value(body.clone()) {
                        Ok(i) => i,
                        Err(_) => {
                            return CloudApiResponse::err(
                                400,
                                "BAD_REQUEST",
                                "Malformed request payload",
                            )
                        }
                    };

                match admin_service.verify_webauthn_register(
                    conn,
                    &admin_ctx.admin.id,
                    input,
                    rp_id,
                    allowed_origins,
                    client_ip,
                ) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.safe_http_message(),
                    ),
                }
            }

            ("POST", "/api/v1/admin/auth/totp/enroll") => {
                match admin_service.enroll_totp(conn, &admin_ctx.admin.id, "Merchant OS") {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.safe_http_message(),
                    ),
                }
            }

            ("POST", "/api/v1/admin/auth/totp/verify") => {
                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: TotpVerifyInput = match serde_json::from_value(body.clone()) {
                    Ok(i) => i,
                    Err(_) => {
                        return CloudApiResponse::err(
                            400,
                            "BAD_REQUEST",
                            "Malformed request payload",
                        )
                    }
                };

                match admin_service.verify_and_confirm_totp(
                    conn,
                    &admin_ctx.admin.id,
                    &input.code,
                    client_ip,
                ) {
                    Ok(_) => CloudApiResponse::ok(
                        serde_json::json!({ "success": true, "message": "TOTP successfully confirmed and activated" }),
                    ),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.safe_http_message(),
                    ),
                }
            }

            ("GET", "/api/v1/admin/auth/authenticators") => {
                match admin_service.list_authenticators(conn, &admin_ctx.admin.id) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.safe_http_message(),
                    ),
                }
            }

            ("GET", "/api/v1/admin/dashboard") => {
                match admin_service.get_dashboard(conn, &admin_ctx) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.safe_http_message(),
                    ),
                }
            }

            ("GET", "/api/v1/admin/merchants") => {
                let mut query = MerchantDirectoryQueryInput::default();
                if let Some(body) = &req.body {
                    if let Ok(q) =
                        serde_json::from_value::<MerchantDirectoryQueryInput>(body.clone())
                    {
                        query = q;
                    }
                }
                if let Some(search) = Self::parse_query_param(&req.path, "search") {
                    query.search = Some(search);
                }
                if let Some(status) = Self::parse_query_param(&req.path, "status") {
                    query.status = CloudMerchantAccountStatus::from_str(&status);
                }
                if let Some(sub_status) = Self::parse_query_param(&req.path, "subscription_status")
                {
                    query.subscription_status = Some(sub_status);
                }
                if let Some(sort_by) = Self::parse_query_param(&req.path, "sort_by") {
                    query.sort_by = Some(sort_by);
                }
                if let Some(sort_order) = Self::parse_query_param(&req.path, "sort_order") {
                    query.sort_order = Some(sort_order);
                }
                if let Some(page) =
                    Self::parse_query_param(&req.path, "page").and_then(|p| p.parse().ok())
                {
                    query.page = Some(page);
                }
                if let Some(page_size) =
                    Self::parse_query_param(&req.path, "page_size").and_then(|p| p.parse().ok())
                {
                    query.page_size = Some(page_size);
                }

                match admin_service.list_merchants(conn, &admin_ctx, &query) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.safe_http_message(),
                    ),
                }
            }

            ("POST", "/api/v1/admin/merchants") => {
                let body = match &req.body {
                    Some(b) => b,
                    None => {
                        return CloudApiResponse::err(400, "BAD_REQUEST", "Missing request body")
                    }
                };

                let input: ProvisionMerchantAccountInput =
                    match serde_json::from_value(body.clone()) {
                        Ok(i) => i,
                        Err(_) => {
                            return CloudApiResponse::err(
                                400,
                                "BAD_REQUEST",
                                "Malformed request payload",
                            )
                        }
                    };

                match admin_service.provision_merchant_account(conn, &admin_ctx, input, client_ip) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.safe_http_message(),
                    ),
                }
            }

            ("GET", "/api/v1/admin/audit") => {
                let mut query = ControlCenterAuditQueryInput::default();
                if let Some(body) = &req.body {
                    if let Ok(q) =
                        serde_json::from_value::<ControlCenterAuditQueryInput>(body.clone())
                    {
                        query = q;
                    }
                }
                if let Some(account_id) = Self::parse_query_param(&req.path, "merchant_account_id")
                {
                    query.merchant_account_id = Some(account_id);
                }
                if let Some(action) = Self::parse_query_param(&req.path, "action") {
                    query.action = Some(action);
                }
                if let Some(limit) =
                    Self::parse_query_param(&req.path, "limit").and_then(|l| l.parse().ok())
                {
                    query.limit = Some(limit);
                }
                if let Some(offset) =
                    Self::parse_query_param(&req.path, "offset").and_then(|o| o.parse().ok())
                {
                    query.offset = Some(offset);
                }

                match admin_service.list_audit_logs(conn, &admin_ctx, &query) {
                    Ok(res) => CloudApiResponse::ok(res),
                    Err(err) => CloudApiResponse::err(
                        err.http_status_code(),
                        err.error_code(),
                        &err.safe_http_message(),
                    ),
                }
            }

            _ => {
                // Dynamic merchant account routes: /api/v1/admin/merchants/{id}(/...)
                if let Some(rest) = path_clean.strip_prefix("/api/v1/admin/merchants/") {
                    let parts: Vec<&str> = rest.split('/').collect();
                    if parts.len() == 1 {
                        let merchant_id = parts[0];
                        if method == "GET" {
                            match admin_service.get_merchant_detail(conn, &admin_ctx, merchant_id) {
                                Ok(res) => CloudApiResponse::ok(res),
                                Err(err) => CloudApiResponse::err(
                                    err.http_status_code(),
                                    err.error_code(),
                                    &err.safe_http_message(),
                                ),
                            }
                        } else {
                            CloudApiResponse::err(405, "METHOD_NOT_ALLOWED", "Method not allowed")
                        }
                    } else if parts.len() == 2 {
                        let merchant_id = parts[0];
                        let sub = parts[1];
                        match (method, sub) {
                            ("GET", "businesses") => {
                                match admin_service.get_merchant_detail(
                                    conn,
                                    &admin_ctx,
                                    merchant_id,
                                ) {
                                    Ok(res) => CloudApiResponse::ok(
                                        serde_json::json!({ "businesses": res.businesses }),
                                    ),
                                    Err(err) => CloudApiResponse::err(
                                        err.http_status_code(),
                                        err.error_code(),
                                        &err.safe_http_message(),
                                    ),
                                }
                            }
                            ("GET", "users") => {
                                match admin_service.get_merchant_detail(
                                    conn,
                                    &admin_ctx,
                                    merchant_id,
                                ) {
                                    Ok(res) => CloudApiResponse::ok(
                                        serde_json::json!({ "users": res.users }),
                                    ),
                                    Err(err) => CloudApiResponse::err(
                                        err.http_status_code(),
                                        err.error_code(),
                                        &err.safe_http_message(),
                                    ),
                                }
                            }
                            ("GET", "devices") => {
                                match admin_service.get_merchant_detail(
                                    conn,
                                    &admin_ctx,
                                    merchant_id,
                                ) {
                                    Ok(res) => CloudApiResponse::ok(
                                        serde_json::json!({ "devices": res.devices }),
                                    ),
                                    Err(err) => CloudApiResponse::err(
                                        err.http_status_code(),
                                        err.error_code(),
                                        &err.safe_http_message(),
                                    ),
                                }
                            }
                            ("GET", "subscription") => {
                                match admin_service.get_merchant_detail(
                                    conn,
                                    &admin_ctx,
                                    merchant_id,
                                ) {
                                    Ok(res) => CloudApiResponse::ok(
                                        serde_json::json!({ "subscription": res.subscription }),
                                    ),
                                    Err(err) => CloudApiResponse::err(
                                        err.http_status_code(),
                                        err.error_code(),
                                        &err.safe_http_message(),
                                    ),
                                }
                            }
                            ("GET", "sync") => {
                                let total_events: i64 = conn.query_row(
                                    "SELECT COUNT(*) FROM cloud_sync_events WHERE merchant_account_id = ?1",
                                    rusqlite::params![merchant_id],
                                    |r| r.get(0),
                                ).unwrap_or(0);

                                let max_sequence: i64 = conn.query_row(
                                    "SELECT MAX(cloud_sequence) FROM cloud_sync_events WHERE merchant_account_id = ?1",
                                    rusqlite::params![merchant_id],
                                    |r| r.get(0),
                                ).unwrap_or(0);

                                let unresolved_conflicts: i64 = conn.query_row(
                                    "SELECT COUNT(*) FROM sync_conflicts WHERE merchant_account_id = ?1 AND resolution_status = 'UNRESOLVED'",
                                    rusqlite::params![merchant_id],
                                    |r| r.get(0),
                                ).unwrap_or(0);

                                CloudApiResponse::ok(serde_json::json!({
                                    "merchantAccountId": merchant_id,
                                    "totalEvents": total_events,
                                    "lastCloudSequence": max_sequence,
                                    "unresolvedConflicts": unresolved_conflicts,
                                }))
                            }
                            ("PATCH", "status") | ("POST", "status") => {
                                let body = match &req.body {
                                    Some(b) => b,
                                    None => {
                                        return CloudApiResponse::err(
                                            400,
                                            "BAD_REQUEST",
                                            "Missing request body",
                                        )
                                    }
                                };

                                let input: UpdateMerchantAccountStatusInput =
                                    match serde_json::from_value(body.clone()) {
                                        Ok(i) => i,
                                        Err(_) => {
                                            return CloudApiResponse::err(
                                                400,
                                                "BAD_REQUEST",
                                                "Malformed request payload",
                                            )
                                        }
                                    };

                                match admin_service.update_merchant_account_status(
                                    conn,
                                    &admin_ctx,
                                    merchant_id,
                                    input,
                                    client_ip,
                                ) {
                                    Ok(res) => CloudApiResponse::ok(res),
                                    Err(err) => CloudApiResponse::err(
                                        err.http_status_code(),
                                        err.error_code(),
                                        &err.safe_http_message(),
                                    ),
                                }
                            }
                            ("POST", "credential") => {
                                let body = match &req.body {
                                    Some(b) => b,
                                    None => {
                                        return CloudApiResponse::err(
                                            400,
                                            "BAD_REQUEST",
                                            "Missing request body",
                                        )
                                    }
                                };

                                let input: EnrollUserCredentialInput =
                                    match serde_json::from_value(body.clone()) {
                                        Ok(i) => i,
                                        Err(_) => {
                                            return CloudApiResponse::err(
                                                400,
                                                "BAD_REQUEST",
                                                "Malformed request payload",
                                            )
                                        }
                                    };

                                match admin_service.enroll_merchant_user_credential(
                                    conn,
                                    &admin_ctx,
                                    merchant_id,
                                    &input.user_id,
                                    &input.password,
                                ) {
                                    Ok(res) => CloudApiResponse::ok(res),
                                    Err(err) => CloudApiResponse::err(
                                        err.http_status_code(),
                                        err.error_code(),
                                        &err.safe_http_message(),
                                    ),
                                }
                            }
                            ("POST", "bootstrap") => {
                                let duration_seconds = req
                                    .body
                                    .as_ref()
                                    .and_then(|b| {
                                        serde_json::from_value::<IssueBootstrapChallengeInput>(
                                            b.clone(),
                                        )
                                        .ok()
                                    })
                                    .and_then(|i| i.duration_seconds);

                                match admin_service.issue_bootstrap_authorization(
                                    conn,
                                    &admin_ctx,
                                    merchant_id,
                                    duration_seconds,
                                    client_ip,
                                ) {
                                    Ok(res) => CloudApiResponse::ok(res),
                                    Err(err) => CloudApiResponse::err(
                                        err.http_status_code(),
                                        err.error_code(),
                                        &err.safe_http_message(),
                                    ),
                                }
                            }
                            _ => CloudApiResponse::err(
                                404,
                                "NOT_FOUND",
                                &format!("Endpoint {} {} not found", method, path_clean),
                            ),
                        }
                    } else {
                        CloudApiResponse::err(
                            404,
                            "NOT_FOUND",
                            &format!("Endpoint {} {} not found", method, path_clean),
                        )
                    }
                } else if let Some(rest) = path_clean.strip_prefix("/api/v1/admin/auth/sessions/") {
                    let session_id = rest.trim_end_matches("/revoke");
                    if method == "POST" || method == "DELETE" {
                        match admin_service.revoke_session_by_id(
                            conn,
                            &admin_ctx.admin.id,
                            session_id,
                            client_ip,
                        ) {
                            Ok(_) => CloudApiResponse::ok(serde_json::json!({
                                "success": true,
                                "message": format!("Session {} revoked successfully", session_id),
                            })),
                            Err(err) => CloudApiResponse::err(
                                err.http_status_code(),
                                err.error_code(),
                                &err.safe_http_message(),
                            ),
                        }
                    } else {
                        CloudApiResponse::err(405, "METHOD_NOT_ALLOWED", "Method not allowed")
                    }
                } else if let Some(authenticator_id) =
                    path_clean.strip_prefix("/api/v1/admin/auth/authenticators/")
                {
                    if method == "DELETE" {
                        match admin_service.delete_authenticator(
                            conn,
                            &admin_ctx.admin.id,
                            authenticator_id,
                            client_ip,
                        ) {
                            Ok(_) => CloudApiResponse::ok(serde_json::json!({
                                "success": true,
                                "message": "Authenticator deleted successfully",
                            })),
                            Err(err) => CloudApiResponse::err(
                                err.http_status_code(),
                                err.error_code(),
                                &err.safe_http_message(),
                            ),
                        }
                    } else {
                        CloudApiResponse::err(405, "METHOD_NOT_ALLOWED", "Method not allowed")
                    }
                } else {
                    CloudApiResponse::err(
                        404,
                        "NOT_FOUND",
                        &format!("Endpoint {} {} not found", method, path_clean),
                    )
                }
            }
        }
    }

    /// Authenticates incoming request from server-side bearer token.
    fn authenticate_request(
        conn: &Connection,
        service: &CloudService,
        req: &CloudApiRequest,
    ) -> Result<CloudSessionContext, CloudApiResponse> {
        let token = match &req.token {
            Some(t) if !t.trim().is_empty() => Self::extract_bearer_token(t),
            _ => {
                return Err(CloudApiResponse::err(
                    401,
                    "UNAUTHORIZED",
                    "Missing authorization bearer token",
                ))
            }
        };

        // Platform admin, pre-authentication, and recovery tokens cannot be used to operate shop/merchant endpoints
        if token.starts_with("tok_admin_")
            || token.starts_with("tok_preauth_")
            || token.starts_with("tok_recov_")
            || token.starts_with("tok_recov_mfa_")
        {
            return Err(CloudApiResponse::err(
                403,
                "FORBIDDEN",
                "Platform admin sessions cannot access merchant shop endpoints",
            ));
        }

        match service.validate_session(conn, &token) {
            Ok(ctx) => Ok(ctx),
            Err(err) => Err(CloudApiResponse::err(
                err.http_status_code(),
                err.error_code(),
                &err.to_string(),
            )),
        }
    }

    fn extract_bearer_token(raw: &str) -> String {
        let trimmed = raw.trim();
        if let Some(stripped) = trimmed.strip_prefix("cookie:") {
            stripped.trim().to_string()
        } else if let Some(stripped) = trimmed.strip_prefix("Cookie:") {
            stripped.trim().to_string()
        } else if let Some(stripped) = trimmed.strip_prefix("Bearer ") {
            stripped.trim().to_string()
        } else if let Some(stripped) = trimmed.strip_prefix("bearer ") {
            stripped.trim().to_string()
        } else {
            trimmed.to_string()
        }
    }

    fn parse_query_param(path: &str, key: &str) -> Option<String> {
        if let Some(query) = path.split('?').nth(1) {
            for pair in query.split('&') {
                let mut parts = pair.split('=');
                if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
                    if k == key {
                        return Some(v.to_string());
                    }
                }
            }
        }
        None
    }
}
