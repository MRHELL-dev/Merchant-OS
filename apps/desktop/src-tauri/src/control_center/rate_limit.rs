use crate::cloud::crypto;
use crate::control_center::error::ControlCenterError;
use rusqlite::{params, Connection, OptionalExtension};

/// Enforces server-side rate limiting and lockouts using SQLite storage.
pub struct RateLimiter;

impl RateLimiter {
    /// Checks whether the action key is currently locked out.
    /// Returns Err(ControlCenterError::TooManyRequests) if locked.
    pub fn check_rate_limit(conn: &Connection, action_key: &str) -> Result<(), ControlCenterError> {
        let mut stmt = conn.prepare(
            "SELECT locked_until FROM platform_admin_rate_limits WHERE action_key = ?1",
        )?;
        let locked_until: Option<String> = stmt
            .query_row(params![action_key], |r| r.get::<_, Option<String>>(0))
            .optional()?
            .flatten();

        if let Some(lock_time) = locked_until {
            let now = crypto::now_iso();
            if lock_time > now {
                return Err(ControlCenterError::TooManyRequests(
                    "Too many failed attempts. Temporary lockout in effect. Please try again later."
                        .to_string(),
                ));
            }
        }

        Ok(())
    }

    /// Records a failed attempt for the action key.
    /// If failures within window exceed max_attempts, locks out for lockout_seconds.
    pub fn record_failure(
        conn: &Connection,
        action_key: &str,
        max_attempts: u32,
        window_seconds: u64,
        lockout_seconds: u64,
    ) -> Result<bool, ControlCenterError> {
        let now = crypto::now_iso();
        let mut stmt = conn.prepare(
            "SELECT id, attempt_count, first_attempt_at, locked_until
             FROM platform_admin_rate_limits WHERE action_key = ?1",
        )?;

        let row: Option<(String, u32, String, Option<String>)> = stmt
            .query_row(params![action_key], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, Option<String>>(3)?))
            })
            .optional()?;
        drop(stmt);

        match row {
            Some((id, count, first_attempt_at, _)) => {
                // Check if existing record window has expired
                let window_start = crypto::ago_iso(window_seconds);
                if first_attempt_at < window_start {
                    // Reset window
                    conn.execute(
                        "UPDATE platform_admin_rate_limits
                         SET attempt_count = 1, first_attempt_at = ?1, last_attempt_at = ?1, locked_until = NULL
                         WHERE id = ?2",
                        params![now, id],
                    )?;
                    Ok(false)
                } else {
                    let new_count = count + 1;
                    let locked_until = if new_count >= max_attempts {
                        Some(crypto::expires_at_iso(lockout_seconds))
                    } else {
                        None
                    };

                    conn.execute(
                        "UPDATE platform_admin_rate_limits
                         SET attempt_count = ?1, last_attempt_at = ?2, locked_until = ?3
                         WHERE id = ?4",
                        params![new_count, now, locked_until, id],
                    )?;

                    Ok(locked_until.is_some())
                }
            }
            None => {
                let id = crypto::generate_entity_id("rl");
                conn.execute(
                    "INSERT INTO platform_admin_rate_limits (id, action_key, attempt_count, first_attempt_at, last_attempt_at, locked_until)
                     VALUES (?1, ?2, 1, ?3, ?3, NULL)
                     ON CONFLICT(action_key) DO UPDATE SET
                         attempt_count = attempt_count + 1,
                         last_attempt_at = excluded.last_attempt_at",
                    params![id, action_key, now],
                )?;
                Ok(false)
            }
        }
    }

    /// Resets / removes rate-limiting counter upon successful authentication.
    pub fn reset_rate_limit(conn: &Connection, action_key: &str) -> Result<(), ControlCenterError> {
        conn.execute(
            "DELETE FROM platform_admin_rate_limits WHERE action_key = ?1",
            params![action_key],
        )?;
        Ok(())
    }
}