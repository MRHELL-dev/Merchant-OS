use std::time::{SystemTime, UNIX_EPOCH};

/// Converts days since Unix epoch (`1970-01-01`) to `(year, month, day)`.
pub fn days_to_ymd(days: i64) -> (i32, u32, u32) {
    let z = days + 719468;
    let era = (if z >= 0 { z } else { z - 146096 }) / 146097;
    let doe = (z - era * 146097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i32) + (era as i32) * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

/// Converts `(year, month, day)` to days since Unix epoch (`1970-01-01`).
pub fn ymd_to_days(year: i32, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year } as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u32;
    let m = month;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + (doe as i64) - 719468
}

/// Formats Unix epoch milliseconds into canonical UTC ISO-8601 (`YYYY-MM-DDTHH:MM:SS.sssZ`).
pub fn epoch_millis_to_iso(millis: u64) -> String {
    let total_secs = (millis / 1000) as i64;
    let ms = millis % 1000;
    let days = total_secs.div_euclid(86400);
    let day_secs = total_secs.rem_euclid(86400) as u32;
    let hour = day_secs / 3600;
    let minute = (day_secs % 3600) / 60;
    let second = day_secs % 60;
    let (year, month, day) = days_to_ymd(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        year, month, day, hour, minute, second, ms
    )
}

/// Returns the current local system clock instant formatted as canonical UTC ISO-8601
/// (`YYYY-MM-DDTHH:MM:SS.sssZ`), completely offline using the OS clock.
pub fn now_utc_iso() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    epoch_millis_to_iso(u64::try_from(millis).unwrap_or(u64::MAX))
}

/// Normalizes legacy or current timestamp strings (`SystemTime` debug output on Windows/POSIX,
/// epoch seconds/millis, space-separated SQLite datetimes, ISO-8601 variants, or date-only strings)
/// without altering unambiguous historical instants or inventing times for date-only values.
pub fn format_timestamp_to_iso(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    // 1. Windows FILETIME SystemTime debug string: "SystemTime { intervals: 134344353312922832 }"
    if trimmed.contains("intervals:") {
        if let Some(pos) = trimmed.find("intervals:") {
            let rest = &trimmed[pos + "intervals:".len()..];
            let num_str: String = rest
                .chars()
                .skip_while(|c| c.is_whitespace())
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(intervals) = num_str.parse::<u64>() {
                if intervals >= 116_444_736_000_000_000 {
                    let epoch_millis = (intervals - 116_444_736_000_000_000) / 10_000;
                    return epoch_millis_to_iso(epoch_millis);
                }
            }
        }
    }

    // 2. POSIX SystemTime debug string: "SystemTime { tv_sec: 1789961731, tv_nsec: 292000000 }"
    if trimmed.contains("tv_sec:") {
        let sec_str: String = if let Some(pos) = trimmed.find("tv_sec:") {
            trimmed[pos + "tv_sec:".len()..]
                .chars()
                .skip_while(|c| c.is_whitespace())
                .take_while(|c| c.is_ascii_digit())
                .collect()
        } else {
            String::new()
        };
        let nsec_str: String = if let Some(pos) = trimmed.find("tv_nsec:") {
            trimmed[pos + "tv_nsec:".len()..]
                .chars()
                .skip_while(|c| c.is_whitespace())
                .take_while(|c| c.is_ascii_digit())
                .collect()
        } else {
            String::new()
        };
        if let Ok(secs) = sec_str.parse::<u64>() {
            let nsecs = nsec_str.parse::<u64>().unwrap_or(0);
            let epoch_millis = secs * 1000 + nsecs / 1_000_000;
            return epoch_millis_to_iso(epoch_millis);
        }
    }

    // 3. ISO-8601 or space-separated date/time strings:
    // "2026-09-21T03:35:31Z", "2026-09-21 03:35:31", "2026-10-01"
    if trimmed.len() >= 10
        && trimmed.as_bytes()[4] == b'-'
        && trimmed.as_bytes()[7] == b'-'
    {
        if trimmed.len() == 10 {
            return trimmed.to_string();
        }
        let sep = trimmed.as_bytes()[10];
        if sep == b'T' || sep == b' ' {
            let mut iso = trimmed.replacen(' ', "T", 1);
            if let Some(stripped) = iso.strip_suffix(" UTC").or_else(|| iso.strip_suffix(" GMT")) {
                iso = stripped.trim_end().to_string();
            }
            let time_part = &iso[11..];
            let has_tz = time_part.ends_with('Z')
                || time_part.ends_with('z')
                || time_part.contains('+')
                || time_part.contains('-');
            if !has_tz {
                iso.push('Z');
            }
            return iso;
        }
        return trimmed.to_string();
    }

    // 4. Epoch milliseconds or seconds string
    if let Ok(num) = trimmed.parse::<u64>() {
        if num > 1_000_000_000_000 {
            return epoch_millis_to_iso(num);
        } else if num > 1_000_000_000 {
            return epoch_millis_to_iso(num * 1000);
        }
    }

    trimmed.to_string()
}

/// Parses a normalized or legacy timestamp into signed Unix epoch milliseconds for
/// chronological comparison across mixed historical formats.
pub fn parse_timestamp_to_epoch_millis(raw: &str) -> Option<i64> {
    let iso = format_timestamp_to_iso(raw);
    let b = iso.as_bytes();
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }

    let year: i32 = iso[0..4].parse().ok()?;
    let month: u32 = iso[5..7].parse().ok()?;
    let day: u32 = iso[8..10].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let days = ymd_to_days(year, month, day);

    if iso.len() == 10 {
        return Some(days * 86_400_000);
    }

    if b.get(10).copied() != Some(b'T') {
        return None;
    }
    let time_and_tz = &iso[11..];

    let mut tz_offset_ms: i64 = 0;
    let time_part = if let Some(stripped) = time_and_tz.strip_suffix('Z') {
        stripped
    } else if let Some(plus_idx) = time_and_tz.rfind('+') {
        let off = &time_and_tz[plus_idx + 1..];
        tz_offset_ms = parse_tz_offset_millis(off, 1)?;
        &time_and_tz[..plus_idx]
    } else if let Some(minus_idx) = time_and_tz.rfind('-') {
        let off = &time_and_tz[minus_idx + 1..];
        tz_offset_ms = parse_tz_offset_millis(off, -1)?;
        &time_and_tz[..minus_idx]
    } else {
        time_and_tz
    };

    let (hms_part, frac_ms) = match time_part.split_once('.') {
        Some((hms, frac)) => {
            let mut digits: String = frac.chars().take_while(|c| c.is_ascii_digit()).collect();
            while digits.len() < 3 {
                digits.push('0');
            }
            digits.truncate(3);
            let ms: i64 = if digits.is_empty() { 0 } else { digits.parse().ok()? };
            (hms, ms)
        }
        None => (time_part, 0),
    };

    let mut segs = hms_part.split(':');
    let hour: i64 = segs.next()?.parse().ok()?;
    let minute: i64 = segs.next()?.parse().ok()?;
    let second: i64 = match segs.next() {
        Some(s) => s.parse().ok()?,
        None => 0,
    };

    if !(0..=23).contains(&hour) || !(0..=59).contains(&minute) || !(0..=59).contains(&second) {
        return None;
    }

    let utc_ms =
        days * 86_400_000 + hour * 3_600_000 + minute * 60_000 + second * 1_000 + frac_ms;
    Some(utc_ms - tz_offset_ms)
}

fn parse_tz_offset_millis(off: &str, sign: i64) -> Option<i64> {
    let clean = off.trim();
    let (h_str, m_str) = if let Some((h, m)) = clean.split_once(':') {
        (h, m)
    } else if clean.len() == 4 {
        (&clean[0..2], &clean[2..4])
    } else if clean.len() == 2 {
        (clean, "00")
    } else {
        return None;
    };
    let hours: i64 = h_str.parse().ok()?;
    let mins: i64 = m_str.parse().ok()?;
    if hours > 23 || mins > 59 {
        return None;
    }
    Some(sign * (hours * 3_600_000 + mins * 60_000))
}

/// Returns today's calendar date (`YYYY-MM-DD`) in the given timezone offset (minutes East of UTC, e.g. `+330` for IST).
pub fn current_local_date_for_offset(tz_offset_minutes: i32) -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let epoch_ms = i64::try_from(millis).unwrap_or(i64::MAX);
    let local_ms = epoch_ms.saturating_add((tz_offset_minutes as i64) * 60_000);
    let local_days = local_ms.div_euclid(86_400_000);
    let (year, month, day) = days_to_ymd(local_days);
    format!("{:04}-{:02}-{:02}", year, month, day)
}

/// Parses and validates a strict `YYYY-MM-DD` Gregorian calendar date within `[min_year, max_year]`.
pub fn parse_and_validate_ymd(raw: &str, min_year: i32, max_year: i32) -> Result<(i32, u32, u32), String> {
    let trimmed = raw.trim();
    let parts: Vec<&str> = trimmed.split('-').collect();
    if parts.len() != 3
        || parts[0].len() != 4
        || parts[1].len() != 2
        || parts[2].len() != 2
        || parts.iter().any(|p| !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err("Date must be in YYYY-MM-DD format".to_string());
    }
    let year: i32 = parts[0].parse().map_err(|_| "Invalid year in date".to_string())?;
    let month: u32 = parts[1].parse().map_err(|_| "Invalid month in date".to_string())?;
    let day: u32 = parts[2].parse().map_err(|_| "Invalid day in date".to_string())?;

    if !(min_year..=max_year).contains(&year) {
        return Err(format!("Year out of valid range ({}-{})", min_year, max_year));
    }
    if !(1..=12).contains(&month) {
        return Err("Month out of valid range (01-12)".to_string());
    }
    let max_days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let is_leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
            if is_leap { 29 } else { 28 }
        }
        _ => 31,
    };
    if day < 1 || day > max_days {
        return Err(format!("Day {} is invalid for {:04}-{:02}", day, year, month));
    }
    Ok((year, month, day))
}

/// Converts a stored timestamp (canonical UTC ISO-8601, legacy `SystemTime`, SQLite datetime,
/// or ambiguous `YYYY-MM-DD`) to its `YYYY-MM-DD` calendar date in `tz_offset_minutes` East of UTC.
pub fn timestamp_to_local_date(raw: &str, tz_offset_minutes: i32) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let iso = format_timestamp_to_iso(trimmed);
    if iso.len() == 10
        && iso.as_bytes()[4] == b'-'
        && iso.as_bytes()[7] == b'-'
        && iso.chars().all(|c| c.is_ascii_digit() || c == '-')
    {
        return Some(iso);
    }
    let epoch_ms = parse_timestamp_to_epoch_millis(&iso)?;
    let local_ms = epoch_ms.checked_add((tz_offset_minutes as i64) * 60_000)?;
    let local_days = local_ms.div_euclid(86_400_000);
    let (year, month, day) = days_to_ymd(local_days);
    Some(format!("{:04}-{:02}-{:02}", year, month, day))
}
