use super::{
    clues::{
        prowlarr_protocol, special_episode_number_clue, special_search_queries, special_title_clues,
    },
    sonarr::search_log,
};
use crate::{
    arr_client::{ArrClient, ReadErrors},
    error,
    models::Shared,
    prowlarr_verification::record_prowlarr_discovery,
    ApiError,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Value};

const MAX_SPECIAL_SEARCH_QUERIES: usize = 8;
const SPECIAL_SEARCH_BUDGET: std::time::Duration = std::time::Duration::from_secs(120);
const SPECIAL_QUERY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

fn special_query_timeout(
    started: std::time::Instant,
    now: std::time::Instant,
) -> Option<std::time::Duration> {
    SPECIAL_SEARCH_BUDGET
        .checked_sub(now.saturating_duration_since(started))
        .filter(|remaining| !remaining.is_zero())
        .map(|remaining| remaining.min(SPECIAL_QUERY_TIMEOUT))
}

pub(crate) async fn prowlarr_special_releases(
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
    if episode.get("seasonNumber").and_then(Value::as_u64) != Some(0) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Recherche réservée aux épisodes spéciaux (saison 0)",
        ));
    }
    let series: Value = sonarr_client
        .get_json_with_status(
            &format!("/api/v3/series/{series_id}"),
            ReadErrors {
                transport: "Série Sonarr inaccessible",
                status: "Série introuvable",
                json: "Série Sonarr invalide",
            },
            StatusCode::NOT_FOUND,
        )
        .await?;
    if series.get("id").and_then(Value::as_u64) != Some(series_id) {
        return Err(error(StatusCode::BAD_GATEWAY, "Série Sonarr incohérente"));
    }
    let episode_title = episode
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let series_title = series
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let alternate_titles: Vec<String> = series
        .get("alternateTitles")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("title").and_then(Value::as_str))
                .map(str::trim)
                .filter(|title| !title.is_empty() && title.len() <= 200)
                .take(30)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let queries = special_search_queries(episode_title, series_title, &alternate_titles);
    let client = ArrClient::new(&prowlarr, c.network_policy).await?;
    let mut seen = std::collections::HashSet::new();
    let mut releases = Vec::<Value>::new();
    let mut searched = Vec::<String>::new();
    let mut total = 0usize;
    let mut failed = 0usize;
    let search_budget_started = std::time::Instant::now();
    let mut deadline_reached = false;
    for query in queries.into_iter().take(MAX_SPECIAL_SEARCH_QUERIES) {
        let Some(query_timeout) =
            special_query_timeout(search_budget_started, std::time::Instant::now())
        else {
            deadline_reached = true;
            break;
        };
        // Do not send comma-separated categories: some Prowlarr versions
        // reject that representation with HTTP 400/422.
        let search_started = std::time::Instant::now();
        let response = match client
            .get("/api/v1/search")
            .query(&[("query", query.as_str()), ("type", "search")])
            .timeout(query_timeout)
            .send()
            .await
        {
            Ok(response) => response,
            Err(err) => {
                search_log(
                    "prowlarr",
                    "special_releases",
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
                failed += 1;
                if err.is_timeout()
                    && special_query_timeout(search_budget_started, std::time::Instant::now())
                        .is_none()
                {
                    deadline_reached = true;
                    break;
                }
                continue;
            }
        };
        if !response.status().is_success() {
            search_log(
                "prowlarr",
                "special_releases",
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
                operation = "special_releases",
                upstream_status = response.status().as_u16(),
                "ARR upstream rejected search"
            );
            failed += 1;
            continue;
        }
        search_log(
            "prowlarr",
            "special_releases",
            series_id,
            episode_id,
            search_started.elapsed(),
            "http_ok",
        );
        // Read the body inside the remaining global budget, including stream delays.
        let value: Value = match tokio::time::timeout(
            SPECIAL_SEARCH_BUDGET.saturating_sub(search_budget_started.elapsed()),
            ArrClient::parse_json_response(
                response,
                ReadErrors {
                    transport: "Lecture Prowlarr interrompue",
                    status: "Recherche Prowlarr refusée",
                    json: "Résultats Prowlarr invalides",
                },
            ),
        )
        .await
        {
            Ok(Ok(value)) => value,
            Ok(Err(_)) => {
                failed += 1;
                continue;
            }
            Err(_) => {
                search_log(
                    "prowlarr",
                    "special_releases",
                    series_id,
                    episode_id,
                    search_started.elapsed(),
                    "body_timeout",
                );
                failed += 1;
                deadline_reached = true;
                break;
            }
        };
        let Some(entries) = value.as_array() else {
            failed += 1;
            continue;
        };
        searched.push(query);
        total += entries.len();
        for r in entries {
            let release_title = r.get("title").and_then(Value::as_str).unwrap_or("");
            let mut clues = special_title_clues(
                release_title,
                episode_title,
                series_title,
                &alternate_titles,
            );
            let episode_number = episode
                .get("episodeNumber")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            if special_episode_number_clue(release_title, episode_number) {
                clues.push("special_episode_number");
            }
            // A number alone is weaker than an episode title; it is never verification.
            let clue_rank = if clues.contains(&"episode_title") {
                3
            } else if clues.contains(&"special_episode_number")
                && (clues.contains(&"series_title") || clues.contains(&"alternate_series_title"))
            {
                2
            } else if clues.contains(&"series_title") || clues.contains(&"alternate_series_title") {
                1
            } else {
                0
            };
            let candidate = json!({
                "source":"prowlarr","title":r.get("title"),"indexer":r.get("indexer"),
                "matchClues":clues,"clueRank":clue_rank,"matchStatus":"unverified",
                "size":r.get("size"),"seeders":r.get("seeders"),"peers":r.get("peers"),
                "protocol":prowlarr_protocol(r.get("protocol")),"publishDate":r.get("publishDate"),
                "guid":r.get("guid"),"indexerId":r.get("indexerId"),
                "infoHash":r.get("infoHash"),"grabAvailable":false
            });
            record_prowlarr_discovery(&mut releases, &mut seen, candidate);
        }
    }
    if searched.is_empty() && (failed > 0 || deadline_reached) {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Toutes les recherches Prowlarr ont échoué ou dépassé le délai",
        ));
    }
    // Stable sort: episode-title evidence first, then series-title evidence.
    // Equal ranks preserve the upstream discovery order.
    releases
        .sort_by_key(|r| std::cmp::Reverse(r.get("clueRank").and_then(Value::as_u64).unwrap_or(0)));
    let truncated = releases.len() > 250;
    releases.truncate(250);
    Ok(Json(
        json!({"source":"prowlarr","seriesId":series_id,"episodeId":episode_id,
        "seasonNumber":0,"queries":searched,"categories":["movies","tv"],
        "total":total,"count":releases.len(),"truncated":truncated,
        "matchStatus":"unverified","failedQueries":failed,"deadlineReached":deadline_reached,
        "sonarrComparisonAvailable":false,"readOnly":true,"releases":releases}),
    ))
}

#[cfg(test)]
mod budget_tests {
    use super::*;

    #[test]
    fn special_search_budget_bounds_each_query_and_stops_at_deadline() {
        let start = std::time::Instant::now();
        assert_eq!(
            special_query_timeout(start, start),
            Some(SPECIAL_QUERY_TIMEOUT)
        );
        assert_eq!(
            special_query_timeout(start, start + std::time::Duration::from_secs(90)),
            Some(std::time::Duration::from_secs(30))
        );
        assert_eq!(
            special_query_timeout(start, start + std::time::Duration::from_secs(119)),
            Some(std::time::Duration::from_secs(1))
        );
        assert_eq!(
            SPECIAL_SEARCH_BUDGET.saturating_sub(std::time::Duration::from_secs(90)),
            std::time::Duration::from_secs(30)
        );
        assert_eq!(
            special_query_timeout(start, start + SPECIAL_SEARCH_BUDGET),
            None
        );
        assert_eq!(
            special_query_timeout(
                start,
                start + SPECIAL_SEARCH_BUDGET + std::time::Duration::from_secs(1)
            ),
            None
        );
    }
}
