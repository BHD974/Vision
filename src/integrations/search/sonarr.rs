use super::prowlarr_season::title_has_season_marker;
use crate::{
    arr_client::{ArrClient, ReadErrors},
    error,
    models::Shared,
    release_validation::{episode_requires_explicit_association, sonarr_grab_allowed},
    ApiError,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Value};
use std::time::Duration;

pub(crate) fn sonarr_search_status_error(status: StatusCode) -> ApiError {
    let message = match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            "Sonarr refuse l'authentification : vérifie la clé API et les permissions"
        }
        StatusCode::NOT_FOUND => {
            "Endpoint de recherche Sonarr introuvable : vérifie la version et l'URL"
        }
        StatusCode::TOO_MANY_REQUESTS => {
            "Sonarr limite les recherches : réessaie dans quelques instants"
        }
        StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => {
            "Sonarr refuse les paramètres de recherche de cet épisode"
        }
        StatusCode::SERVICE_UNAVAILABLE | StatusCode::GATEWAY_TIMEOUT => {
            "Sonarr est temporairement indisponible"
        }
        _ => "Recherche interactive refusée par Sonarr",
    };
    error(StatusCode::BAD_GATEWAY, message)
}
// Only report the upstream HTTP status category; never expose the response body,
// which may contain indexer credentials or other private configuration.
// Log only fixed operation names, numeric IDs, status codes and elapsed time.
// Never log request URLs, response bodies, API keys or user-supplied titles.
pub(crate) fn search_log(
    service: &str,
    operation: &str,
    series_id: u64,
    item_id: u64,
    elapsed: Duration,
    outcome: &str,
) {
    tracing::info!(
        service,
        operation,
        series_id,
        item_id,
        elapsed_ms = elapsed.as_millis() as u64,
        outcome,
        "ARR search"
    );
}
pub(crate) fn prowlarr_search_status_error(status: StatusCode) -> ApiError {
    let message = match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            "Prowlarr refuse l'authentification : vérifie la clé API et les permissions"
        }
        StatusCode::NOT_FOUND => {
            "Endpoint de recherche Prowlarr introuvable : vérifie la version et l'URL"
        }
        StatusCode::TOO_MANY_REQUESTS => {
            "Prowlarr limite les recherches : réessaie dans quelques instants"
        }
        StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => {
            "Prowlarr refuse les paramètres de recherche : vérifie la compatibilité de l'API"
        }
        StatusCode::SERVICE_UNAVAILABLE | StatusCode::GATEWAY_TIMEOUT => {
            "Prowlarr est temporairement indisponible"
        }
        _ => "Recherche Prowlarr refusée",
    };
    error(StatusCode::BAD_GATEWAY, message)
}
// Read-only interactive Sonarr search for a verified episode.
pub(crate) async fn sonarr_episode_releases(
    Path((series_id, episode_id)): Path<(u64, u64)>,
    State(c): State<Shared>,
) -> Result<Json<Value>, ApiError> {
    if series_id == 0 || episode_id == 0 {
        return Err(error(StatusCode::BAD_REQUEST, "Identifiant invalide"));
    }
    let settings = c
        .sonarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Sonarr non configuré"))?;
    let client = ArrClient::new(&settings, c.network_policy).await?;
    let episode: Value = client
        .get_json_with_status(
            &format!("/api/v3/episode/{episode_id}"),
            ReadErrors {
                transport: "Sonarr inaccessible",
                status: "Épisode introuvable",
                json: "Épisode Sonarr invalide",
            },
            StatusCode::NOT_FOUND,
        )
        .await?;
    if episode.get("id").and_then(Value::as_u64) != Some(episode_id)
        || episode.get("seriesId").and_then(Value::as_u64) != Some(series_id)
    {
        return Err(error(
            StatusCode::NOT_FOUND,
            "Épisode étranger à cette série",
        ));
    }
    let search_started = std::time::Instant::now();
    let response = client
        .get("/api/v3/release")
        .timeout(Duration::from_secs(120))
        .query(&[("episodeId", episode_id)])
        .send()
        .await
        .map_err(|err| {
            let outcome = if err.is_timeout() {
                "timeout"
            } else if err.is_connect() {
                "connection_error"
            } else {
                "transport_error"
            };
            search_log(
                "sonarr",
                "episode_releases",
                series_id,
                episode_id,
                search_started.elapsed(),
                outcome,
            );
            error(
                StatusCode::BAD_GATEWAY,
                if err.is_timeout() {
                    "Recherche Sonarr expirée (120 secondes) : indexeurs trop lents ou Sonarr occupé"
                } else if err.is_connect() {
                    "Connexion à Sonarr impossible pendant la recherche"
                } else {
                    "Recherche Sonarr indisponible : vérifier les journaux ArrManager/Sonarr"
                },
            )
        })?;
    if !response.status().is_success() {
        search_log(
            "sonarr",
            "episode_releases",
            series_id,
            episode_id,
            search_started.elapsed(),
            if response.status().is_client_error() {
                "upstream_4xx"
            } else {
                "upstream_5xx"
            },
        );
        tracing::warn!(
            service = "sonarr",
            operation = "episode_releases",
            upstream_status = response.status().as_u16(),
            "ARR upstream rejected search"
        );
        return Err(sonarr_search_status_error(response.status()));
    }
    search_log(
        "sonarr",
        "episode_releases",
        series_id,
        episode_id,
        search_started.elapsed(),
        "http_ok",
    );
    let value: Value = ArrClient::parse_json_response(
        response,
        ReadErrors {
            transport: "Lecture des résultats ARR interrompue",
            status: "Réponse ARR refusée",
            json: "Résultats Sonarr invalides",
        },
    )
    .await?;
    let entries = value.as_array().ok_or_else(|| {
        error(
            StatusCode::BAD_GATEWAY,
            "Format des résultats Sonarr inattendu",
        )
    })?;
    let counts = crate::release_validation::grab_identity_counts(entries);
    let releases:Vec<Value>=entries.iter().take(150).map(|r|{
        let grab_available=sonarr_grab_allowed(&value,r,series_id,episode_id,
            episode_requires_explicit_association(&episode));
        json!({
        "delegationIdentityMatches":crate::release_validation::identity::matches(r,series_id,episode_id)
            && crate::release_validation::identity::matches_episode_numbers(r,&episode),
        "comparisonEligible":crate::release_validation::unique_candidate(&counts,r)
            && crate::release_validation::sonarr_release_matches_episode(r,series_id,episode_id,
                episode_requires_explicit_association(&episode))
            && !crate::prowlarr_verification::has_zero_seed_torrent(r),
        "source":"sonarr","grabAvailable":grab_available,"title":r.get("title"),"quality":r.pointer("/quality/quality/name"),
        "size":r.get("size"),"guid":r.get("guid"),"indexerId":r.get("indexerId"),
        "indexer":r.get("indexer"),"seeders":r.get("seeders"),"peers":r.get("peers"),
        "languages":r.get("languages"),"rejected":r.get("rejected"),
        "rejections":r.get("rejections"),"customFormatScore":r.get("customFormatScore"),
        "protocol":r.get("protocol")
    })}).collect();
    Ok(Json(
        json!({"source":"sonarr","seriesId":series_id,"episodeId":episode_id,
        "count":releases.len(),"total":entries.len(),"truncated":entries.len()>150,
        "releases":releases,"readOnly":true}),
    ))
}
// Experimental read-only season-wide Sonarr interactive search. No automatic
// SeasonSearch command and no grab endpoint: a season pack must not be mistaken
// for a release explicitly associated with a single episode.
pub(crate) async fn sonarr_season_releases(
    Path((series_id, season_number)): Path<(u64, u64)>,
    State(c): State<Shared>,
) -> Result<Json<Value>, ApiError> {
    if series_id == 0 || season_number > 999 {
        return Err(error(StatusCode::BAD_REQUEST, "Saison invalide"));
    }
    let settings = c
        .sonarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Sonarr non configuré"))?;
    let client = ArrClient::new(&settings, c.network_policy).await?;
    let series: Value = client
        .get_json_with_status(
            &format!("/api/v3/series/{series_id}"),
            ReadErrors {
                transport: "Série Sonarr inaccessible",
                status: "Série introuvable",
                json: "Réponse série Sonarr invalide",
            },
            StatusCode::NOT_FOUND,
        )
        .await?;
    if series.get("id").and_then(Value::as_u64) != Some(series_id) {
        return Err(error(StatusCode::BAD_GATEWAY, "Série Sonarr incohérente"));
    }
    let season_exists = series
        .get("seasons")
        .and_then(Value::as_array)
        .is_some_and(|seasons| {
            seasons.iter().any(|season| {
                season.get("seasonNumber").and_then(Value::as_u64) == Some(season_number)
            })
        });
    if !season_exists {
        return Err(error(
            StatusCode::NOT_FOUND,
            "Saison absente de la série Sonarr",
        ));
    }
    let search_started = std::time::Instant::now();
    let response = client
        .get("/api/v3/release")
        .timeout(Duration::from_secs(120))
        .query(&[("seriesId", series_id), ("seasonNumber", season_number)])
        .send()
        .await
        .map_err(|err| {
            let outcome = if err.is_timeout() {
                "timeout"
            } else if err.is_connect() {
                "connection_error"
            } else {
                "transport_error"
            };
            search_log(
                "sonarr",
                "season_releases",
                series_id,
                season_number,
                search_started.elapsed(),
                outcome,
            );
            error(
                StatusCode::BAD_GATEWAY,
                if err.is_timeout() {
                    "Recherche de saison Sonarr expirée (120 secondes)"
                } else if err.is_connect() {
                    "Connexion à Sonarr impossible pendant la recherche"
                } else {
                    "Recherche de saison Sonarr indisponible"
                },
            )
        })?;
    if !response.status().is_success() {
        search_log(
            "sonarr",
            "season_releases",
            series_id,
            season_number,
            search_started.elapsed(),
            "upstream_error",
        );
        return Err(sonarr_search_status_error(response.status()));
    }
    search_log(
        "sonarr",
        "season_releases",
        series_id,
        season_number,
        search_started.elapsed(),
        "http_ok",
    );
    let value: Value = ArrClient::parse_json_response(
        response,
        ReadErrors {
            transport: "Lecture des résultats ARR interrompue",
            status: "Réponse ARR refusée",
            json: "Résultats de saison Sonarr invalides",
        },
    )
    .await?;
    let entries = value.as_array().ok_or_else(|| {
        error(
            StatusCode::BAD_GATEWAY,
            "Format des résultats Sonarr inattendu",
        )
    })?;
    // Sonarr versions may return more than the requested season. Filter
    // explicit season markers before exposing candidates to the dashboard.
    let matching: Vec<&Value> = entries
        .iter()
        .filter(|r| {
            r.get("title")
                .and_then(Value::as_str)
                .is_some_and(|title| title_has_season_marker(title, season_number))
        })
        .collect();
    let releases:Vec<Value>=matching.iter().take(150).map(|r|json!({
        "source":"sonarr","title":r.get("title"),"quality":r.pointer("/quality/quality/name"),
        "size":r.get("size"),"indexer":r.get("indexer"),"seeders":r.get("seeders"),
        "protocol":r.get("protocol"),"rejected":r.get("rejected"),"rejections":r.get("rejections"),
        "grabAvailable":false
    })).collect();
    Ok(Json(
        json!({"source":"sonarr","seriesId":series_id,"seasonNumber":season_number,
        "count":releases.len(),"total":entries.len(),"matchingSeasonMarker":matching.len(),
        "truncated":matching.len()>150,"filter":"explicit_season_marker",
        "releases":releases,"readOnly":true,"grabAvailable":false}),
    ))
}
