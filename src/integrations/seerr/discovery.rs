use super::*;
use std::collections::BTreeSet;

#[path = "discovery_profile.rs"]
mod profile;

#[path = "discovery_genres.rs"]
mod genres;

#[path = "discovery_people.rs"]
mod people;

#[path = "discovery_candidates.rs"]
mod candidate;
use candidate::{candidate_genres, candidates};

const MAX_CANDIDATES: usize = 40;
const MAX_REQUEST_PAGES: u32 = 10;
const MAX_SIMILAR_SEEDS: usize = 6;

async fn history_sample(config: Shared, source: &str) -> Result<Json<Value>, ApiError> {
    let archive = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        crate::monitoring::archived_history(State(config.clone()), Path(source.to_owned())),
    )
    .await;
    if let Ok(Ok(Json(value))) = archive {
        if value["items"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
        {
            return Ok(Json(value));
        }
    }
    if source == "plex" {
        crate::plex::playback_history(State(config), Path(0)).await
    } else {
        let Json(value) = crate::quven::history(State(config), Path(0)).await?;
        serde_json::to_value(value)
            .map(Json)
            .map_err(|_| error(StatusCode::BAD_GATEWAY, "Historique Quven invalide"))
    }
}

async fn similar_items(client: &ArrClient<'_>, seeds: &[(&str, u64)]) -> Vec<Value> {
    let mut results = Vec::new();
    for &(kind, id) in seeds.iter().take(MAX_SIMILAR_SEEDS) {
        let path = format!("/api/v1/{kind}/{id}/recommendations");
        let response = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            client.get_json_with_text_query::<SearchResponse>(&path, &[("page", "1")], ERRORS),
        )
        .await;
        if let Ok(Ok(response)) = response {
            for mut item in response.results.into_iter().take(20) {
                if item["mediaType"]
                    .as_str()
                    .is_some_and(|actual| actual != kind)
                {
                    continue;
                }
                if let Some(object) = item.as_object_mut() {
                    object.insert("mediaType".into(), json!(kind));
                    object.insert("discoverySeed".into(), json!(id));
                    results.push(item);
                }
            }
        }
    }
    results
}

async fn requested_ids(client: &ArrClient<'_>) -> (BTreeSet<(String, u64)>, bool) {
    let mut ids = BTreeSet::new();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(8);
    for page in 0..MAX_REQUEST_PAGES {
        let page_deadline =
            deadline.min(tokio::time::Instant::now() + std::time::Duration::from_secs(2));
        let response = tokio::time::timeout_at(
            page_deadline,
            client.get_json_with_query::<RequestList>(
                "/api/v1/request",
                &[
                    ("take", REQUEST_PAGE_SIZE),
                    ("skip", u64::from(page) * REQUEST_PAGE_SIZE),
                ],
                ERRORS,
            ),
        )
        .await;
        let Ok(Ok(response)) = response else {
            return (ids, false);
        };
        let complete = response.results.len() < REQUEST_PAGE_SIZE as usize;
        for row in &response.results {
            if let Some(item) = project_request(row) {
                if let (Some(kind), Some(id)) =
                    (item["mediaType"].as_str(), item["tmdbId"].as_u64())
                {
                    ids.insert((kind.to_owned(), id));
                }
            }
        }
        if complete {
            return (ids, true);
        }
    }
    (ids, false)
}
const TREND_PAGES: [&str; 4] = ["1", "2", "3", "4"];

fn catalog_ids(payload: Option<&Value>, field: &str) -> BTreeSet<u64> {
    payload
        .and_then(|value| value.get(field))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("tmdbId").and_then(Value::as_u64))
        .filter(|id| *id > 0)
        .collect()
}

/// Reads provider trends without claiming personal relevance or verified absence.
pub(crate) async fn discovery_trending(
    State(config): State<Shared>,
) -> Result<Json<Value>, ApiError> {
    let settings = config
        .seerr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Seerr non configuré"))?;
    let client = ArrClient::new(&settings, config.network_policy).await?;
    let deadline = std::time::Duration::from_secs(8);
    let trends = async {
        let mut items = Vec::new();
        let mut pages = 0;
        for page in TREND_PAGES {
            match client
                .get_json_with_text_query::<SearchResponse>(
                    "/api/v1/discover/trending",
                    &[("page", page)],
                    ERRORS,
                )
                .await
            {
                Ok(response) => {
                    pages += 1;
                    if response.results.is_empty() {
                        break;
                    }
                    items.extend(response.results);
                }
                Err(error) if pages == 0 => return Err(error),
                Err(_) => break,
            }
        }
        Ok((items, pages))
    };
    let anime = async {
        let mut items = Vec::new();
        let mut pages = 0;
        for page in ["1", "2"] {
            let response = client
                .get_json_with_text_query::<SearchResponse>(
                    "/api/v1/discover/tv",
                    &[("page", page), ("genre", "16"), ("language", "ja")],
                    ERRORS,
                )
                .await;
            let Ok(response) = response else { break };
            pages += 1;
            for mut item in response.results {
                if item["mediaType"].is_null() {
                    item["mediaType"] = json!("tv");
                }
                if profile::tv_category(&item) == "anime" {
                    items.push(item);
                }
            }
        }
        (items, pages)
    };
    let (response, anime, radarr, sonarr, plex, quven, requests) = tokio::join!(
        trends,
        tokio::time::timeout(deadline, anime),
        tokio::time::timeout(
            deadline,
            crate::radarr_catalog::radarr_movies(State(config.clone()))
        ),
        tokio::time::timeout(
            deadline,
            crate::sonarr_catalog::sonarr_series(State(config.clone()))
        ),
        tokio::time::timeout(deadline, history_sample(config.clone(), "plex")),
        tokio::time::timeout(deadline, history_sample(config.clone(), "quven")),
        requested_ids(&client)
    );
    let (mut items, pages) = response?;
    let anime_available = anime.is_ok();
    let (anime, anime_pages) = anime.unwrap_or_default();
    let anime_count = anime.len();
    items.extend(anime);
    // Coverage is reported separately for each source; absence is never inferred from an outage.
    let radarr = radarr.ok().and_then(Result::ok).map(|Json(value)| value);
    let sonarr = sonarr.ok().and_then(Result::ok).map(|Json(value)| value);
    let mut movies = catalog_ids(radarr.as_ref(), "movies");
    let mut series = catalog_ids(sonarr.as_ref(), "series");
    let (requested, request_coverage) = requests;
    for (kind, id) in requested {
        match kind.as_str() {
            "movie" => {
                movies.insert(id);
            }
            "tv" => {
                series.insert(id);
            }
            _ => {}
        }
    }
    let plex = plex.ok().and_then(Result::ok).map(|Json(value)| value);
    let quven = quven.ok().and_then(Result::ok).map(|Json(value)| value);
    // Previously observed media is not a new discovery, even if removed from Arr.
    for (kind, id) in profile::quven_seeds(quven.as_ref()) {
        if kind == "movie" {
            movies.insert(id);
        } else {
            series.insert(id);
        }
    }
    let plex_profile = profile::summarize(plex.as_ref(), "type");
    let quven_profile = profile::summarize(quven.as_ref(), "kind");
    let preference = profile::format_preference(&plex_profile, &quven_profile);
    let plex_seeds = crate::plex::discovery_seeds(&config, plex.as_ref()).await;
    for &(kind, id) in &plex_seeds {
        if kind == "movie" {
            movies.insert(id);
        } else {
            series.insert(id);
        }
    }
    let mut quven_seeds = profile::quven_seeds(quven.as_ref());
    profile::prioritize_rewatched_movies(&mut quven_seeds, quven.as_ref());
    // Server-wide observations are not individual viewer preferences.
    let mut seeds = Vec::new();
    let mut seen = BTreeSet::new();
    let plex_seed_count = plex_seeds.len();
    let quven_seed_count = quven_seeds.len();
    let mut plex = plex_seeds.into_iter();
    let mut quven = quven_seeds.into_iter();
    loop {
        let pair = [quven.next(), plex.next()];
        if pair.iter().all(Option::is_none) {
            break;
        }
        for seed in pair.into_iter().flatten() {
            if seen.insert(seed) {
                seeds.push(seed);
            }
        }
    }
    let canonical_seed_count = seeds.len();
    let seeds = profile::balanced_seeds(&seeds, MAX_SIMILAR_SEEDS);
    let (mut related, (genre_evidence, collections, observed_details)) = tokio::join!(
        similar_items(&client, &seeds),
        genres::observed_genres(&client, &seeds)
    );
    let related_count = related.len();
    let collection_count = collections.len();
    for item in &mut items {
        if let Some(object) = item.as_object_mut() {
            object.remove("discoverySeed");
        }
    }
    related.extend(collections);
    related.extend(items);
    let people_evidence = people::observe(&observed_details);
    let mut results = candidates(&related, &movies, &series);
    profile::rank_formats(&mut results, preference);
    genres::rank_genres(&mut results, &genre_evidence);
    let people_details_read = people::enrich(&client, &mut results, &people_evidence).await;
    people::rank(&mut results, &people_evidence);
    for item in &mut results {
        item["discoveryCategory"] = json!(profile::tv_category(item));
        if let Some(object) = item.as_object_mut() {
            object.remove("credits");
        }
    }
    Ok(Json(json!({
        "source": "seerr",
        "pagesRead": pages,
        "animeDiscovery": {"completedWithinDeadline": anime_available, "candidateCount": anime_count, "pagesRead": anime_pages},
        "historyProfile": {"plex": plex_profile, "quven": quven_profile},
        "personalized": false,
        "seedCoverage": {"canonical": canonical_seed_count, "plexCanonical": plex_seed_count, "quvenCanonical": quven_seed_count, "selected": seeds.len(), "relatedCandidates": related_count, "collectionCandidates": collection_count},
        "peopleDiscovery": {"observedDetails": observed_details.len(), "candidateDetailsRead": people_details_read},
        "serverFormatPreference": preference,
        "catalogCoverage": {"radarr": radarr.is_some(), "sonarr": sonarr.is_some(), "requests": request_coverage},
        "results": results
    })))
}

#[cfg(test)]
#[path = "discovery_tests.rs"]
mod tests;
