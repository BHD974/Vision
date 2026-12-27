//! Local artist identity evidence from the configured Plex server only.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

fn artist_id(data: &Value, id: u64) -> Option<String> {
    let rows = data.pointer("/MediaContainer/Metadata")?.as_array()?;
    let row = rows.first().filter(|_| rows.len() == 1)?;
    if row["type"] != "artist" || super::history_ids::media_id(row)?.parse::<u64>().ok()? != id {
        return None;
    }
    let ids: BTreeSet<_> = row["Guid"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|guid| guid["id"].as_str())
        .chain(row["guid"].as_str())
        .filter_map(|guid| guid.strip_prefix("musicbrainz://"))
        .filter_map(crate::domain::music_rank::normalized_id)
        .collect();
    if ids.len() == 1 {
        ids.into_iter().next()
    } else {
        None
    }
}

pub(crate) async fn personal_artist_ids(c: &Shared, items: &mut [Value], expected: &str) {
    use sha2::{Digest, Sha256};
    let Some(settings) = c.plex.read().await.clone() else {
        return;
    };
    let connection = crate::security::crypto::lower_hex(&Sha256::digest(
        serde_json::to_vec(&(&settings.url, &settings.api_key)).unwrap_or_default(),
    ));
    if connection != expected {
        return;
    }
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    let mut ids = BTreeMap::new();
    for key in items
        .iter()
        .filter_map(|item| item["artistProviderKey"].as_u64())
    {
        if key == 0 || ids.contains_key(&key) {
            continue;
        }
        if ids.len() >= 8 || tokio::time::Instant::now() >= deadline {
            break;
        }
        let path = format!("/library/metadata/{key}?includeGuids=1");
        let attempt =
            deadline.min(tokio::time::Instant::now() + std::time::Duration::from_millis(500));
        let result = tokio::time::timeout_at(
            attempt,
            super::client::read(&settings, &path, c.network_policy),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .and_then(|data| artist_id(&data, key));
        ids.insert(key, result);
    }
    if c.plex
        .read()
        .await
        .as_ref()
        .is_none_or(|current| current.url != settings.url || current.api_key != settings.api_key)
    {
        return;
    }
    for item in items {
        if let Some(id) = item["artistProviderKey"]
            .as_u64()
            .and_then(|key| ids.get(&key))
            .and_then(Option::as_ref)
        {
            item["artistMusicBrainzId"] = json!(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_unique_artist_guid_from_matching_provider_row_is_accepted() {
        let id = "12345678-1234-1234-1234-123456789abc";
        let other = "87654321-1234-1234-1234-123456789abc";
        let mut data = json!({"MediaContainer":{"Metadata":[
            {"type":"artist","ratingKey":"7","Guid":[{"id":format!("musicbrainz://{id}")}]}
        ]}});
        assert_eq!(artist_id(&data, 7).as_deref(), Some(id));
        assert!(artist_id(&data, 8).is_none());
        data["MediaContainer"]["Metadata"][0]["type"] = json!("album");
        assert!(artist_id(&data, 7).is_none());
        data["MediaContainer"]["Metadata"][0]["type"] = json!("artist");
        data["MediaContainer"]["Metadata"][0]["guid"] = json!(format!("musicbrainz://{other}"));
        assert!(artist_id(&data, 7).is_none());
    }
}
