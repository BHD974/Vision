use super::valid_day;

pub(super) fn local_date(raw: Option<&str>, offset: i32) -> Option<String> {
    let value = raw?;
    let bytes = value.as_bytes();
    // Require canonical explicit UTC, never interpret an unknown local timezone as UTC.
    if bytes.len() < 20
        || bytes[10] != b'T'
        || !value.ends_with('Z')
        || !valid_day(value.get(..10)?)
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let h = value.get(11..13)?.parse::<i64>().ok()?;
    let m = value.get(14..16)?.parse::<i64>().ok()?;
    let s = value.get(17..19)?.parse::<i64>().ok()?;
    if h > 23 || m > 59 || s > 59 {
        return None;
    }
    if !matches!(value.get(19..), Some("Z")) {
        let suffix = value.get(19..)?;
        if !suffix.starts_with('.')
            || !suffix.ends_with('Z')
            || suffix[1..suffix.len() - 1].is_empty()
            || !suffix[1..suffix.len() - 1]
                .bytes()
                .all(|b| b.is_ascii_digit())
        {
            return None;
        }
    }
    let y = value.get(..4)?.parse::<i64>().ok()?;
    let mo = value.get(5..7)?.parse::<i64>().ok()?;
    let d = value.get(8..10)?.parse::<i64>().ok()?;
    let yy = y - i64::from(mo <= 2);
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let adjusted = mo + if mo > 2 { -3 } else { 9 };
    let doy = (153 * adjusted + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let seconds = days
        .checked_mul(86400)?
        .checked_add(h * 3600 + m * 60 + s)?
        .checked_add(i64::from(offset) * 60)?;
    // Reuse the project's tested Gregorian date conversion.
    super::super::history::history_utc::unix_day(u64::try_from(seconds).ok())
}
