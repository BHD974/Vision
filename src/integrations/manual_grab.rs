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
            "Release modifiée, ambiguë, indisponible ou associée à un autre épisode : relance la recherche",
        )
    })?;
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
    Ok(Json(
        json!({"submitted":true,"seriesId":series_id,"episodeId":episode_id}),
    ))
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
    let selected = verified_grab_release(
        &releases,
        &input,
        |release| radarr_release_matches_movie(release, movie_id),
        |release| matching_radarr_counterpart(&releases, release, movie_id).is_some(),
    )
    .ok_or_else(|| {
        error(
            StatusCode::CONFLICT,
            "Version modifiée, ambiguë, indisponible ou associée à un autre film : relance la recherche",
        )
    })?;
    // Pass the validated release object back to Radarr; do not trust release metadata supplied by the browser.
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
    Ok(Json(json!({"submitted":true,"movieId":movie_id})))
}
