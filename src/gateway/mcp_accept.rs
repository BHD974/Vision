//! Content negotiation for the JSON-only HTTP response transport.
use axum::http::{header::ACCEPT, HeaderMap};

/// Accepts historical clients with no preference and honors explicit JSON exclusions.
pub(super) fn accepts_json(headers: &HeaderMap) -> bool {
    if !headers.contains_key(ACCEPT) {
        return true;
    }
    let mut preferences = [None; 3];
    for field in &headers.get_all(ACCEPT) {
        let Ok(value) = field.to_str() else {
            return false;
        };
        for item in value.split(',') {
            let mut parts = item.split(';');
            let media = parts.next().unwrap_or_default().trim();
            let index = if media.eq_ignore_ascii_case("application/json") {
                0
            } else if media.eq_ignore_ascii_case("application/*") {
                1
            } else if media == "*/*" {
                2
            } else {
                continue;
            };
            let allowed = parts.all(|part| {
                let Some((name, value)) = part.split_once('=') else {
                    return false;
                };
                !name.trim().eq_ignore_ascii_case("q") || positive_quality(value.trim())
            });
            let previous = preferences[index].unwrap_or(false);
            preferences[index] = Some(previous || allowed);
        }
    }
    preferences.into_iter().flatten().next().unwrap_or(false)
}

fn positive_quality(value: &str) -> bool {
    let (whole, digits) = value.split_once('.').unwrap_or((value, ""));
    if digits.len() > 3 || !digits.bytes().all(|d| d.is_ascii_digit()) {
        return false;
    }
    let fraction = digits.bytes().any(|d| d != b'0');
    matches!((whole, fraction), ("1", false) | ("0", true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn most_specific_json_preference_wins() {
        let mut headers = HeaderMap::new();
        assert!(accepts_json(&headers));
        for (value, allowed) in [
            ("text/event-stream", false),
            ("application/json;q=0, */*", false),
            ("application/*;q=0.5", true),
            ("application/json;q=invalid", false),
            ("text/event-stream, Application/JSON", true),
        ] {
            headers.insert(ACCEPT, value.parse().unwrap());
            assert_eq!(accepts_json(&headers), allowed);
        }
    }
}
