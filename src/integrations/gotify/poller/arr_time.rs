pub(super) fn event_timestamp(raw: Option<&str>) -> Option<u64> {
    let value = raw?;
    let date = value.get(..19)?;
    let fields = [
        date.get(0..4)?,
        date.get(5..7)?,
        date.get(8..10)?,
        date.get(11..13)?,
        date.get(14..16)?,
        date.get(17..19)?,
    ];
    let parts: Option<Vec<i64>> = fields
        .iter()
        .map(|field| field.parse::<i64>().ok())
        .collect();
    let parts = parts?;
    if parts[1] < 1
        || parts[1] > 12
        || parts[2] < 1
        || parts[2] > 31
        || parts[3] > 23
        || parts[4] > 59
        || parts[5] > 60
    {
        return None;
    }
    // ARR timestamps are UTC when explicitly suffixed with Z; reject offset variants
    // rather than silently misinterpreting their local timezone.
    if value.get(19..) != Some("Z")
        && !value.get(19..).is_some_and(|suffix| {
            suffix.starts_with('.')
                && suffix.ends_with('Z')
                && suffix[1..suffix.len() - 1]
                    .bytes()
                    .all(|b| b.is_ascii_digit())
        })
    {
        return None;
    }
    let year = parts[0] - i64::from(parts[1] <= 2);
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let month = parts[1];
    let day = parts[2];
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    u64::try_from(days * 86400 + parts[3] * 3600 + parts[4] * 60 + parts[5]).ok()
}
