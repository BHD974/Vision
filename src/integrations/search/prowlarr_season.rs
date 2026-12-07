use super::{
    clues::{prowlarr_protocol, season_query},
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

// Season searches can contain individual episodes or another season. Keep
// only explicit season markers, while leaving pack verification disabled.
pub(crate) fn title_has_season_marker(title: &str, season: u64) -> bool {
    if season > 999 {
        return false;
    }
    let lower = title.to_ascii_lowercase();
    let marker = format!("s{season:02}");
    lower.match_indices(&marker).any(|(start, _)| {
        let before = lower[..start].chars().next_back();
        let after = lower[start + marker.len()..].chars().next();
        !before.is_some_and(|c| c.is_ascii_alphanumeric())
            && !after.is_some_and(|c| c.is_ascii_digit())
    })
}
// A season marker can also occur inside an episode release (S01E02).
// Distinguish a possible full-season candidate from a single-episode lead.
// Neither classification authorizes a grab.
pub(crate) fn season_release_kind(title: &str, season: u64) -> &'static str {
    if !title_has_season_marker(title, season) {
        return "other";
    }
    let lower = title.to_ascii_lowercase();
    let marker = format!("s{season:02}");
    let mut episode_marker = false;
    for (start, _) in lower.match_indices(&marker) {
        let before = lower[..start].chars().next_back();
        let tail = &lower[start + marker.len()..];
        if before.is_some_and(|c| c.is_ascii_alphanumeric())
            || tail.starts_with(|c: char| c.is_ascii_digit())
        {
            continue;
        }
        // Common release names also use S01.E02, S01-E02 or S01 E02.
        let episode_tail = tail.trim_start_matches(['.', '-', '_', ' ']);
        if episode_tail.starts_with('e')
            && episode_tail[1..].starts_with(|c: char| c.is_ascii_digit())
        {
            episode_marker = true;
        }
    }
    // If an episode marker appears anywhere, never label this a pack.
    if episode_marker {
        "episode"
    } else {
        "possible_season_pack"
    }
}
pub(crate) async fn prowlarr_season_releases(
    Path((series_id, season_number)): Path<(u64, u64)>,
    State(c): State<Shared>,
) -> Result<Json<Value>, ApiError> {
    if series_id == 0 || season_number > 999 {
        return Err(error(StatusCode::BAD_REQUEST, "Saison invalide"));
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
    let client = ArrClient::new(&sonarr, c.network_policy).await?;
    let series: Value = client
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
    if !series
        .get("seasons")
        .and_then(Value::as_array)
        .is_some_and(|seasons| {
            seasons.iter().any(|season| {
                season.get("seasonNumber").and_then(Value::as_u64) == Some(season_number)
            })
        })
    {
        return Err(error(
            StatusCode::NOT_FOUND,
            "Saison absente de la série Sonarr",
        ));
    }
    let query = season_query(
        series.get("title").and_then(Value::as_str).unwrap_or(""),
        season_number,
    )
    .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Titre de série invalide"))?;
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
                "season_releases",
                series_id,
                season_number,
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
            "season_releases",
            series_id,
            season_number,
            search_started.elapsed(),
            if response.status().is_client_error() {
                "upstream_4xx"
            } else {
                "upstream_5xx"
            },
        );
        tracing::warn!(
            service = "prowlarr",
            operation = "season_releases",
            upstream_status = response.status().as_u16(),
            "ARR upstream rejected search"
        );
        return Err(prowlarr_search_status_error(response.status()));
    }
    search_log(
        "prowlarr",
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
                .is_some_and(|title| title_has_season_marker(title, season_number))
        })
        .collect();
    let releases:Vec<Value>=matching.iter().take(150).map(|r|json!({
        "source":"prowlarr","title":r.get("title"),"indexer":r.get("indexer"),
        "size":r.get("size"),"seeders":r.get("seeders"),"peers":r.get("peers"),
        "protocol":prowlarr_protocol(r.get("protocol")),"publishDate":r.get("publishDate"),
        "releaseKind":season_release_kind(r.get("title").and_then(Value::as_str).unwrap_or(""),season_number),
        "matchStatus":"unverified","grabAvailable":false
    })).collect();
    Ok(Json(
        json!({"source":"prowlarr","seriesId":series_id,"seasonNumber":season_number,
        "query":query,"count":releases.len(),"total":entries.len(),"matchingSeasonMarker":matching.len(),
        "truncated":matching.len()>150,"matchStatus":"unverified",
        "readOnly":true,"grabAvailable":false,"releases":releases}),
    ))
}
