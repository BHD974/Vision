use super::client::{read, valid_settings};
use super::*;

const MAX_AUDIO_METADATA_READS: usize = 8;
const AUDIO_METADATA_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);
const AUDIO_METADATA_BUDGET: std::time::Duration = std::time::Duration::from_secs(5);

pub(super) fn account_name(accounts: &Value, id: u64) -> Option<&str> {
    accounts
        .pointer("/MediaContainer/Account")?
        .as_array()?
        .iter()
        .find(|a| {
            a["id"].as_u64() == Some(id)
                || a["id"].as_str().and_then(|s| s.parse::<u64>().ok()) == Some(id)
        })
        .and_then(|a| a["name"].as_str().or_else(|| a["title"].as_str()))
        .filter(|s| !s.trim().is_empty() && s.len() <= 256)
}

pub(super) async fn enrich_accounts(s: &RadarrSettings, policy: NetworkPolicy, page: &mut Value) {
    let accounts = read(s, "/accounts", policy).await.unwrap_or(Value::Null);
    if let Some(items) = page["items"].as_array_mut() {
        for item in items {
            if let Some(id) = item["accountId"].as_u64() {
                if item["user"].is_null() {
                    item["user"] = json!(account_name(&accounts, id));
                }
            }
        }
    }
}

/// Resolve only provider-declared thumbnails bound to the item or its declared parent. Never proxy arbitrary URLs.
fn poster_path(media: &Value, id: u64) -> Option<String> {
    let entries = media.pointer("/MediaContainer/Metadata")?.as_array()?;
    let item = entries.iter().find(|item| {
        item.get("ratingKey").and_then(|value| {
            value
                .as_u64()
                .or_else(|| value.as_str()?.parse::<u64>().ok())
        }) == Some(id)
    })?;
    let parent_id = |key: &str| {
        item[key]
            .as_u64()
            .or_else(|| item[key].as_str()?.parse::<u64>().ok())
            .filter(|id| *id > 0)
    };
    let candidates = match item["type"].as_str() {
        Some("track") => [
            ("parentThumb", parent_id("parentRatingKey")),
            ("thumb", Some(id)),
            ("grandparentThumb", parent_id("grandparentRatingKey")),
        ],
        Some("episode") => [
            ("grandparentThumb", parent_id("grandparentRatingKey")),
            ("parentThumb", parent_id("parentRatingKey")),
            ("thumb", Some(id)),
        ],
        _ => [("thumb", Some(id)), ("", None), ("", None)],
    };
    candidates.iter().find_map(|(field, owner)| {
        let owner = (*owner)?;
        let candidate = item[*field].as_str()?;
        let base = format!("/library/metadata/{owner}/thumb");
        if candidate == base {
            return Some(candidate.to_owned());
        }
        let revision = candidate.strip_prefix(&base)?.strip_prefix('/')?;
        (!revision.is_empty()
            && revision.len() <= 32
            && revision.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| candidate.to_owned())
    })
}

pub(crate) async fn poster(
    State(c): State<Shared>,
    Path(id): Path<u64>,
) -> Result<axum::response::Response, ApiError> {
    use axum::response::IntoResponse;
    if id == 0 {
        return Err(error(StatusCode::BAD_REQUEST, "Identifiant Plex invalide"));
    }
    let s = c
        .plex
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Plex non configuré"))?;
    if !valid_settings(&s, c.network_policy) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Configuration Plex invalide",
        ));
    }
    let mut token = header::HeaderValue::from_str(&s.api_key)
        .map_err(|_| error(StatusCode::BAD_REQUEST, "Token Plex invalide"))?;
    token.set_sensitive(true);
    let details = read(&s, &format!("/library/metadata/{id}"), c.network_policy).await?;
    let path = poster_path(&details, id)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Affiche Plex absente"))?;
    let mut response = safe_client_with_policy(&s.url, c.network_policy)
        .await?
        .get(format!("{}{}", s.url.trim_end_matches('/'), path))
        .header("X-Plex-Token", token)
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Affiche Plex indisponible"))?;
    if !response.status().is_success() {
        return Err(error(StatusCode::NOT_FOUND, "Affiche Plex indisponible"));
    }
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    if !matches!(
        content_type.as_str(),
        "image/jpeg" | "image/png" | "image/webp"
    ) {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Format d’affiche Plex invalide",
        ));
    }
    const MAX_POSTER_BYTES: usize = 5 * 1024 * 1024;
    if response
        .content_length()
        .is_some_and(|n| n > MAX_POSTER_BYTES as u64)
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Affiche Plex trop volumineuse",
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Affiche Plex interrompue"))?
    {
        if bytes.len().saturating_add(chunk.len()) > MAX_POSTER_BYTES {
            return Err(error(
                StatusCode::BAD_GATEWAY,
                "Affiche Plex trop volumineuse",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "private, no-store".to_owned()),
        ],
        bytes,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn poster_path_accepts_only_matching_metadata_thumbnail() {
        let input = json!({"MediaContainer":{"Metadata":[{"ratingKey":"42","thumb":"/library/metadata/42/thumb/1700000000"}]}});
        assert_eq!(
            poster_path(&input, 42).as_deref(),
            Some("/library/metadata/42/thumb/1700000000")
        );
        assert!(poster_path(&input, 43).is_none());
        let unversioned = json!({"MediaContainer":{"Metadata":[{"ratingKey":"42","thumb":"/library/metadata/42/thumb"}]}});
        assert_eq!(
            poster_path(&unversioned, 42).as_deref(),
            Some("/library/metadata/42/thumb")
        );
        let query = json!({"MediaContainer":{"Metadata":[{"ratingKey":"42","thumb":"/library/metadata/42/thumb?url=private"}]}});
        assert!(poster_path(&query, 42).is_none());
        let unsafe_path = json!({"MediaContainer":{"Metadata":[{"ratingKey":"42","thumb":"http://127.0.0.1/private"}]}});
        assert!(poster_path(&unsafe_path, 42).is_none());
        let cross_item = json!({"MediaContainer":{"Metadata":[{"ratingKey":"42","thumb":"/library/metadata/43/thumb/1700000000"}]}});
        assert!(poster_path(&cross_item, 42).is_none());
    }

    #[test]
    fn poster_path_accepts_declared_album_thumbnail_only() {
        let mut data = json!({"MediaContainer":{"Metadata":[{
            "ratingKey":"42","type":"track","parentRatingKey":"43",
            "parentThumb":"/library/metadata/43/thumb/123"
        }]}});
        assert_eq!(
            poster_path(&data, 42).as_deref(),
            Some("/library/metadata/43/thumb/123")
        );
        data["MediaContainer"]["Metadata"][0]["parentRatingKey"] = json!("44");
        assert!(poster_path(&data, 42).is_none());
    }

    #[test]
    fn accounts_match_exact_ids_only() {
        let data = json!({"MediaContainer":{"Account":[{"id":"7","name":"Viewer"},{"id":8,"name":"Other"}]}});
        assert_eq!(account_name(&data, 7), Some("Viewer"));
        assert_eq!(account_name(&data, 9), None);
    }
}

/// Recognizes explicitly named audiobook libraries without guessing from track titles.
pub(super) fn is_audiobook(item: &Value) -> bool {
    item["librarySectionTitle"].as_str().is_some_and(|title| {
        let title = title.to_lowercase();
        ["audiobook", "audio book", "livre audio", "livres audio"]
            .iter()
            .any(|marker| title.contains(marker))
    })
}

/// Projects a playback type while keeping audiobooks out of music classification.
pub(super) fn playback_type(item: &Value) -> Value {
    if is_audiobook(item) && matches!(item["type"].as_str(), Some("track" | "album")) {
        json!("audiobook")
    } else {
        item["type"].clone()
    }
}

/// Enrich a projected history entry only from matching Plex metadata.
fn apply_history_metadata(item: &mut Value, details: &Value, id: u64) {
    let Some(metadata) = details
        .pointer("/MediaContainer/Metadata")
        .and_then(Value::as_array)
        .and_then(|entries| {
            entries.iter().find(|entry| {
                entry["ratingKey"]
                    .as_u64()
                    .or_else(|| entry["ratingKey"].as_str()?.parse().ok())
                    == Some(id)
            })
        })
    else {
        return;
    };
    if is_audiobook(metadata) {
        item["type"] = json!("audiobook");
        item["album"] = Value::Null;
        item["artist"] = Value::Null;
    } else {
        let (album, artist) = music_identity(metadata);
        if item["album"].is_null() {
            item["album"] = json!(album);
        }
        if item["artist"].is_null() {
            item["artist"] = json!(artist);
        }
    }
    if let Some(poster) = super::catalog::history_poster_id(metadata) {
        item["posterId"] = json!(poster);
    }
}

fn needs_audio_metadata(item: &Value, id: u64) -> bool {
    let identity_complete = ["album", "artist"].iter().all(|field| {
        item[*field]
            .as_str()
            .is_some_and(|value| !value.trim().is_empty())
    });
    let poster = item["posterId"].as_u64().unwrap_or(0);
    let poster_complete = poster > 0 && (item["type"] != "track" || poster != id);
    !identity_complete || !poster_complete
}

/// Bounded read-only enrichment of sparse audio history records.
pub(super) async fn enrich_audio_history(
    s: &RadarrSettings,
    policy: NetworkPolicy,
    page: &mut Value,
) {
    let Some(items) = page["items"].as_array_mut() else {
        return;
    };
    let mut cache = std::collections::HashMap::new();
    let deadline = tokio::time::Instant::now() + AUDIO_METADATA_BUDGET;
    for item in items.iter_mut() {
        if !matches!(item["type"].as_str(), Some("track" | "album")) {
            continue;
        }
        let Some(id) = item["mediaId"]
            .as_u64()
            .or_else(|| item["mediaId"].as_str()?.parse::<u64>().ok())
            .filter(|id| *id > 0)
        else {
            continue;
        };
        if !needs_audio_metadata(item, id) {
            continue;
        }
        if !cache.contains_key(&id) && cache.len() >= MAX_AUDIO_METADATA_READS {
            continue;
        }
        if let std::collections::hash_map::Entry::Vacant(entry) = cache.entry(id) {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                break;
            }
            let details = tokio::time::timeout(
                AUDIO_METADATA_TIMEOUT.min(remaining),
                read(s, &format!("/library/metadata/{id}"), policy),
            )
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(Value::Null);
            entry.insert(details);
        }
        if let Some(details) = cache.get(&id) {
            apply_history_metadata(item, details, id);
        }
    }
}

pub(super) fn music_identity(item: &Value) -> (Option<&str>, Option<&str>) {
    fn field<'a>(item: &'a Value, key: &str) -> Option<&'a str> {
        item[key]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.chars().count() <= 256)
    }
    if is_audiobook(item) {
        return (None, None);
    }
    match item["type"].as_str() {
        Some("track") => (field(item, "parentTitle"), field(item, "grandparentTitle")),
        Some("album") => (field(item, "title"), field(item, "parentTitle")),
        _ => (None, None),
    }
}

#[cfg(test)]
#[test]
fn music_identity_preserves_album_and_artist_without_guessing() {
    let track =
        json!({"type":"track","title":"Song","parentTitle":"Album","grandparentTitle":"Artist"});
    assert_eq!(music_identity(&track), (Some("Album"), Some("Artist")));
    let album = json!({"type":"album","title":"Album","parentTitle":"Artist"});
    assert_eq!(music_identity(&album), (Some("Album"), Some("Artist")));
    assert_eq!(
        music_identity(&json!({"type":"movie","title":"Album"})),
        (None, None)
    );
    assert_eq!(
        music_identity(&json!({"type":"track","parentTitle":"Album"})),
        (Some("Album"), None)
    );
}

#[cfg(test)]
#[test]
fn audiobook_library_excludes_music_catalogue_identity() {
    let item = json!({"type":"track","parentTitle":"Book","grandparentTitle":"Author","librarySectionTitle":"Livres audio"});
    assert_eq!(music_identity(&item), (None, None));
    assert_eq!(playback_type(&item), json!("audiobook"));
    assert_eq!(playback_type(&json!({"type":"track"})), json!("track"));
}

#[cfg(test)]
#[test]
fn sparse_audio_history_enrichment_uses_matching_metadata() {
    let mut item = json!({"type":"track","mediaId":"42"});
    let details = json!({"MediaContainer":{"Metadata":[{
        "ratingKey":"42","type":"track","parentRatingKey":"43",
        "parentTitle":"Album","grandparentTitle":"Artist"
    }]}});
    apply_history_metadata(&mut item, &details, 99);
    assert!(item["album"].is_null());
    apply_history_metadata(&mut item, &details, 42);
    assert_eq!(item["album"], "Album");
    assert_eq!(item["artist"], "Artist");
    assert_eq!(item["posterId"], 43);
}

#[cfg(test)]
#[test]
fn archive_audio_enrichment_skips_complete_entries_without_hiding_sparse_ids() {
    let complete =
        json!({"type":"track","mediaId":"42","posterId":43,"album":"8 Mile","artist":"Eminem"});
    let sparse = json!({"type":"track","mediaId":"42","posterId":42});
    assert!(!needs_audio_metadata(&complete, 42));
    assert!(needs_audio_metadata(&sparse, 42));
}
