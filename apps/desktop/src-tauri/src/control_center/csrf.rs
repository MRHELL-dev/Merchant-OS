use crate::control_center::error::ControlCenterError;

pub const ADMIN_SESSION_COOKIE_NAME: &str = "__Host-cc_admin_session";

/// Generates an RFC 6265bis compliant `__Host-` session cookie header.
/// Enforces: Secure, HttpOnly, Path=/, No Domain attribute, SameSite=Strict.
pub fn format_session_cookie(token: &str, max_age_secs: u64) -> String {
    format!(
        "{}={}; Path=/; Max-Age={}; HttpOnly; Secure; SameSite=Strict",
        ADMIN_SESSION_COOKIE_NAME, token, max_age_secs
    )
}

/// Generates an expiration cookie header to clear the administrative session on logout.
pub fn format_clear_session_cookie() -> String {
    format!(
        "{}=; Path=/; Max-Age=0; Expires=Thu, 01 Jan 1970 00:00:00 GMT; HttpOnly; Secure; SameSite=Strict",
        ADMIN_SESSION_COOKIE_NAME
    )
}

/// Parses the administrative session token from raw Cookie header string.
pub fn parse_session_cookie(cookie_header: &str) -> Option<String> {
    for pair in cookie_header.split(';') {
        let trimmed = pair.trim();
        if let Some((name, val)) = trimmed.split_once('=') {
            if name.trim() == ADMIN_SESSION_COOKIE_NAME {
                let token = val.trim();
                if !token.is_empty() {
                    return Some(token.to_string());
                }
            }
        }
    }
    None
}

/// Normalizes an origin string (scheme://host[:port]) by stripping trailing slashes,
/// converting scheme and host to lowercase, and removing standard default ports (80 for http, 443 for https).
pub fn normalize_origin(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }

    if let Some((scheme, rest)) = trimmed.split_once("://") {
        let scheme_lower = scheme.to_ascii_lowercase();
        let host_port_raw = rest.split(['/', '?', '#']).next().unwrap_or(rest).trim_end_matches('/');
        let host_port = host_port_raw.trim();

        let normalized_host_port = if scheme_lower == "http" && host_port.ends_with(":80") {
            &host_port[..host_port.len() - 3]
        } else if scheme_lower == "https" && host_port.ends_with(":443") {
            &host_port[..host_port.len() - 4]
        } else {
            host_port
        };

        format!("{}://{}", scheme_lower, normalized_host_port.to_ascii_lowercase())
    } else {
        trimmed.to_ascii_lowercase()
    }
}

/// Extracts scheme, host, and port from an HTTP Referer header URL.
/// Returns None if the Referer is malformed, uses an unsupported scheme, or contains userinfo.
pub fn extract_origin_from_referer(referer: &str) -> Option<String> {
    let trimmed = referer.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (scheme, rest) = trimmed.split_once("://")?;
    let scheme_lower = scheme.to_ascii_lowercase();
    if scheme_lower != "http" && scheme_lower != "https" {
        return None;
    }

    // Host and port is everything up to the first '/', '?', or '#'
    let host_port_raw = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host_port = host_port_raw.trim();
    if host_port.is_empty() {
        return None;
    }

    // Userinfo (e.g. user:pass@host) is invalid / malicious in origins
    if host_port.contains('@') {
        return None;
    }

    // Host must not contain control characters or whitespace
    if host_port.chars().any(|c| c.is_ascii_control() || c.is_ascii_whitespace()) {
        return None;
    }

    let normalized_host_port = if scheme_lower == "http" && host_port.ends_with(":80") {
        &host_port[..host_port.len() - 3]
    } else if scheme_lower == "https" && host_port.ends_with(":443") {
        &host_port[..host_port.len() - 4]
    } else {
        host_port
    };

    if normalized_host_port.is_empty() {
        return None;
    }

    Some(format!("{}://{}", scheme_lower, normalized_host_port.to_ascii_lowercase()))
}

/// Validates CSRF defense-in-depth for state-changing requests using cookie authentication.
pub fn validate_cookie_csrf_and_origin(
    method: &str,
    is_cookie_auth: bool,
    headers: &[(String, String)],
    allowed_origins: &[String],
) -> Result<(), ControlCenterError> {
    let method_upper = method.to_uppercase();
    let is_state_changing = matches!(method_upper.as_str(), "POST" | "PUT" | "PATCH" | "DELETE");

    if !is_cookie_auth || !is_state_changing {
        return Ok(());
    }

    // 1. Fetch Metadata check (RFC / W3C Sec-Fetch-Site spec)
    // Strictly reject cross-site requests.
    if let Some((_, sec_fetch_site)) = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("sec-fetch-site")) {
        if sec_fetch_site.eq_ignore_ascii_case("cross-site") {
            return Err(ControlCenterError::Forbidden(
                "Cross-site administrative requests rejected by Fetch Metadata policy".to_string(),
            ));
        }
    }

    // 2. Strict Origin / Referer validation
    // Extract normalized origin from Origin header or parsed Referer URL
    let request_origin = if let Some((_, origin_header)) = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("origin")) {
        let trimmed = origin_header.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("null") {
            None
        } else {
            let normalized = normalize_origin(trimmed);
            if normalized.is_empty() {
                None
            } else {
                Some(normalized)
            }
        }
    } else if let Some((_, referer_header)) = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("referer")) {
        extract_origin_from_referer(referer_header)
    } else {
        None
    };

    match request_origin {
        Some(origin) => {
            // For cookie-authenticated administrative endpoints, wildcard "*" is explicitly rejected
            let is_allowed = allowed_origins.iter().any(|allowed| {
                let clean_allowed = normalize_origin(allowed);
                !clean_allowed.is_empty()
                    && clean_allowed != "*"
                    && clean_allowed.eq_ignore_ascii_case(&origin)
            });

            if !is_allowed {
                return Err(ControlCenterError::Forbidden(format!(
                    "Administrative request origin '{}' not permitted by server policy",
                    origin
                )));
            }
        }
        None => {
            // Missing or invalid origin on state-changing cookie request
            return Err(ControlCenterError::Forbidden(
                "Missing or invalid Origin/Referer header on state-changing administrative request".to_string(),
            ));
        }
    }

    // 3. Custom Header / Anti-CSRF token verification
    // Form submissions and simple cross-site requests cannot set custom headers.
    let has_custom_header = headers.iter().any(|(k, v)| {
        (k.eq_ignore_ascii_case("x-requested-with") && v.eq_ignore_ascii_case("merchantos-admin-portal"))
            || (k.eq_ignore_ascii_case("x-csrf-token") && !v.trim().is_empty())
    });

    if !has_custom_header {
        return Err(ControlCenterError::Forbidden(
            "Missing required CSRF protection header (X-Requested-With or X-CSRF-Token)".to_string(),
        ));
    }

    Ok(())
}
