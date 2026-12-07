use super::{
    clues::{episode_query, prowlarr_protocol, title_has_episode_marker},
    sonarr::{prowlarr_search_status_error, search_log},
};
use crate::{
    arr_client::{ArrClient, ReadErrors},
    error,
    models::Shared,
    ApiError,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Value};

pub(crate) async fn prowlarr_episode_releases(
    Path((series_id, episode_id)): Path<(u64, u64)>,
    State(c): State<Shared>,
) -> Result<Json<Value>, ApiError> {
    if series_id == 0 || episode_id == 0 {
        return Err(error(StatusCode::BAD_REQUEST, "Identifiant invalide"));
    }
    let sonarr = c
        .sonarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Sonarr non configuré"))?;
    let prowlarr = c
        .prowlarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Prowlarr non configuré"))?;
    let sonarr_client = ArrClient::new(&sonarr, c.network_policy).await?;
    let episode: Value = sonarr_client
        .get_json_with_status(
            &format!("/api/v3/episode/{episode_id}"),
            ReadErrors {
                transport: "Épisode Sonarr inaccessible",
                status: "Épisode Sonarr introuvable",
                json: "Réponse épisode Sonarr invalide",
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
    let season = episode
        .get("seasonNumber")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let number = episode
        .get("episodeNumber")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if season == 0 {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Utilise la recherche dédiée aux épisodes spéciaux",
        ));
    }
    let series: Value = sonarr_client
        .get_json_with_status(
            &format!("/api/v3/series/{series_id}"),
            ReadErrors {
                transport: "Série Sonarr inaccessible",
                status: "Série Sonarr introuvable",
                json: "Réponse série Sonarr invalide",
            },
            StatusCode::NOT_FOUND,
        )
        .await?;
    if series.get("id").and_then(Value::as_u64) != Some(series_id) {
        return Err(error(StatusCode::BAD_GATEWAY, "Série Sonarr incohérente"));
    }
    let query = episode_query(
        series.get("title").and_then(Value::as_str).unwrap_or(""),
        season,
        number,
    )
    .ok_or_else(|| error(StatusCode::BAD_REQUEST, "Numérotation d'épisode invalide"))?;
    let client = ArrClient::new(&prowlarr, c.network_policy).await?;
    let search_started = std::time::Instant::now();
    let response = client
        .get("/api/v1/search")
        .query(&[("query", query.as_str()), ("type", "search")])
        .send()
        .await
        .map_err(|err| {
            search_log(
                "prowlarr",
                "episode_releases",
                series_id,
                episode_id,
                search_started.elapsed(),
                if err.is_timeout() {
                    "timeout"
                } else if err.is_connect() {
                    "connection_error"
                } else {
                    "transport_error"
                },
            );
            error(StatusCode::BAD_GATEWAY, "Recherche Prowlarr indisponible")
        })?;
    if !response.status().is_success() {
        search_log(
            "prowlarr",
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
            service = "prowlarr",
            operation = "episode_releases",
            upstream_status = response.status().as_u16(),
            "ARR upstream rejected search"
        );
        return Err(prowlarr_search_status_error(response.status()));
    }
    search_log(
        "prowlarr",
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
            json: "Résultats Prowlarr invalides",
        },
    )
    .await?;
    let entries = value
        .as_array()
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Format Prowlarr inattendu"))?;
    let matching: Vec<&Value> = entries
        .iter()
        .filter(|r| {
            r.get("title")
                .and_then(Value::as_str)
                .is_some_and(|title| title_has_episode_marker(title, season, number))
        })
        .collect();
    let releases: Vec<Value> = matching
        .iter()
        .take(150)
        .map(|r| {
            json!({
                "source":"prowlarr","title":r.get("title"),"indexer":r.get("indexer"),
                "size":r.get("size"),"seeders":r.get("seeders"),"peers":r.get("peers"),
                "protocol":prowlarr_protocol(r.get("protocol")),"publishDate":r.get("publishDate"),
                "matchStatus":"unverified","grabAvailable":false
            })
        })
        .collect();
    Ok(Json(
        json!({"source":"prowlarr","seriesId":series_id,"episodeId":episode_id,
        "seasonNumber":season,"episodeNumber":number,"query":query,
        "count":releases.len(),"total":entries.len(),"matchingEpisodeMarker":matching.len(),
        "truncated":matching.len()>150,"matchStatus":"unverified",
        "readOnly":true,"grabAvailable":false,"releases":releases}),
    ))
}
