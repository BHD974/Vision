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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unix_seconds_to_utc_day_handles_boundary_and_overflow() {
        assert_eq!(unix_day(Some(0)).as_deref(), Some("1970-01-01"));
        assert_eq!(unix_day(Some(86_399)).as_deref(), Some("1970-01-01"));
        assert_eq!(unix_day(Some(86_400)).as_deref(), Some("1970-01-02"));
        assert!(unix_day(None).is_none());
        assert!(unix_day(Some(u64::MAX)).is_none());
    }
}
