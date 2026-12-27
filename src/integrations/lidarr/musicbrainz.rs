use super::normalized_id;
use crate::{error, security::network::safe_musicbrainz_client, ApiError};
use axum::http::StatusCode;
use serde_json::Value;
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

const MUSICBRAINZ_URL: &str = "https://musicbrainz.org";
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const MIN_REQUEST_INTERVAL: Duration = Duration::from_secs(1);
const MAX_QUEUED_DELAY: Duration = Duration::from_secs(3);

// Reserve request slots before network activity; never hold the lock over a request.
async fn throttle(gate: &Mutex<Option<Instant>>) -> Result<(), ApiError> {
    let mut last_slot = gate.lock().await;
    let now = Instant::now();
    let slot = last_slot
        .map(|previous| (previous + MIN_REQUEST_INTERVAL).max(now))
        .unwrap_or(now);
    if slot.duration_since(now) > MAX_QUEUED_DELAY {
        return Err(error(
            StatusCode::TOO_MANY_REQUESTS,
            "Trop de recherches musicales simultanées",
        ));
    }
    *last_slot = Some(slot);
    drop(last_slot);
    tokio::time::sleep_until(tokio::time::Instant::from_std(slot)).await;
    Ok(())
}

fn linked_artist(body: &Value) -> Option<String> {
    let mut ids = HashSet::new();
    for relation in body["relations"].as_array()? {
        if relation["ended"] == true || relation.get("artist").is_none() {
            continue;
        }
        let id = normalized_id(relation["artist"]["id"].as_str()?)?;
        ids.insert(id);
    }
    if ids.len() == 1 {
        ids.into_iter().next()
    } else {
        None
    }
}

/// Resolves a provider identity using MusicBrainz's explicit URL relationships.
pub(super) async fn resolve_deezer(
    id: u64,
    gate: &Mutex<Option<Instant>>,
) -> Result<Option<String>, ApiError> {
    let client = safe_musicbrainz_client().await?;
    throttle(gate).await?;
    let resource = format!("https://www.deezer.com/artist/{id}");
    let response = client
        .get(format!("{MUSICBRAINZ_URL}/ws/2/url"))
        .query(&[
            ("resource", resource.as_str()),
            ("inc", "artist-rels"),
            ("fmt", "json"),
        ])
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "MusicBrainz inaccessible"))?;
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if response.status() == StatusCode::TOO_MANY_REQUESTS
        || response.status() == StatusCode::SERVICE_UNAVAILABLE
    {
        return Err(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "MusicBrainz temporairement indisponible",
        ));
    }
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|size| size > MAX_RESPONSE_BYTES as u64)
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Réponse MusicBrainz refusée",
        ));
    }
    let mut response = response;
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Lecture MusicBrainz interrompue"))?
    {
        if bytes.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
            return Err(error(
                StatusCode::BAD_GATEWAY,
                "Réponse MusicBrainz trop volumineuse",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    let body: Value = serde_json::from_slice(&bytes)
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Données MusicBrainz invalides"))?;
    Ok(artist_for_resource(&body, &resource))
}

fn artist_for_resource(body: &Value, resource: &str) -> Option<String> {
    let returned = body["resource"].as_str()?.trim_end_matches('/');
    if returned != resource {
        return None;
    }
    linked_artist(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn explicit_link_requires_one_distinct_artist() {
        let id = "12345678-1234-1234-1234-123456789abc";
        let other = "12345678-1234-1234-1234-123456789abd";
        assert_eq!(
            linked_artist(&json!({"relations":[{"artist":{"id":id}}]})).as_deref(),
            Some(id)
        );
        assert!(linked_artist(
            &json!({"relations":[{"artist":{"id":id}},{"artist":{"id":other}}]})
        )
        .is_none());
        assert!(linked_artist(&json!({"relations":[{"release":{"id":id}}]})).is_none());
    }

    #[test]
    fn only_current_links_for_the_requested_resource_are_evidence() {
        let id = "12345678-1234-1234-1234-123456789abc";
        let url = "https://www.deezer.com/artist/7";
        let mut body = json!({"resource":url,"relations":[
            {"artist":{"id":id}},{"artist":{"id":id}}
        ]});
        assert_eq!(artist_for_resource(&body, url).as_deref(), Some(id));
        assert!(artist_for_resource(&body, "https://www.deezer.com/artist/8").is_none());
        body["relations"][1]["artist"]["id"] = json!("invalid");
        assert!(artist_for_resource(&body, url).is_none());
        body["relations"][1]["ended"] = json!(true);
        assert_eq!(artist_for_resource(&body, url).as_deref(), Some(id));
        body["relations"][0]["ended"] = json!(true);
        assert!(artist_for_resource(&body, url).is_none());
    }
}
