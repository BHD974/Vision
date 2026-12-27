use super::*;
#[path = "discovery_personal.rs"]
pub(super) mod personal;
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

#[path = "discovery_reads.rs"]
mod reads;

async fn requested_ids(client: &ArrClient<'_>) -> (BTreeSet<(String, u64)>, bool) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(8);
    requests_until(client, deadline).await
}

async fn requests_until(
    client: &ArrClient<'_>,
    deadline: tokio::time::Instant,
) -> (BTreeSet<(String, u64)>, bool) {
    let mut ids = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut reliable = true;
    let mut expected = None;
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
        let total = response
            .page_info
            .as_ref()
            .and_then(|v| v["results"].as_u64());
        let end = u64::from(page) * REQUEST_PAGE_SIZE + response.results.len() as u64;
        if page == 0 {
            expected = total;
        }
        reliable &= total == expected && total.is_some_and(|n| end <= n);
        let complete = response.results.len() < REQUEST_PAGE_SIZE as usize || total == Some(end);
        if response.results.len() > REQUEST_PAGE_SIZE as usize {
            return (ids, false);
        }
        for row in &response.results {
            if !row["id"].as_u64().is_some_and(|id| seen.insert(id)) {
                reliable = false;
            }
            if let Some(item) = project_request(row) {
                if let (Some(kind), Some(id)) =
                    (item["mediaType"].as_str(), item["tmdbId"].as_u64())
                {
                    ids.insert((kind.to_owned(), id));
                }
            } else {
                reliable = false;
            }
        }
        if complete {
            return (ids, reliable && total == Some(end));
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
    discover(config, None).await
}

/// Gateway trends never use server playback samples or history-derived seeds.
pub(crate) async fn gateway_trends(
    config: Shared,
    libraries: bool,
    requests: bool,
) -> Result<Json<Value>, ApiError> {
    discover(config, Some((libraries, requests))).await
}

async fn permitted<T>(allowed: bool, read: impl std::future::Future<Output = T>) -> Option<T> {
    if allowed {
        Some(read.await)
    } else {
        None
    }
}

async fn discover(config: Shared, gateway: Option<(bool, bool)>) -> Result<Json<Value>, ApiError> {
    let (libraries, requests) = gateway.unwrap_or((true, true));
    let settings = config
        .seerr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Seerr non configuré"))?;
    let client = ArrClient::new(&settings, config.network_policy).await?;
    let start = tokio::time::Instant::now();
    let initial = start + std::time::Duration::from_secs(5);
    let deadline = start + std::time::Duration::from_secs(9);
    let plex_read = async {
        let sample = history_sample(config.clone(), "plex");
        let history = tokio::time::timeout_at(initial, sample);
        let plex = history.await.ok().and_then(Result::ok).map(|Json(v)| v);
        let read = crate::plex::discovery_seeds(&config, plex.as_ref());
        let seeds = tokio::time::timeout_at(initial, read)
            .await
            .unwrap_or_default();
        (plex, seeds)
    };
    let (trends, anime, radarr, sonarr, plex, quven, requests) = tokio::join!(
        reads::pages(&client, false, initial),
        reads::pages(&client, true, initial),
        permitted(libraries, async {
            let read = crate::radarr_catalog::search_catalog(config.clone(), false);
            tokio::time::timeout_at(initial, read).await
        }),
        permitted(libraries, async {
            let read = crate::sonarr_catalog::search_catalog(config.clone());
            tokio::time::timeout_at(initial, read).await
        }),
        permitted(gateway.is_none(), plex_read),
        permitted(gateway.is_none(), async {
            tokio::time::timeout_at(initial, history_sample(config.clone(), "quven")).await
        }),
        permitted(requests, requests_until(&client, initial))
    );
    let (mut items, pages, trends_complete) = trends;
    let (anime, anime_pages, anime_available) = anime;
    if pages == 0 && anime_pages == 0 {
        return Err(error(StatusCode::BAD_GATEWAY, "Découverte indisponible"));
    }
    let anime_count = anime.len();
    items.extend(anime);
    // Coverage is reported separately for each source; absence is never inferred from an outage.
    let radarr = radarr
        .and_then(Result::ok)
        .and_then(Result::ok)
        .map(|Json(value)| value);
    let sonarr = sonarr
        .and_then(Result::ok)
        .and_then(Result::ok)
        .map(|Json(value)| value);
    let mut movies = catalog_ids(radarr.as_ref(), "movies");
    let mut series = catalog_ids(sonarr.as_ref(), "series");
    let (requested, request_coverage) = requests.unwrap_or_default();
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
    if gateway.is_some() {
        for item in &mut items {
            if let Some(object) = item.as_object_mut() {
                object.remove("discoverySeed");
                object.remove("discoverySource");
            }
        }
        let mut results = candidates(&items, &movies, &series);
        for item in &mut results {
            item["discoveryCategory"] = json!(profile::tv_category(item));
        }
        return Ok(Json(json!({
            "pagesRead":pages,"trendsComplete":trends_complete,
            "deadlineReached":tokio::time::Instant::now() >= initial,
            "animeDiscovery":{"completedWithinDeadline":anime_available,"pagesRead":anime_pages},
            "catalogCoverage":{"radarr":identified(radarr.as_ref(), "movies"),
                "sonarr":identified(sonarr.as_ref(), "series"),"requests":request_coverage},
            "results":results
        })));
    }
    let (plex, plex_seeds) = plex.unwrap_or_default();
    let quven = quven
        .and_then(Result::ok)
        .and_then(Result::ok)
        .map(|Json(value)| value);
    // Previously observed media is not a new discovery, even if removed from Arr.
    let mut quven_seeds = profile::quven_seeds(quven.as_ref());
    for &(kind, id) in &quven_seeds {
        if kind == "movie" {
            movies.insert(id);
        } else {
            series.insert(id);
        }
    }
    let plex_profile = profile::summarize(plex.as_ref(), "type");
    let quven_profile = profile::summarize(quven.as_ref(), "kind");
    let preference = profile::format_preference(&plex_profile, &quven_profile);
    for &(kind, id) in &plex_seeds {
        if kind == "movie" {
            movies.insert(id);
        } else {
            series.insert(id);
        }
    }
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
    let (similar, evidence) = tokio::join!(
        reads::related(&client, &seeds, deadline),
        genres::observed_genres(&client, &seeds, deadline)
    );
    let (mut related, completed) = similar;
    let (genre_evidence, collections, observed_details) = evidence;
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
    let enrich = people::enrich(&client, &mut results, &people_evidence, deadline);
    let people_details_read = enrich.await;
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
        "trendsComplete": trends_complete,
        "recommendationsComplete": completed == seeds.len(),
        "deadlineReached": tokio::time::Instant::now() >= deadline,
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

fn identified(catalog: Option<&Value>, key: &str) -> bool {
    catalog
        .and_then(|value| value[key].as_array())
        .is_some_and(|rows| {
            rows.iter()
                .all(|row| row["tmdbId"].as_u64().is_some_and(|id| id > 0))
        })
}

#[cfg(test)]
#[tokio::test]
async fn denied_reads_are_never_polled_and_missing_ids_reduce_coverage() {
    let mut polled = false;
    let result = permitted(false, async { polled = true }).await;
    assert!(result.is_none());
    assert!(!polled);
    let data = json!({"movies":[{"tmdbId":1},{}],"series":[{"tmdbId":9}]});
    assert!(!identified(Some(&data), "movies"));
    assert!(identified(Some(&data), "series"));
}

#[cfg(test)]
#[path = "discovery_tests.rs"]
mod tests;
