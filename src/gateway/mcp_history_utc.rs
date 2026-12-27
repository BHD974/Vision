//! Converts Plex Unix timestamps into UTC dates without external time dependencies.

pub(crate) fn unix_day(seconds: Option<u64>) -> Option<String> {
    let days = i64::try_from(seconds? / 86_400).ok()?;
    let z = days.checked_add(719_468)?;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = year + i64::from(month <= 2);
    (1..=9999)
        .contains(&year)
        .then(|| format!("{year:04}-{month:02}-{day:02}"))
}

/// Converts a personal event to a sortable UTC timestamp at second precision.
pub(super) fn event_time(item: &serde_json::Value) -> Option<String> {
    if let Some(seconds) = item["viewedAt"].as_u64() {
        let day = unix_day(Some(seconds))?;
        let hour = seconds / 3600 % 24;
        let minute = seconds / 60 % 60;
        let second = seconds % 60;
        return Some(format!("{day}T{hour:02}:{minute:02}:{second:02}Z"));
    }
    let raw = item["endedUtc"]
        .as_str()
        .or_else(|| item["viewedAt"].as_str())?;
    let time = raw
        .strip_suffix('Z')
        .or_else(|| raw.strip_suffix("+00:00"))?;
    let (main, fraction) = time.split_once('.').unwrap_or((time, "0"));
    if main.len() != 19 || fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let date = main.get(..10)?;
    let clock = main.get(11..)?;
    if !super::valid_day(date) || main.as_bytes()[10] != b'T' {
        return None;
    }
    let mut parts = clock.split(':');
    for limit in [24, 60, 60] {
        let part = parts.next()?;
        if part.len() != 2 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if part.parse::<u8>().ok()? >= limit {
            return None;
        }
    }
    Some(format!("{main}Z"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mixed_provider_times_are_comparable_and_invalid_times_are_unknown() {
        let plex = event_time(&json!({"viewedAt":86401}));
        let quven = event_time(&json!({"endedUtc":"1970-01-02T00:00:01.123+00:00"}));
        assert_eq!(plex.as_deref(), Some("1970-01-02T00:00:01Z"));
        assert_eq!(plex, quven);
        for raw in ["1970-01-01T90:00:00Z", "2025-02-29T01:00:00Z", "private"] {
            assert_eq!(event_time(&json!({"endedUtc":raw})), None);
        }
    }

    #[test]
    fn unix_seconds_to_utc_day_handles_boundary_and_overflow() {
        assert_eq!(unix_day(Some(0)).as_deref(), Some("1970-01-01"));
        assert_eq!(unix_day(Some(86_399)).as_deref(), Some("1970-01-01"));
        assert_eq!(unix_day(Some(86_400)).as_deref(), Some("1970-01-02"));
        assert!(unix_day(None).is_none());
        assert!(unix_day(Some(u64::MAX)).is_none());
    }
}
