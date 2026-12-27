//! Diagnostic validity extraction from an already TLS-validated leaf certificate.
//! Never used for certificate verification, authentication or network policy.

const MAX_CERT_BYTES: usize = 64 * 1024;
const WARNING_SECONDS: u64 = 30 * 24 * 60 * 60;

fn tlv<'a>(input: &mut &'a [u8], tag: u8) -> Option<&'a [u8]> {
    if *input.first()? != tag {
        return None;
    }
    let initial = usize::from(*input.get(1)?);
    let (length, start) = if initial < 128 {
        (initial, 2)
    } else {
        let count = initial & 127;
        if !(1..=3).contains(&count) || *input.get(2)? == 0 {
            return None;
        }
        let bytes = input.get(2..2 + count)?;
        let length = bytes.iter().fold(0usize, |n, b| (n << 8) | usize::from(*b));
        if length < 128 {
            return None;
        }
        (length, 2 + count)
    };
    let end = start + length;
    let value = input.get(start..end)?;
    *input = input.get(end..)?;
    Some(value)
}

fn leap(year: u64) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

fn month_days(year: u64, month: u64) -> Option<u64> {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 => Some(if leap(year) { 29 } else { 28 }),
        _ => None,
    }
}

fn utc_time(input: &mut &[u8]) -> Option<u64> {
    let tag = *input.first()?;
    let raw = tlv(input, tag)?;
    let year_digits = match tag {
        0x17 => 2,
        0x18 => 4,
        _ => return None,
    };
    let digits = raw.strip_suffix(b"Z")?;
    if digits.len() != year_digits + 10 || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let text = std::str::from_utf8(digits).ok()?;
    let parse = |start: usize, len: usize| text.get(start..start + len)?.parse::<u64>().ok();
    let mut year = parse(0, year_digits)?;
    if year_digits == 2 {
        year += if year >= 50 { 1900 } else { 2000 };
    } else if year < 2050 {
        return None;
    }
    let month = parse(year_digits, 2)?;
    let day = parse(year_digits + 2, 2)?;
    let hour = parse(year_digits + 4, 2)?;
    let minute = parse(year_digits + 6, 2)?;
    let second = parse(year_digits + 8, 2)?;
    if year < 1970
        || !(1..=month_days(year, month)?).contains(&day)
        || hour >= 24
        || minute >= 60
        || second >= 60
    {
        return None;
    }
    let years: u64 = (1970..year).map(|y| if leap(y) { 366 } else { 365 }).sum();
    let mut days = years + day - 1;
    for previous in 1..month {
        days += month_days(year, previous)?;
    }
    Some(days * 86400 + hour * 3600 + minute * 60 + second)
}

/// Extracts notAfter only; unsupported or malformed encodings stay unknown.
pub(super) fn expires_at(der: &[u8]) -> Option<u64> {
    if der.len() > MAX_CERT_BYTES {
        return None;
    }
    let mut input = der;
    let mut outer = tlv(&mut input, 0x30)?;
    if !input.is_empty() {
        return None;
    }
    let mut tbs = tlv(&mut outer, 0x30)?;
    tlv(&mut outer, 0x30)?;
    tlv(&mut outer, 0x03)?;
    if !outer.is_empty() {
        return None;
    }
    if tbs.first() == Some(&0xa0) {
        tlv(&mut tbs, 0xa0)?;
    }
    tlv(&mut tbs, 0x02)?;
    tlv(&mut tbs, 0x30)?;
    tlv(&mut tbs, 0x30)?;
    let mut validity = tlv(&mut tbs, 0x30)?;
    let not_before = utc_time(&mut validity)?;
    let not_after = utc_time(&mut validity)?;
    tlv(&mut tbs, 0x30)?;
    tlv(&mut tbs, 0x30)?;
    (validity.is_empty() && not_after >= not_before).then_some(not_after)
}

/// Classifies the leaf's observed expiry, not the whole certificate chain.
pub(super) fn status(now: u64, expiry: u64) -> &'static str {
    if expiry <= now {
        "expired"
    } else if expiry - now <= WARNING_SECONDS {
        "expiringSoon"
    } else {
        "validBeyondWindow"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(hex: &str) -> Vec<u8> {
        hex.as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect()
    }

    #[test]
    fn extracts_real_synthetic_leaf_dates_and_rejects_truncation() {
        let utc = fixture(concat!(
            "3081e0308193a003020102020101300506032b6570301a3118301606035504030c0f",
            "666978747572652e696e76616c6964301e170d3236303130313030303030305a170d",
            "3237303133313132333435365a301a3118301606035504030c0f666978747572652e",
            "696e76616c6964302a300506032b657003210003a107bff3ce10be1d70dd18e74bc0",
            "9967e4d6309ba50d5f1ddc8664125531b8300506032b6570034100902fae732be207",
            "59fef30924f1a9bced8a7fd3f4f5f76a918ed5529466fc3d67e18c02103b72db152",
            "35d3206a9995f3b4c6f9a2fe9f7adfefca9443fa1fc0d06"
        ));
        let generalized = fixture(concat!(
            "3081e2308195a003020102020101300506032b6570301a3118301606035504030c0f",
            "666978747572652e696e76616c69643020170d3236303130313030303030305a180f",
            "32303530303133313132333435365a301a3118301606035504030c0f666978747572",
            "652e696e76616c6964302a300506032b657003210003a107bff3ce10be1d70dd18e7",
            "4bc09967e4d6309ba50d5f1ddc8664125531b8300506032b657003410055efedb5a2",
            "a66142f85e30c072c65357232d3b13ad1ffa8e2f829534ac120e6ad8c4865958979",
            "ef4054ef72f0da5d6b6eedf6de0c36e092f23b41ae300107d08"
        ));
        assert_eq!(expires_at(&utc), Some(1801398896));
        assert_eq!(expires_at(&generalized), Some(2527245296));
        for end in 0..utc.len() {
            assert_eq!(expires_at(&utc[..end]), None);
        }
        let mut trailing = utc;
        trailing.push(0);
        assert_eq!(expires_at(&trailing), None);
    }

    #[test]
    fn expiry_window_is_inclusive_and_missing_data_is_not_a_date() {
        assert_eq!(status(100, 100), "expired");
        assert_eq!(status(100, 101), "expiringSoon");
        assert_eq!(status(100, 100 + WARNING_SECONDS), "expiringSoon");
        assert_eq!(status(100, 101 + WARNING_SECONDS), "validBeyondWindow");
        assert_eq!(expires_at(&[]), None);
        assert_eq!(expires_at(&[0x30, 0x80]), None);
        assert_eq!(utc_time(&mut &b"\x17\x0d270229123456Z"[..]), None);
    }
}
