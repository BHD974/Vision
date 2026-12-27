//! Stateless version selection for the initialize handshake.
use serde_json::Value;

const PREFERRED: &str = "2025-11-25";
/// Revisions available for initialize and admin diagnostics.
pub(super) const SUPPORTED: &[&str] = &[PREFERRED, "2025-06-18", "2025-03-26"];

/// Counter-proposes a supported revision only for well-formed dates.
pub(super) fn negotiate(value: &Value) -> Option<&'static str> {
    let requested = value.as_str()?;
    if let Some(&version) = SUPPORTED.iter().find(|&&v| v == requested) {
        return Some(version);
    }
    valid_revision(requested).then_some(PREFERRED)
}

/// Requires usable client metadata without relying on a particular product name.
pub(super) fn valid_client(info: &Value) -> bool {
    ["name", "version"].iter().all(|key| {
        info[*key]
            .as_str()
            .is_some_and(|text| !text.trim().is_empty() && !text.chars().any(char::is_control))
    })
}

fn valid_revision(value: &str) -> bool {
    if value.len() != 10 || !value.is_ascii() {
        return false;
    }
    let bytes = value.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let number = |part: &str| {
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse::<u16>().ok())
            .flatten()
    };
    let (Some(year), Some(month), Some(day)) = (
        number(&value[..4]),
        number(&value[5..7]),
        number(&value[8..]),
    ) else {
        return false;
    };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return false,
    };
    year > 0 && (1..=days).contains(&day)
}

/// Legacy clients omit the header. Follow-up requests cannot renegotiate.
pub(super) fn accepts_header(headers: &axum::http::HeaderMap) -> bool {
    let mut values = headers.get_all("mcp-protocol-version").iter();
    let Some(value) = values.next() else {
        return true;
    };
    values.next().is_none() && value.to_str().is_ok_and(|v| SUPPORTED.contains(&v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn follow_up_versions_are_independent_and_unambiguous() {
        let mut headers = axum::http::HeaderMap::new();
        let key = "mcp-protocol-version";
        assert!(accepts_header(&headers));
        headers.insert(key, "2099-12-31".parse().unwrap());
        assert!(!accepts_header(&headers));
        headers.insert(key, PREFERRED.parse().unwrap());
        assert!(accepts_header(&headers));
        headers.append(key, PREFERRED.parse().unwrap());
        assert!(!accepts_header(&headers));
    }

    #[test]
    fn selects_supported_or_counter_proposes_without_state() {
        for version in SUPPORTED {
            assert_eq!(negotiate(&json!(version)), Some(*version));
        }
        for revision in ["2099-12-31", "2024-11-05", "2000-02-29"] {
            assert_eq!(negotiate(&json!(revision)), Some(PREFERRED));
        }
    }

    #[test]
    fn rejects_missing_mistyped_and_invalid_revisions() {
        let cases = json!([
            null,
            false,
            42,
            {},
            [],
            "",
            " 2025-03-26",
            "2025/03/26",
            "2025-00-01",
            "2025-04-31",
            "2100-02-29",
            "2025-01-00",
            "2025-+1-01",
            "2025-01-99",
            "0000-01-01",
            "ééééé"
        ]);
        for value in cases.as_array().unwrap() {
            assert_eq!(negotiate(value), None);
        }
    }
}
