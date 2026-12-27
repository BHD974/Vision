use serde_json::Value;

/// Normalizes a positive Plex rating key without accepting arbitrary text.
pub(super) fn media_id(item: &Value) -> Option<String> {
    let value = item.get("ratingKey")?;
    let id = value
        .as_u64()
        .or_else(|| value.as_str()?.parse::<u64>().ok())
        .filter(|id| *id > 0)?;
    Some(id.to_string())
}

/// Only public provider identifiers are allowed in projected history.
pub(super) fn external_ids(item: &Value) -> Vec<&str> {
    item.get("Guid")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|id| id.get("id").and_then(Value::as_str))
        .filter(|id| {
            ["tmdb://", "tvdb://", "imdb://"].iter().any(|prefix| {
                id.strip_prefix(prefix).is_some_and(|value| {
                    !value.is_empty()
                        && value.len() <= 80
                        && value.is_ascii()
                        && value.bytes().all(|c| c.is_ascii_alphanumeric())
                })
            })
        })
        .take(8)
        .collect()
}

/// Preserves a provider history event key, including valid numeric identifiers.
pub(super) fn event_id(item: &Value) -> Option<String> {
    match item.get("historyKey")? {
        Value::String(value) if !value.is_empty() && value.len() <= 256 => Some(value.to_owned()),
        Value::Number(value) => value.as_u64().filter(|id| *id > 0).map(|id| id.to_string()),
        _ => None,
    }
}

/// Projects bounded non-empty genre labels from Plex events or metadata.
pub(super) fn genres(row: &Value) -> Option<Vec<&str>> {
    let tags = row["Genre"].as_array()?;
    let names: Vec<_> = tags
        .iter()
        .filter_map(|tag| tag["tag"].as_str())
        .map(str::trim)
        .filter(|tag| !tag.is_empty() && tag.len() <= 80 && !tag.chars().any(char::is_control))
        .take(32)
        .collect();
    (tags.is_empty() || !names.is_empty()).then_some(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn history_identifiers_accept_numeric_and_string_forms_without_hostile_values() {
        assert_eq!(
            media_id(&json!({"ratingKey":"0042"})).as_deref(),
            Some("42")
        );
        assert_eq!(media_id(&json!({"ratingKey":42})).as_deref(), Some("42"));
        for value in [
            json!(0),
            json!(-1),
            json!("https://example.org/42"),
            json!("42?token=secret"),
            json!(null),
        ] {
            assert_eq!(media_id(&json!({"ratingKey":value})), None);
        }
        assert_eq!(event_id(&json!({"historyKey":17})).as_deref(), Some("17"));
        assert_eq!(
            event_id(&json!({"historyKey":"/status/sessions/history/17"})).as_deref(),
            Some("/status/sessions/history/17")
        );
        assert_eq!(event_id(&json!({"historyKey":-1})), None);
    }
}
