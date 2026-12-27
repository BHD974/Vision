use crate::gateway::approvals::release::Reviewed;
use crate::{
    arr_client::ArrClient,
    error,
    models::{GrabRelease, Shared},
    radarr_search::{matching_radarr_counterpart, radarr_release_matches_movie},
    release_validation::{
        episode_requires_explicit_association, radarr_movie_identity_matches,
        sonarr_release_matches_episode, unique_sonarr_counterpart, verified_grab_release,
    },
    ApiError,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Value};
#[path = "grab_timing.rs"]
mod timing;
pub(crate) enum Choice {
    Manual(GrabRelease),
    Delegated(Box<crate::gateway::approvals::release::delegated::Grant>),
    Approved(Reviewed),
}
impl Choice {
    fn resolve(
        self,
        settings: &crate::models::RadarrSettings,
        releases: &Value,
    ) -> Result<(GrabRelease, Option<Reviewed>), ApiError> {
        match self {
            Self::Manual(input) => Ok((input, None)),
            Self::Approved(review) => Ok((review.resolve(settings, releases)?, Some(review))),
            Self::Delegated(_) => Err(error(StatusCode::CONFLICT, "Sélection ARR invalide")),
        }
    }
}
// Sonarr owns the download/import; ARR Manager only submits a freshly revalidated
// release selected by the user for the exact episode in the requested series.
pub(super) async fn sonarr_episode_grab(
    Path((series_id, episode_id)): Path<(u64, u64)>,
    State(c): State<Shared>,
    Json(input): Json<GrabRelease>,
) -> Result<Json<Value>, ApiError> {
    if !input.confirm
        || series_id == 0
        || episode_id == 0
        || input.guid.trim().is_empty()
        || input.guid.len() > 1024
        || input.indexer_id <= 0
    {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Confirmation et release valide requises",
        ));
    }
    episode(c, series_id, episode_id, Choice::Manual(input)).await
}
pub(crate) async fn episode(
    c: Shared,
    series_id: u64,
    episode_id: u64,
    choice: Choice,
) -> Result<Json<Value>, ApiError> {
    let mut trace = timing::Trace::start(&choice);
    let settings = c
        .sonarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Sonarr non configuré"))?;
    let client = ArrClient::new(&settings, c.network_policy).await?;
    let response = client
        .get(&format!("/api/v3/episode/{episode_id}"))
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Sonarr inaccessible"))?;
    if !response.status().is_success() {
        return Err(error(StatusCode::NOT_FOUND, "Épisode introuvable"));
    }
    let episode: Value = response
        .json()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Épisode Sonarr invalide"))?;
    if episode.get("id").and_then(Value::as_u64) != Some(episode_id)
        || episode.get("seriesId").and_then(Value::as_u64) != Some(series_id)
    {
        return Err(error(
            StatusCode::NOT_FOUND,
            "Épisode étranger à cette série",
        ));
    }
    trace.mark("target");
    let response = client
        .get("/api/v3/release")
        .query(&[("episodeId", episode_id)])
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Recherche Sonarr indisponible"))?;
    if !response.status().is_success() {
        return Err(error(StatusCode::BAD_GATEWAY, "Recherche Sonarr refusée"));
    }
    let releases: Value = response
        .json()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Réponse Sonarr invalide"))?;
    if !releases.is_array() {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Format des releases inattendu",
        ));
    }
    trace.mark("release");
    let selected = match choice {
        Choice::Delegated(grant) => {
            grant
                .reserve(&c, &settings, &client, &releases, &episode)
                .await?
        }
        other => {
            let (input, review) = other.resolve(&settings, &releases)?;
            let selected = verified_grab_release(
                &releases,
                &input,
                |release| {
                    sonarr_release_matches_episode(
                        release,
                        series_id,
                        episode_id,
                        episode_requires_explicit_association(&episode),
                    )
                },
                |release| {
                    releases.as_array().is_some_and(|entries| {
                        unique_sonarr_counterpart(entries, release, series_id, episode_id).is_some()
                    })
                },
            )
            .ok_or_else(|| {
                error(
                    StatusCode::CONFLICT,
                    "Release rejetée, modifiée, ambiguë, indisponible ou associée à un autre épisode : relance la recherche",
                )
            })?;
            if let Some(review) = review {
                review.reserve(&c, &settings, selected).await?;
            }
            selected
        }
    };
    trace.mark("revalidate_and_reserve");
    let response = client
        .post("/api/v3/release")
        .json(selected)
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Envoi à Sonarr impossible"))?;
    if !response.status().is_success() {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Sonarr a refusé la release sélectionnée",
        ));
    }
    let target = Some((series_id, episode_id));
    let exact = trace.dispatched(selected);
    let evidence = observe(&client, &settings.url, response, None, target, exact).await;
    trace.mark("receipt_and_readback");
    Ok(Json(json!({"submitted":true,"seriesId":series_id,
        "episodeId":episode_id,"queueObserved":evidence.0,"transferRef":evidence.1})))
}
// Only grabs an exact release that is still present in a fresh Radarr interactive search.
pub(super) async fn radarr_grab(
    Path(movie_id): Path<u64>,
    State(c): State<Shared>,
    Json(input): Json<GrabRelease>,
) -> Result<Json<Value>, ApiError> {
    if !input.confirm
        || movie_id == 0
        || input.guid.trim().is_empty()
        || input.guid.len() > 1024
        || input.indexer_id <= 0
    {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Confirmation et version valide requises",
        ));
    }
    movie(c, movie_id, Choice::Manual(input)).await
}
pub(crate) async fn movie(
    c: Shared,
    movie_id: u64,
    choice: Choice,
) -> Result<Json<Value>, ApiError> {
    let mut trace = timing::Trace::start(&choice);
    let settings = c
        .settings
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Radarr non configuré"))?;
    let client = ArrClient::new(&settings, c.network_policy).await?;
    let movie = client
        .get(&format!("/api/v3/movie/{movie_id}"))
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Radarr inaccessible"))?;
    if !movie.status().is_success() {
        return Err(error(StatusCode::NOT_FOUND, "Film introuvable"));
    }
    let movie_data: Value = movie
        .json()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Film Radarr invalide"))?;
    if !radarr_movie_identity_matches(&movie_data, movie_id) {
        return Err(error(
            StatusCode::CONFLICT,
            "Identité du film Radarr incohérente",
        ));
    }
    trace.mark("target");
    let response = client
        .get("/api/v3/release")
        .query(&[("movieId", movie_id)])
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Recherche Radarr indisponible"))?;
    if !response.status().is_success() {
        return Err(error(StatusCode::BAD_GATEWAY, "Recherche Radarr refusée"));
    }
    let releases: Value = response
        .json()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Réponse Radarr invalide"))?;
    if !releases.is_array() {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Format des releases inattendu",
        ));
    }
    trace.mark("release");
    let selected = match choice {
        Choice::Delegated(grant) => {
            grant
                .reserve(&c, &settings, &client, &releases, &movie_data)
                .await?
        }
        other => {
            let (input, review) = other.resolve(&settings, &releases)?;
            let selected = verified_grab_release(
                &releases,
                &input,
                |release| radarr_release_matches_movie(release, movie_id),
                |release| matching_radarr_counterpart(&releases, release, movie_id).is_some(),
            )
            .ok_or_else(|| {
                error(
                    StatusCode::CONFLICT,
                    "Version rejetée, modifiée, ambiguë, indisponible ou associée à un autre film : relance la recherche",
                )
            })?;
            // Pass the validated release object back to Radarr; do not trust release metadata supplied by the browser.
            if let Some(review) = review {
                review.reserve(&c, &settings, selected).await?;
            }
            selected
        }
    };
    trace.mark("revalidate_and_reserve");
    let response = client
        .post("/api/v3/release")
        .json(selected)
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Envoi à Radarr impossible"))?;
    if !response.status().is_success() {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Radarr a refusé la version sélectionnée",
        ));
    }
    let exact = trace.dispatched(selected);
    let movie = Some(movie_id);
    let evidence = observe(&client, &settings.url, response, movie, None, exact).await;
    trace.mark("receipt_and_readback");
    Ok(Json(
        json!({"submitted":true,"movieId":movie_id,"queueObserved":evidence.0,"transferRef":evidence.1}),
    ))
}
fn queue_evidence(
    page: &Value,
    id: &str,
    movie: Option<u64>,
    episode: Option<(u64, u64)>,
) -> Option<bool> {
    let rows = page["records"].as_array()?;
    let matched = rows.iter().any(|row| {
        row["downloadId"].as_str() == Some(id)
            && match (movie, episode) {
                (Some(m), None) => row["movieId"] == m,
                (None, Some((s, e))) => row["seriesId"] == s && row["episodeId"] == e,
                _ => false,
            }
    });
    matched.then_some(true)
}
/// Links a receipt to history for the same provider and media, without exposing raw IDs.
pub(crate) fn transfer_ref(
    url: &str,
    id: &str,
    movie: Option<u64>,
    episode: Option<(u64, u64)>,
) -> Option<String> {
    use sha2::{Digest, Sha256};
    if id.is_empty() || id.len() > 256 || id.trim() != id || id.chars().any(char::is_control) {
        return None;
    }
    let target = match (movie, episode) {
        (Some(m), None) if m > 0 => json!(["radarr", m]),
        (None, Some((s, e))) if s > 0 && e > 0 => json!(["sonarr", s, e]),
        _ => return None,
    };
    let data = json!([url, target, id]);
    let hash = Sha256::digest(data.to_string().as_bytes());
    Some(crate::security::crypto::lower_hex(&hash))
}
fn receipt_matches(row: &Value, receipt: &Value) -> bool {
    if !row["downloadId"].is_null() && receipt["downloadId"] == row["downloadId"] {
        return false;
    }
    let fields = ["guid", "indexerId", "movieId", "seriesId", "episodeId"];
    fields.iter().all(|field| {
        let value = &receipt[*field];
        value.is_null() || value == &row[*field]
    })
}
#[test]
fn response_cannot_substitute_a_release_or_echo_an_old_transfer() {
    let row = json!({"guid":"a","downloadId":"old"});
    assert!(!receipt_matches(&row, &json!({"guid":"b"})));
    assert!(!receipt_matches(&row, &json!({"downloadId":"old"})));
    assert!(receipt_matches(&row, &json!({"downloadId":"new"})));
}
// Failure to observe a successful submission never makes it safe to retry.
async fn observe(
    client: &ArrClient<'_>,
    url: &str,
    response: reqwest::Response,
    movie: Option<u64>,
    episode: Option<(u64, u64)>,
    exact: Option<&Value>,
) -> (Option<bool>, Option<String>) {
    use crate::arr_client::ReadErrors;
    const WAIT: std::time::Duration = std::time::Duration::from_secs(5);
    const ERRORS: ReadErrors = ReadErrors {
        transport: "Suivi ARR inaccessible",
        status: "Suivi ARR refusé",
        json: "Suivi ARR invalide",
    };
    let deadline = tokio::time::Instant::now() + WAIT;
    let read = ArrClient::parse_json_response::<Value>(response, ERRORS);
    let Ok(Ok(receipt)) = tokio::time::timeout_at(deadline, read).await else {
        return (None, None);
    };
    if exact.is_some_and(|row| !receipt_matches(row, &receipt)) {
        return (None, None);
    }
    let id = receipt["downloadId"].as_str().unwrap_or_default();
    let Some(reference) = transfer_ref(url, id, movie, episode) else {
        return (None, None);
    };
    let page = client.get_json::<Value>("/api/v3/queue?page=1&pageSize=100", ERRORS);
    let observed = tokio::time::timeout_at(deadline, page)
        .await
        .ok()
        .and_then(Result::ok)
        .and_then(|data| queue_evidence(&data, id, movie, episode));
    (observed, Some(reference))
}
#[test]
fn receipt_requires_media_and_download_identity() {
    let page = json!({"records":[{"seriesId":1,"episodeId":2,"downloadId":"abc"}]});
    let target = Some((1, 2));
    assert_eq!(queue_evidence(&page, "abc", None, target), Some(true));
    assert_eq!(queue_evidence(&page, "xyz", None, target), None);
    assert_eq!(queue_evidence(&page, "abc", None, Some((1, 3))), None);
    assert_eq!(queue_evidence(&page, "abc", Some(1), None), None);
}
#[test]
fn transfer_identity_is_provider_and_media_specific() {
    let key = |url, id, episode| transfer_ref(url, id, None, Some((4, episode)));
    let first = key("a", "sample", 2).unwrap();
    assert_eq!(first.len(), 64);
    assert_ne!(first, key("b", "sample", 2).unwrap());
    assert_ne!(first, key("a", "sample", 3).unwrap());
    assert_ne!(first, key("a", "other", 2).unwrap());
    assert!(key("a", " ", 2).is_none());
}
