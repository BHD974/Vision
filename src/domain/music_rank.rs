use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;

/// Controls the identity namespace searched by Vision Music Discovery.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum SearchKind {
    #[default]
    Artist,
    Song,
    Album,
}

/// Canonicalizes a MusicBrainz UUID without allowing arbitrary upstream IDs.
pub(crate) fn normalized_id(id: &str) -> Option<String> {
    if id.len() != 36
        || !id.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
    {
        return None;
    }
    Some(id.to_ascii_lowercase())
}

/// Preserves provider order and the first edition for each provider artist.
pub(crate) fn native_results(items: &[Value]) -> Vec<&Value> {
    let mut seen = HashSet::new();
    items
        .iter()
        .filter(|item| {
            item["deezerId"]
                .as_u64()
                .is_some_and(|id| id > 0 && seen.insert(id))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn native_order_preserves_first_artist_and_cover_even_without_mbid() {
        let items = vec![
            json!({"deezerId":259,"artistName":"Michael Jackson","matchedTitle":"Thriller","imageUrl":"first"}),
            json!({"deezerId":259,"artistName":"Michael Jackson","matchedTitle":"Thriller Deluxe","imageUrl":"second"}),
            json!({"deezerId":42,"artistName":"Another Artist","foreignArtistId":"12345678-1234-1234-1234-123456789abc"}),
        ];
        let result = native_results(&items);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0]["artistName"], "Michael Jackson");
        assert_eq!(result[0]["imageUrl"], "first");
        assert!(result[0]["foreignArtistId"].is_null());
        assert_eq!(result[1]["deezerId"], 42);
    }
}
