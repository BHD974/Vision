use crate::{
    domain::music_rank::SearchKind, error, models::Shared, security::network::safe_deezer_client,
    ApiError,
};
use axum::{
    extract::{Query, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

#[path = "deezer/discovery.rs"]
mod discovery;
pub(crate) use discovery::music_discovery;

const API_URL: &str = "https://api.deezer.com";
const MAX_RESPONSE_BYTES: usize = 512 * 1024;
const MAX_RESULTS: usize = 30;
const MIN_INTERVAL: Duration = Duration::from_millis(350);
const MAX_QUEUE_DELAY: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DeezerSettings {
    pub(crate) enabled: bool,
}

impl Default for DeezerSettings {
    fn default() -> Self {
        Self { enabled: true }
    }
}

fn approved_artwork(raw: &str) -> Option<String> {
    let url = url::Url::parse(raw).ok()?;
    if url.scheme() != "https"
        || url.host_str() != Some("cdn-images.dzcdn.net")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.path().starts_with("/images/")
        || url
            .path()
            .split('/')
            .any(|part| part == "00000000000000000000000000000000")
    {
        return None;
    }
    Some(url.to_string())
}

async fn throttle(c: &Shared) -> Result<(), ApiError> {
    let mut slot = c.deezer_gate.lock().await;
    let now = Instant::now();
    let next = slot
        .map(|previous| (previous + MIN_INTERVAL).max(now))
        .unwrap_or(now);
    if next.duration_since(now) > MAX_QUEUE_DELAY {
        return Err(error(
            StatusCode::TOO_MANY_REQUESTS,
            "Deezer : trop de recherches simultanées",
        ));
    }
    *slot = Some(next);
    drop(slot);
    tokio::time::sleep_until(tokio::time::Instant::from_std(next)).await;
    Ok(())
}

async fn request(c: &Shared, path: &str, query: Option<&str>) -> Result<Value, ApiError> {
    if !c.deezer.read().await.enabled {
        return Err(error(StatusCode::SERVICE_UNAVAILABLE, "Deezer désactivé"));
    }
    throttle(c).await?;
    if !c.deezer.read().await.enabled {
        return Err(error(StatusCode::SERVICE_UNAVAILABLE, "Deezer désactivé"));
    }
    let client = safe_deezer_client().await?;
    let mut builder = client.get(format!("{API_URL}{path}"));
    if let Some(q) = query {
        builder = builder.query(&[("q", q), ("limit", "30")]);
    }
    let response = builder.send().await.map_err(|failure| {
        error(
            StatusCode::BAD_GATEWAY,
            if failure.is_timeout() {
                "Deezer : délai dépassé"
            } else {
                "Deezer : connexion impossible"
            },
        )
    })?;
    if response
        .content_length()
        .is_some_and(|len| len > MAX_RESPONSE_BYTES as u64)
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Deezer : réponse trop volumineuse",
        ));
    }
    let status = response.status();
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(error(
            StatusCode::TOO_MANY_REQUESTS,
            "Deezer : quota atteint",
        ));
    }
    let mut response = response;
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Deezer : lecture interrompue"))?
    {
        if bytes.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
            return Err(error(
                StatusCode::BAD_GATEWAY,
                "Deezer : réponse trop volumineuse",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    let body: Value = serde_json::from_slice(&bytes)
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Deezer : JSON invalide"))?;
    if let Some(code) = body.pointer("/error/code").and_then(Value::as_u64) {
        return Err(error(
            if matches!(code, 4 | 700) || status == StatusCode::TOO_MANY_REQUESTS {
                StatusCode::TOO_MANY_REQUESTS
            } else {
                StatusCode::BAD_GATEWAY
            },
            if matches!(code, 4 | 700) {
                "Deezer : quota atteint"
            } else {
                "Deezer : réponse API refusée"
            },
        ));
    }
    if !status.is_success() {
        return Err(error(StatusCode::BAD_GATEWAY, "Deezer : erreur HTTP"));
    }
    Ok(body)
}

fn project(body: &Value, kind: SearchKind) -> Result<Vec<Value>, ApiError> {
    let entries = body
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Deezer : catalogue invalide"))?;
    let mut result = Vec::new();
    for (index, item) in entries.iter().take(MAX_RESULTS).enumerate() {
        let (artist, title, image, fan_count, popularity) = match kind {
            SearchKind::Artist => (
                item,
                None,
                item.get("picture_xl").and_then(Value::as_str),
                item.get("nb_fan").and_then(Value::as_u64),
                None,
            ),
            SearchKind::Album => (
                item.get("artist").unwrap_or(item),
                item.get("title").and_then(Value::as_str),
                item.get("cover_xl").and_then(Value::as_str),
                None,
                item.get("fans").and_then(Value::as_u64),
            ),
            SearchKind::Song => (
                item.get("artist").unwrap_or(item),
                item.get("title").and_then(Value::as_str),
                item.pointer("/album/cover_xl").and_then(Value::as_str),
                None,
                item.get("rank").and_then(Value::as_u64),
            ),
        };
        let Some(name) = artist.get("name").and_then(Value::as_str) else {
            continue;
        };
        if name.trim().is_empty() || name.len() > 200 || name.chars().any(char::is_control) {
            continue;
        }
        if !matches!(kind, SearchKind::Artist)
            && title.is_none_or(|value| {
                value.trim().is_empty() || value.len() > 512 || value.chars().any(char::is_control)
            })
        {
            continue;
        }
        let Some(id) = artist
            .get("id")
            .and_then(Value::as_u64)
            .filter(|id| *id > 0)
        else {
            continue;
        };
        result.push(json!({
            "artistName": name,
            "deezerId": id,
            "matchedTitle": title,
            "matchType": match kind {
                SearchKind::Artist => "artist",
                SearchKind::Song => "song",
                SearchKind::Album => "album",
            },
            "foreignArtistId": null,
            "imageUrl": image.and_then(approved_artwork),
            "artworkSource": "deezer",
            "fanCount": fan_count,
            "popularity": popularity,
            "source": "deezer",
            "sourceRank": index,
        }));
    }
    Ok(result)
}

/// Queries Deezer's public catalogue. IDs are provider-local until Lidarr verifies a MBID.
pub(crate) async fn search(
    c: &Shared,
    query: &str,
    kind: SearchKind,
) -> Result<Vec<Value>, ApiError> {
    if query.is_empty() || query.len() > 200 || query.chars().any(char::is_control) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Deezer : recherche invalide",
        ));
    }
    let path = match kind {
        SearchKind::Artist => "/search/artist",
        SearchKind::Album => "/search/album",
        SearchKind::Song => "/search/track",
    };
    project(&request(c, path, Some(query)).await?, kind)
}

/// Reads one fixed-host album page without following provider-supplied links.
pub(crate) async fn artist_albums(c: &Shared, id: u64, offset: u32) -> Result<Value, ApiError> {
    let path = format!("/artist/{id}/albums?index={offset}&limit=25");
    request(c, &path, None).await
}

pub(crate) async fn related(c: &Shared, artist_id: u64) -> Result<Vec<Value>, ApiError> {
    if artist_id == 0 {
        return Err(error(StatusCode::BAD_REQUEST, "Deezer : artiste invalide"));
    }
    project(
        &request(c, &format!("/artist/{artist_id}/related"), None).await?,
        SearchKind::Artist,
    )
}

#[derive(Deserialize)]
pub(crate) struct AlbumArtworkQuery {
    artist: String,
    album: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArtworkMatchReason {
    Matched,
    NoExactMatch,
    ConflictingCovers,
    InvalidCover,
}

impl ArtworkMatchReason {
    fn as_str(self) -> &'static str {
        match self {
            Self::Matched => "matched",
            Self::NoExactMatch => "no_exact_match",
            Self::ConflictingCovers => "conflicting_covers",
            Self::InvalidCover => "invalid_cover",
        }
    }
}

fn album_artwork_result(
    body: &Value,
    artist: &str,
    album: &str,
) -> (Option<String>, ArtworkMatchReason) {
    let Some(entries) = body.get("data").and_then(Value::as_array) else {
        return (None, ArtworkMatchReason::NoExactMatch);
    };
    let matching: Vec<_> = entries
        .iter()
        .filter(|item| {
            item["title"]
                .as_str()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case(album))
                && item
                    .pointer("/artist/name")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.trim().eq_ignore_ascii_case(artist))
        })
        .collect();
    if matching.is_empty() {
        return (None, ArtworkMatchReason::NoExactMatch);
    }
    let cover = matching[0]["cover_xl"].as_str().and_then(approved_artwork);
    if matching.iter().any(|entry| {
        !entry["id"].as_u64().is_some_and(|id| id > 0)
            || entry["cover_xl"].as_str().and_then(approved_artwork) != cover
    }) {
        return (None, ArtworkMatchReason::ConflictingCovers);
    }
    match cover {
        Some(cover) => (Some(cover), ArtworkMatchReason::Matched),
        None => (None, ArtworkMatchReason::InvalidCover),
    }
}

#[cfg(test)]
fn album_artwork_match(body: &Value, artist: &str, album: &str) -> Option<String> {
    album_artwork_result(body, artist, album).0
}

/// Read-only, exact album-cover lookup. Conflicting covers do not match.
pub(crate) async fn album_artwork(
    State(c): State<Shared>,
    Query(query): Query<AlbumArtworkQuery>,
) -> Result<Json<Value>, ApiError> {
    let valid = |value: &str| {
        !value.trim().is_empty() && value.len() <= 150 && !value.chars().any(char::is_control)
    };
    if !valid(&query.artist) || !valid(&query.album) {
        return Err(error(StatusCode::BAD_REQUEST, "Identité musicale invalide"));
    }
    let search = format!("{} {}", query.artist.trim(), query.album.trim());
    let body = request(&c, "/search/album", Some(&search)).await?;
    let (artwork, reason) = album_artwork_result(&body, query.artist.trim(), query.album.trim());
    Ok(Json(json!({
        "matched": artwork.is_some(), "imageUrl": artwork, "source":"deezer",
        "matchReason": reason.as_str()
    })))
}

pub(crate) async fn status(State(c): State<Shared>) -> Json<Value> {
    Json(json!({"enabled":c.deezer.read().await.enabled,"requiresApiKey":false}))
}

pub(crate) async fn test(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let items = search(&c, "Jackson", SearchKind::Artist).await?;
    if items.is_empty() {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Deezer : aucun résultat de test",
        ));
    }
    Ok(Json(json!({"connected":true,"source":"deezer"})))
}

pub(crate) async fn save(
    State(c): State<Shared>,
    Json(settings): Json<DeezerSettings>,
) -> Result<Json<Value>, ApiError> {
    let _guard = c.deezer_write_lock.lock().await;
    crate::storage::json_file::JsonFile::new(c.deezer_file.clone())
        .save(&settings)
        .await
        .map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Deezer : sauvegarde impossible",
            )
        })?;
    *c.deezer.write().await = settings;
    c.music_cache.lock().await.clear();
    Ok(Json(json!({"saved":true,"enabled":settings.enabled})))
}

#[cfg(test)]
#[path = "deezer/tests.rs"]
mod tests;
