use crate::domain::music_rank::{normalized_id, SearchKind};
use crate::{
    arr_client::{ArrClient, ReadErrors},
    error,
    models::Shared,
    ApiError,
};
use axum::{
    extract::{Query, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

#[path = "lidarr/add.rs"]
pub(crate) mod add;
#[path = "lidarr/musicbrainz.rs"]
mod musicbrainz;
#[path = "lidarr/options.rs"]
pub(crate) mod options;

const ERRORS: ReadErrors = ReadErrors {
    transport: "Lidarr inaccessible",
    status: "Lidarr a refusé la connexion",
    json: "Réponse Lidarr invalide",
};

#[derive(Deserialize)]
pub(crate) struct ArtistQuery {
    query: String,
    #[serde(default)]
    kind: SearchKind,
    #[serde(default)]
    preview: bool,
}

fn identity(item: &Value) -> Option<String> {
    normalized_id(item.get("foreignArtistId")?.as_str()?)
}

fn artist_artwork(item: &Value) -> Option<String> {
    let images = item.get("images").and_then(Value::as_array);
    let candidates = images
        .into_iter()
        .flatten()
        .filter(|image| {
            matches!(
                image.get("coverType").and_then(Value::as_str),
                Some("poster" | "fanart")
            )
        })
        .filter_map(|image| image.get("remoteUrl").and_then(Value::as_str));
    candidates
        .chain(item.get("imageUrl").and_then(Value::as_str))
        .find_map(|raw| {
            let url = url::Url::parse(raw).ok()?;
            if url.scheme() != "https"
                || !matches!(
                    url.host_str(),
                    Some("assets.fanart.tv" | "cdn-images.dzcdn.net")
                )
                || url.port().is_some()
                || !url.username().is_empty()
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
                || url.path().contains("2a96cbd8b46e442fc41c2b86b821562f")
            {
                return None;
            }
            Some(url.to_string())
        })
}

fn project_artist(item: &Value, existing: &HashSet<String>) -> Option<Value> {
    let id = identity(item);
    if id.is_none()
        && !(item["source"] == "deezer" && item["deezerId"].as_u64().is_some_and(|id| id > 0))
    {
        return None;
    }
    let name = item.get("artistName")?.as_str()?;
    if name.trim().is_empty() {
        return None;
    }
    let mut result = json!({
        "foreignArtistId": id,
        "artistName": name,
        "disambiguation": item.get("disambiguation").and_then(Value::as_str),
        "artistType": item.get("artistType").and_then(Value::as_str),
        "alreadyAdded": id.as_ref().is_some_and(|id| existing.contains(id)),
        "identityVerified": id.is_some(),
        "deezerId": item["deezerId"].as_u64()
    });
    for key in ["matchedTitle", "matchType", "source", "artworkSource"] {
        if let Some(value) = item.get(key).and_then(Value::as_str) {
            result[key] = json!(value);
        }
    }
    if let Some(image) = artist_artwork(item) {
        result["imageUrl"] = json!(image);
    }
    for key in ["listeners", "fanCount", "popularity"] {
        if let Some(count) = item.get(key).and_then(Value::as_u64) {
            result[key] = json!(count);
        }
    }
    if let Some(rank) = item.get("sourceRank").and_then(Value::as_u64) {
        result["sourceRank"] = json!(rank);
    }
    Some(result)
}

/// Enriches provider candidates without changing their order.
pub(crate) async fn resolve_candidates(
    state: &Shared,
    settings: &crate::models::RadarrSettings,
    candidates: &mut [Value],
) {
    let mut seen = HashSet::new();
    let mut tasks = tokio::task::JoinSet::new();
    let mut resolved = std::collections::HashMap::new();
    for item in candidates.iter() {
        let Some(id) = item["deezerId"].as_u64() else {
            continue;
        };
        let Some(name) = item["artistName"].as_str().map(str::to_owned) else {
            continue;
        };
        if !seen.insert(id) {
            continue;
        }
        let cache_key = format!("identity:deezer:{id}");
        let cached = {
            let cache = state.music_cache.lock().await;
            cache.get(&cache_key).and_then(|(at, entries)| {
                let mbid = entries.first().and_then(identity);
                let ttl = if mbid.is_some() { 300 } else { 60 };
                (at.elapsed() < Duration::from_secs(ttl)).then_some(mbid)
            })
        };
        if let Some(result) = cached {
            resolved.insert(id, result);
            continue;
        }
        if seen.len() > 16 {
            break;
        }
        let state = state.clone();
        let settings = settings.clone();
        tasks.spawn(async move {
            let result = tokio::time::timeout(Duration::from_secs(8), async {
                let client = ArrClient::new(&settings, state.network_policy).await.ok()?;
                let items = client
                    .get_json_with_text_query::<Vec<Value>>(
                        "/api/v1/artist/lookup",
                        &[("term", name.as_str())],
                        ERRORS,
                    )
                    .await
                    .ok()?;
                let matching: HashSet<_> = items
                    .iter()
                    .filter(|item| {
                        item["artistName"]
                            .as_str()
                            .is_some_and(|label| label.trim().eq_ignore_ascii_case(name.trim()))
                    })
                    .filter_map(identity)
                    .collect();
                if matching.len() == 1 {
                    return matching.into_iter().next();
                }
                if matching.is_empty() {
                    return None;
                }
                musicbrainz::resolve_deezer(id, &state.musicbrainz_gate)
                    .await
                    .ok()
                    .flatten()
                    .filter(|mbid| matching.contains(mbid))
            })
            .await
            .ok()
            .flatten();
            {
                let mut cache = state.music_cache.lock().await;
                if cache.len() >= 80 {
                    cache.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(60));
                }
                if cache.len() < 80 {
                    cache.insert(
                        cache_key,
                        (Instant::now(), vec![json!({"foreignArtistId":result})]),
                    );
                }
            }
            (id, result)
        });
        if tasks.len() >= 4 {
            if let Some(Ok((id, result))) = tasks.join_next().await {
                resolved.insert(id, result);
            }
        }
    }
    while let Some(outcome) = tasks.join_next().await {
        if let Ok((id, result)) = outcome {
            resolved.insert(id, result);
        }
    }
    for item in candidates {
        if let Some(Some(mbid)) = item["deezerId"].as_u64().and_then(|id| resolved.get(&id)) {
            item["foreignArtistId"] = json!(mbid);
        }
    }
}

/// Returns only aggregate library counts for the read-only Gateway.
pub(crate) async fn gateway_library_summary(config: Shared) -> Result<Value, ApiError> {
    let settings = config
        .lidarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Lidarr non configuré"))?;
    let client = ArrClient::new(&settings, config.network_policy).await?;
    let artists: Vec<Value> = client.get_json("/api/v1/artist", ERRORS).await?;
    Ok(json!({"availability":"confirmed","count":artists.len(),"unit":"artists"}))
}

/// Searches only the local artist inventory, without external lookup or writes.
pub(crate) async fn gateway_artist_search(config: Shared, query: &str) -> Result<Value, ApiError> {
    let settings = config
        .lidarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Lidarr non configuré"))?;
    let client = ArrClient::new(&settings, config.network_policy).await?;
    let artists: Vec<Value> = client.get_json("/api/v1/artist", ERRORS).await?;
    Ok(gateway_artist_projection(&artists, query))
}

fn gateway_artist_projection(artists: &[Value], query: &str) -> Value {
    let query = query.to_lowercase();
    let mut matching = artists.iter().filter(|artist| {
        artist["artistName"]
            .as_str()
            .is_some_and(|name| name.to_lowercase().contains(&query))
    });
    let results: Vec<Value> = matching
        .by_ref()
        .take(20)
        .map(|artist| {
            json!({"id":artist["id"].as_u64(),"artistName":artist["artistName"].as_str(),
                "foreignArtistId":identity(artist),"monitored":artist["monitored"].as_bool()})
        })
        .collect();
    json!({"availability":"confirmed","matches":results,"hasMore":matching.next().is_some(),"readOnly":true})
}

#[cfg(test)]
#[test]
fn gateway_artist_search_hides_private_fields() {
    let artists = vec![json!({"id":1,"artistName":"Michael Jackson","path":"/private"})];
    let result = gateway_artist_projection(&artists, "JACKSON");
    assert_eq!(result["matches"][0]["id"], 1);
    assert!(!result.to_string().contains("/private"));
}

/// Looks up artists and checks their MusicBrainz identities against Lidarr's library.
pub(crate) async fn search(
    State(config): State<Shared>,
    Query(params): Query<ArtistQuery>,
) -> Result<Json<Value>, ApiError> {
    let query = params.query.trim();
    if query.is_empty() || query.len() > 200 || query.chars().any(char::is_control) {
        return Err(error(StatusCode::BAD_REQUEST, "Recherche Lidarr invalide"));
    }
    let settings = config
        .lidarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Lidarr non configuré"))?;
    let client = ArrClient::new(&settings, config.network_policy).await?;
    let artists: Vec<Value> = client.get_json("/api/v1/artist", ERRORS).await?;
    let existing: HashSet<_> = artists.iter().filter_map(identity).collect();
    let key = format!(
        "{}:{}",
        match params.kind {
            SearchKind::Artist => "artist",
            SearchKind::Song => "song",
            SearchKind::Album => "album",
        },
        query.to_lowercase()
    );
    if let Some((at, cached)) = config.music_cache.lock().await.get(&key) {
        if at.elapsed() < Duration::from_secs(300) {
            let results = cached
                .iter()
                .filter_map(|item| project_artist(item, &existing))
                .collect::<Vec<_>>();
            return Ok(Json(json!({"results":results,"cached":true})));
        }
    }
    let preview_key = format!("preview:{key}");
    let cached_preview = {
        let cache = config.music_cache.lock().await;
        cache
            .get(&preview_key)
            .filter(|(at, _)| at.elapsed() < Duration::from_secs(60))
            .map(|(_, items)| items.clone())
    };
    let mut supplementary = match cached_preview {
        Some(items) => items,
        None => crate::deezer::search(&config, query, params.kind).await?,
    };
    if !params.preview {
        resolve_candidates(&config, &settings, &mut supplementary).await;
    }
    let merged: Vec<_> = crate::domain::music_rank::native_results(&supplementary)
        .into_iter()
        .filter_map(|item| project_artist(item, &HashSet::new()))
        .collect();
    if !merged.is_empty() {
        let mut cache = config.music_cache.lock().await;
        cache.retain(|_, (time, _)| time.elapsed() < Duration::from_secs(300));
        if cache.len() >= 80 {
            cache.clear();
        }
        let cache_key = if params.preview { preview_key } else { key };
        cache.insert(cache_key, (Instant::now(), merged.clone()));
    }
    let results = merged
        .iter()
        .filter_map(|item| project_artist(item, &existing))
        .collect::<Vec<_>>();
    Ok(Json(json!({"results": results})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artwork_accepts_artist_images_and_rejects_private_urls() {
        let item = json!({"images":[{"coverType":"poster","remoteUrl":"https://assets.fanart.tv/example.jpg"}]});
        assert!(artist_artwork(&item).is_some());
        assert!(artist_artwork(&json!({"imageUrl":"https://127.0.0.1/image"})).is_none());
        assert!(artist_artwork(
            &json!({"imageUrl":"https://cdn-images.dzcdn.net.evil.org/images/artist/abc"})
        )
        .is_none());
    }

    #[test]
    fn search_kind_defaults_to_artist_and_rejects_unknown_options() {
        let default: ArtistQuery = serde_json::from_value(json!({"query":"Echo"})).unwrap();
        assert!(matches!(default.kind, SearchKind::Artist));
        let song: ArtistQuery =
            serde_json::from_value(json!({"query":"Echo","kind":"song"})).unwrap();
        assert!(matches!(song.kind, SearchKind::Song));
        assert!(
            serde_json::from_value::<ArtistQuery>(json!({"query":"Echo","kind":"track"})).is_err()
        );
    }

    #[test]
    fn unresolved_deezer_candidate_remains_visible_without_mbid() {
        let item = json!({"artistName":"Example","source":"deezer","deezerId":42});
        let result = project_artist(&item, &HashSet::new()).unwrap();
        assert!(result["foreignArtistId"].is_null());
        assert_eq!(result["identityVerified"], false);
        assert_eq!(result["alreadyAdded"], false);
    }

    #[test]
    fn artist_projection_checks_identity_and_hides_private_fields() {
        let id = "12345678-1234-1234-1234-123456789abc";
        let existing = HashSet::from([id.to_string()]);
        let item = json!({
            "foreignArtistId": id.to_ascii_uppercase(),
            "artistName": "Example",
            "path": "/private"
        });
        let result = project_artist(&item, &existing).unwrap();
        assert_eq!(result["alreadyAdded"], true);
        assert!(result.get("path").is_none());
        assert!(identity(&json!({"foreignArtistId": "invalid"})).is_none());
    }
}
