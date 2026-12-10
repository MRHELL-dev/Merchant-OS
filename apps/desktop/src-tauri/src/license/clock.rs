use rusqlite::Connection;
use crate::license::error::LicenseError;

/// System metadata key for monotonic clock tracking.
pub const METADATA_CLOCK_KEY: &str = "license_max_observed_timestamp";

/// Maximum allowed backward time adjustment (24 hours in seconds).
/// Distinguishes legitimate timezone shifts or minor NTP sync from suspicious rollbacks.
pub const MAX_ALLOWED_BACKWARD_DRIFT_SECS: i64 = 86_400;

fn is_leap_year(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

fn ymd_to_days(year: i32, month: u32, day: u32) -> i64 {
    let mut days: i64 = 0;
    let y = year as i64;
    if y >= 1970 {
        for yr in 1970..y {
            days += if is_leap_year(yr) { 366 } else { 365 };
        }
    } else {
        for yr in y..1970 {
            days -= if is_leap_year(yr) { 366 } else { 365 };
        }
    }
    let mdays = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    for m in 1..month {
        days += mdays[(m - 1) as usize];
        if m == 2 && is_leap_year(y) {
            days += 1;
        }
    }
    days += (day as i64) - 1;
    days
}

/// Parses an ISO 8601 string (e.g. "2026-11-03T11:00:00Z" or "2026-11-03T11:00:00") into unix seconds.
pub fn parse_iso_to_unix_secs(iso: &str) -> Option<i64> {
    let trimmed = iso.trim();
    if trimmed.len() < 19 {
        return None;
    }
    let parts: Vec<&str> = trimmed.split('T').collect();
    if parts.len() != 2 {
        return None;
    }
    let date_parts: Vec<&str> = parts[0].split('-').collect();
    if date_parts.len() != 3 {
        return None;
    }
    let year: i32 = date_parts[0].parse().ok()?;
    let month: u32 = date_parts[1].parse().ok()?;
    let day: u32 = date_parts[2].parse().ok()?;

    let time_clean = parts[1].trim_end_matches('Z');
    let time_clean = time_clean.split('.').next().unwrap_or(time_clean);
    let time_parts: Vec<&str> = time_clean.split(':').collect();
    if time_parts.len() != 3 {
        return None;
    }
    let hours: u32 = time_parts[0].parse().ok()?;
    let mins: u32 = time_parts[1].parse().ok()?;
    let secs: u32 = time_parts[2].parse().ok()?;

    let days = ymd_to_days(year, month, day);
    Some(days * 86_400 + (hours as i64) * 3600 + (mins as i64) * 60 + (secs as i64))
}

/// Ensures the `system_metadata` table exists for monotonic clock persistence.
fn ensure_metadata_table(conn: &Connection) {
    let _ = conn.execute(
        "CREATE TABLE IF NOT EXISTS system_metadata (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            key TEXT NOT NULL UNIQUE,
            value TEXT NOT NULL,
            updated_at TEXT NOT NULL
        )",
        [],
    );
}

/// Status of monotonic system clock evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MonotonicClockStatus {
    /// Clock is progressing normally forward.
    Normal { effective_time: String },
    /// Minor backward drift within tolerance (<= 24 hours, e.g. time zone shifts or NTP drift).
    MinorDriftTolerated {
        effective_time: String,
        max_observed: String,
    },
    /// Suspicious backward rollback exceeding 24 hours.
    /// Provides `effective_time` clamped to `max_observed` so expiration checks evaluate securely
    /// without extending licenses or trials, while enabling essential offline retail operations.
    RollbackDetected {
        effective_time: String,
        max_observed: String,
        current_time: String,
        drift_secs: i64,
    },
}

impl MonotonicClockStatus {
    pub fn effective_time(&self) -> &str {
        match self {
            MonotonicClockStatus::Normal { effective_time } => effective_time,
            MonotonicClockStatus::MinorDriftTolerated { effective_time, .. } => effective_time,
            MonotonicClockStatus::RollbackDetected { effective_time, .. } => effective_time,
        }
    }

    pub fn is_rollback(&self) -> bool {
        matches!(self, MonotonicClockStatus::RollbackDetected { .. })
    }

    pub fn clock_warning(&self) -> Option<String> {
        match self {
            MonotonicClockStatus::RollbackDetected {
                max_observed,
                current_time,
                ..
            } => Some(format!(
                "CLOCK_ROLLBACK_DETECTED: System clock ({}) is set behind maximum observed timestamp ({}). Please synchronize the system clock.",
                current_time, max_observed
            )),
            _ => None,
        }
    }
}

/// Evaluates the local system clock against the stored monotonic timestamp without throwing an error.
/// Always returns `MonotonicClockStatus` containing `effective_time` = max(current_now, max_observed).
pub fn evaluate_monotonic_clock(conn: &Connection, current_now: &str) -> MonotonicClockStatus {
    ensure_metadata_table(conn);

    let stored_opt: Option<String> = conn
        .query_row(
            "SELECT value FROM system_metadata WHERE key = ?1",
            rusqlite::params![METADATA_CLOCK_KEY],
            |r| r.get(0),
        )
        .ok();

    let mut max_observed = match stored_opt {
        Some(val) if parse_iso_to_unix_secs(&val).is_some() => val,
        _ => {
            // Uninitialized or non-ISO value: inspect valid ISO database timestamps to seed baseline safely
            let db_max_opt: Option<String> = conn
                .query_row(
                    "SELECT MAX(t) FROM (
                        SELECT created_at AS t FROM audit_logs WHERE created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T*'
                        UNION ALL
                        SELECT created_at AS t FROM sales WHERE created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T*'
                        UNION ALL
                        SELECT created_at AS t FROM license_grants WHERE created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T*'
                    )",
                    [],
                    |r| r.get(0),
                )
                .ok()
                .flatten();

            let initial_max = match db_max_opt {
                Some(ref db_max) if db_max.as_str() > current_now => db_max.clone(),
                _ => current_now.to_string(),
            };

            let _ = conn.execute(
                "INSERT INTO system_metadata (key, value, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                rusqlite::params![METADATA_CLOCK_KEY, initial_max, current_now],
            );

            initial_max
        }
    };

    // If max_observed is still not valid ISO format, reset to current_now
    if parse_iso_to_unix_secs(&max_observed).is_none() {
        max_observed = current_now.to_string();
        let _ = conn.execute(
            "UPDATE system_metadata SET value = ?1, updated_at = ?1 WHERE key = ?2",
            rusqlite::params![current_now, METADATA_CLOCK_KEY],
        );
    }

    // Case 1: Normal forward clock progression
    if current_now >= max_observed.as_str() {
        if current_now > max_observed.as_str() {
            let _ = conn.execute(
                "UPDATE system_metadata SET value = ?1, updated_at = ?1 WHERE key = ?2",
                rusqlite::params![current_now, METADATA_CLOCK_KEY],
            );
        }
        return MonotonicClockStatus::Normal {
            effective_time: current_now.to_string(),
        };
    }

    // Case 2: Clock set behind max observed timestamp
    let current_secs = parse_iso_to_unix_secs(current_now);
    let max_secs = parse_iso_to_unix_secs(&max_observed);

    let drift_secs = match (current_secs, max_secs) {
        (Some(c), Some(m)) => m - c,
        _ => MAX_ALLOWED_BACKWARD_DRIFT_SECS + 1,
    };

    if drift_secs > MAX_ALLOWED_BACKWARD_DRIFT_SECS {
        MonotonicClockStatus::RollbackDetected {
            effective_time: max_observed.clone(),
            max_observed,
            current_time: current_now.to_string(),
            drift_secs,
        }
    } else {
        MonotonicClockStatus::MinorDriftTolerated {
            effective_time: max_observed.clone(),
            max_observed,
        }
    }
}

/// Checks the local system clock against the stored monotonic timestamp.
/// Strict verification: fails closed by returning `Err(LicenseError::ClockRollbackDetected)`
/// if backward drift exceeds 24 hours. Used for operations requiring guaranteed clock integrity
/// (such as license key importation, license activation, and cloud sync handshakes).
pub fn verify_and_update_monotonic_clock(
    conn: &Connection,
    current_now: &str,
) -> Result<String, LicenseError> {
    match evaluate_monotonic_clock(conn, current_now) {
        MonotonicClockStatus::Normal { effective_time } => Ok(effective_time),
        MonotonicClockStatus::MinorDriftTolerated { effective_time, .. } => Ok(effective_time),
        MonotonicClockStatus::RollbackDetected {
            max_observed,
            current_time,
            ..
        } => Err(LicenseError::ClockRollbackDetected {
            max_observed_timestamp: max_observed,
            current_timestamp: current_time,
        }),
    }
}
