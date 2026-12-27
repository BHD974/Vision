//! Personal recommendations use only verified, administrator-selected history.
use super::*;

#[path = "discovery_preferences.rs"]
mod preferences;

fn seeds(groups: &[Value]) -> Vec<(&str, u64)> {
    groups
        .iter()
        .filter_map(|group| {
            let kind = match group["kind"].as_str()? {
                "movie" => "movie",
                "series" => "tv",
                _ => return None,
            };
            Some((kind, group["tmdbId"].as_u64().filter(|id| *id > 0)?))
        })
        .collect()
}

// Exact known genre labels only; unknown/custom labels remain unclassified.
fn genre_id(label: &str, movie: bool) -> Option<u64> {
    Some(match crate::gateway::genre_key(label).as_str() {
        "action" if movie => 28,
        "adventure" if movie => 12,
        "action adventure" if !movie => 10759,
        "animation" => 16,
        "comedy" => 35,
        "crime" => 80,
        "documentary" => 99,
        "drama" => 18,
        "family" => 10751,
        "fantasy" if movie => 14,
        "history" if movie => 36,
        "horror" if movie => 27,
        "music" if movie => 10402,
        "mystery" => 9648,
        "romance" if movie => 10749,
        "science fiction" if movie => 878,
        "sci fi fantasy" if !movie => 10765,
        "thriller" if movie => 53,
        "war" if movie => 10752,
        "western" => 37,
        _ => return None,
    })
}

fn genre_profile(groups: &[Value]) -> BTreeSet<(bool, u64)> {
    let mut genres = BTreeSet::new();
    for group in groups {
        let movie = match group["kind"].as_str() {
            Some("movie") => true,
            Some("series") => false,
            _ => continue,
        };
        for label in group["genres"].as_array().into_iter().flatten() {
            if let Some(id) = label.as_str().and_then(|label| genre_id(label, movie)) {
                genres.insert((movie, id));
            }
        }
    }
    genres
}

fn genre_overlap(item: &Value, profile: &BTreeSet<(bool, u64)>) -> usize {
    let movie = match item["mediaType"].as_str() {
        Some("movie") => true,
        Some("tv") => false,
        _ => return 0,
    };
    candidate_genres(item)
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|id| profile.contains(&(movie, *id)))
        .count()
}

/// Ranks generic results with local observations and separately authorized memory.
pub(crate) async fn recommend(c: &Shared, groups: &[Value], all: &[Value], memory: bool) -> Value {
    let seeds = seeds(groups);
    if seeds.is_empty() {
        return json!({"availability":"unknown","reason":"noVerifiedPersonalSeeds","matches":[],"readOnly":true,"absenceProvesUnwatched":false});
    }
    let settings = c.seerr.read().await.clone();
    let Some(settings) = settings else {
        if preferences::entry(c, memory).await.is_some() {
            return preferences::local(c, groups, all).await;
        }
        return json!({"availability":"unavailable","matches":[]});
    };
    let Ok(client) = ArrClient::new(&settings, c.network_policy).await else {
        return json!({"availability":"unavailable","matches":[]});
    };
    // The provider receives only a generic discovery request, never history-derived IDs.
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(8);
    let ((related, pages, complete), requests, radarr, sonarr) = tokio::join!(
        reads::pages(&client, false, deadline),
        requested_ids(&client),
        tokio::time::timeout(
            std::time::Duration::from_secs(8),
            crate::radarr_catalog::radarr_movies(State(c.clone()))
        ),
        tokio::time::timeout(
            std::time::Duration::from_secs(8),
            crate::sonarr_catalog::sonarr_series(State(c.clone()))
        )
    );
    let radarr = radarr.ok().and_then(Result::ok).map(|Json(value)| value);
    let sonarr = sonarr.ok().and_then(Result::ok).map(|Json(value)| value);
    let movies = catalog_ids(radarr.as_ref(), "movies");
    let series = catalog_ids(sonarr.as_ref(), "series");
    if c.seerr
        .read()
        .await
        .as_ref()
        .is_none_or(|current| current.url != settings.url || current.api_key != settings.api_key)
    {
        return json!({"availability":"unavailable","reason":"connectionChanged","matches":[]});
    }
    let observed: BTreeSet<_> = self::seeds(all).into_iter().collect();
    let profile = genre_profile(groups);
    let entry = preferences::entry(c, memory).await;
    let catalogue = preferences::catalogue(radarr.as_ref());
    let mut seen = BTreeSet::new();
    let mut matches = Vec::new();
    for item in &related {
        let Some(mut row) = project_result(item) else {
            continue;
        };
        let (Some(kind), Some(id)) = (row["mediaType"].as_str(), row["id"].as_u64()) else {
            continue;
        };
        if observed.contains(&(kind, id)) || !seen.insert((kind.to_owned(), id)) {
            continue;
        }
        let (present, covered) = if kind == "movie" {
            (movies.contains(&id), radarr.is_some())
        } else {
            (series.contains(&id), sonarr.is_some())
        };
        let requested = requests.0.contains(&(kind.to_owned(), id));
        let local = if kind == "movie" {
            catalogue.get(&id).copied().flatten()
        } else {
            None
        };
        row["cataloguePresent"] = if present || covered {
            json!(present)
        } else {
            Value::Null
        };
        row["alreadyRequested"] = if requested || requests.1 {
            json!(requested)
        } else {
            Value::Null
        };
        row["observedInIndexedHistory"] = Value::Null;
        row["matchedKnownHistoryTmdbId"] = json!(false);
        row["unwatchedVerified"] = json!(false);
        row["watchEvidence"] = json!("noExactMatchInPartialPersonalIndex");
        let overlap = genre_overlap(item, &profile);
        row["personalGenreOverlap"] = json!(overlap);
        row["reason"] = json!(if overlap > 0 {
            "localPersonalGenreOverlap"
        } else {
            "genericTrending"
        });
        if let Some(ref entry) = entry {
            let genres = candidate_genres(item).into_iter().collect();
            if !preferences::apply(&mut row, entry, genres, local) {
                continue;
            }
        }
        matches.push(row);
    }
    let personalized = preferences::sort(&mut matches);
    let scope = if entry.is_some() {
        "localPreferencesAndHistory"
    } else {
        "localGenreOverlap"
    };
    json!({"availability":"partial","matches":matches,"personalized":personalized,
        "seedCount":seeds.len(),"rankingScope":scope,
        "personalHistorySentToDiscoveryProvider":false,"genericPagesRead":pages,
        "genericCandidatePagesComplete":complete,"readOnly":true,
        "absenceProvesUnwatched":false,"catalogCoverage":{"radarr":radarr.is_some(),
        "sonarr":sonarr.is_some(),"requests":requests.1}})
}

#[cfg(test)]
#[test]
fn ranking_is_local_and_requires_matching_media_kind_and_known_genres() {
    assert_eq!(genre_id("Documentaires", true), Some(99));
    assert_eq!(genre_id("Policiers", false), Some(80));
    assert_eq!(genre_id("Science-fiction", true), Some(878));
    let profile = genre_profile(&[
        json!({"kind":"movie","tmdbId":123,"genres":["Policier","Crime","Custom"]}),
        json!({"kind":"series","tmdbId":456,"genres":["Drame"]}),
    ]);
    assert_eq!(profile.len(), 2);
    assert_eq!(
        genre_overlap(&json!({"mediaType":"movie","genreIds":[80,80]}), &profile),
        1
    );
    assert_eq!(
        genre_overlap(&json!({"mediaType":"tv","genreIds":[80]}), &profile),
        0
    );
    assert_eq!(
        genre_overlap(&json!({"mediaType":"tv","genreIds":[18]}), &profile),
        1
    );
}
