//! Apply explicitly authorized choices after fetching generic candidate metadata.
use super::*;
use std::collections::BTreeMap;

const MAX_LOCAL: usize = 5_000;

/// Loads a fresh view for this call without caching or exporting profile settings.
pub(super) async fn entry(c: &Shared, allowed: bool) -> Option<Value> {
    if !allowed {
        return None;
    }
    match crate::gateway::memory::read(c).await {
        Ok(mut data) => data["entry"].is_object().then(|| data["entry"].take()),
        Err(_) => {
            tracing::warn!("Personal ranking memory unavailable");
            None
        }
    }
}

fn label_id(label: &str, movie: bool) -> Option<u64> {
    match label {
        "scienceFiction" if movie => Some(878),
        "scienceFiction" | "fantasy" if !movie => Some(10765),
        "adventure" if !movie => Some(10759),
        _ => genre_id(label, movie),
    }
}

fn overlap(entry: &Value, field: &str, movie: bool, genres: &BTreeSet<u64>) -> usize {
    entry[field]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|s| label_id(s, movie))
        .filter(|id| genres.contains(id))
        .collect::<BTreeSet<_>>()
        .len()
}

fn audio_matches(movie: &Value, language: &str) -> bool {
    if movie["hasFile"] != true {
        return false;
    }
    let Some(audio) = movie["audioLanguages"].as_str() else {
        return false;
    };
    audio.split(['/', ',', ';', '|']).any(|token| {
        let label = token.trim().to_lowercase();
        let code = match label.as_str() {
            "fr" | "fra" | "fre" | "french" | "français" => "fr",
            "en" | "eng" | "english" => "en",
            "de" | "deu" | "ger" | "german" | "deutsch" => "de",
            "es" | "spa" | "spanish" | "español" => "es",
            "it" | "ita" | "italian" | "italiano" => "it",
            _ => return false,
        };
        code == language
    })
}

/// Rejects ambiguous movie joins, including conflicting editions.
pub(super) fn catalogue(data: Option<&Value>) -> BTreeMap<u64, Option<&Value>> {
    let mut movies = BTreeMap::new();
    let rows = data.and_then(|v| v["movies"].as_array());
    for row in rows.into_iter().flatten() {
        if let Some(id) = row["tmdbId"].as_u64().filter(|id| *id > 0) {
            if movies.insert(id, Some(row)).is_some() {
                movies.insert(id, None);
            }
        }
    }
    movies
}

fn movie_genres(movie: &Value) -> BTreeSet<u64> {
    movie["genres"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|s| genre_id(s, true))
        .collect()
}

/// Adds reasons derived solely from permitted local evidence.
pub(super) fn apply(
    row: &mut Value,
    entry: &Value,
    mut genres: BTreeSet<u64>,
    local: Option<&Value>,
) -> bool {
    let movie = row["mediaType"] == "movie";
    if let Some(item) = local {
        genres.extend(movie_genres(item));
    }
    if overlap(entry, "avoidedGenres", movie, &genres) > 0 {
        return false;
    }
    let preferred = overlap(entry, "preferredGenres", movie, &genres);
    let audio = entry["audioLanguage"]
        .as_str()
        .is_some_and(|lang| local.is_some_and(|item| audio_matches(item, lang)));
    row["preferredGenreOverlap"] = json!(preferred);
    row["preferredAudioObserved"] = json!(audio.then_some(true));
    row["audioEvidence"] = json!(audio.then_some("radarrMovieFileMetadata"));
    row["genreEvidenceAvailable"] = json!(!genres.is_empty());
    if !movie {
        row["seasonAvailabilityVerified"] = json!(false);
    }
    if preferred > 0 || audio {
        row["reason"] = json!("explicitAdministratorPreference");
    }
    true
}

/// Prefers explicit matches, then observed genre overlap. Ties retain provider order.
pub(super) fn sort(matches: &mut Vec<Value>) -> bool {
    matches.sort_by_key(|row| {
        std::cmp::Reverse((
            row["preferredGenreOverlap"].as_u64().unwrap_or_default(),
            row["preferredAudioObserved"] == true,
            row["personalGenreOverlap"].as_u64().unwrap_or_default(),
        ))
    });
    matches.truncate(MAX_CANDIDATES);
    matches.iter().any(|row| {
        row["personalGenreOverlap"].as_u64().unwrap_or_default() > 0
            || row["reason"] == "explicitAdministratorPreference"
    })
}

/// Offers library movies when no discovery service is configured.
pub(super) async fn local(c: &Shared, groups: &[Value], all: &[Value]) -> Value {
    let fetch = crate::radarr_catalog::search_catalog(c.clone(), false);
    let reply = tokio::time::timeout(std::time::Duration::from_secs(8), fetch).await;
    let Ok(Ok(Json(data))) = reply else {
        return json!({"availability":"unavailable","matches":[]});
    };
    let Some(entry) = entry(c, true).await else {
        return json!({"availability":"unavailable","matches":[]});
    };
    let movies = catalogue(Some(&data));
    let observed: BTreeSet<_> = seeds(all).into_iter().collect();
    let profile = genre_profile(groups);
    let mut matches = Vec::new();
    for (&id, item) in movies.iter().take(MAX_LOCAL) {
        let Some(movie) = item else {
            continue;
        };
        if observed.contains(&("movie", id)) || movie["hasFile"] != true {
            continue;
        }
        let Some(title) = movie["title"].as_str().filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let genres = movie_genres(movie);
        let hit = genres
            .iter()
            .filter(|g| profile.contains(&(true, **g)))
            .count();
        let mut row = json!({"id":id,"mediaType":"movie","title":title,"cataloguePresent":true,
            "personalGenreOverlap":hit,"unwatchedVerified":false,"alreadyRequested":null,
            "reason":"localPersonalGenreOverlap","matchedKnownHistoryTmdbId":false});
        if apply(&mut row, &entry, genres, Some(movie))
            && (hit > 0 || row["reason"] == "explicitAdministratorPreference")
        {
            matches.push(row);
        }
    }
    let personalized = sort(&mut matches);
    json!({"availability":"partial","matches":matches,"personalized":personalized,
        "rankingScope":"localMovieCatalogue","catalogueTruncated":movies.len()>MAX_LOCAL,
        "personalHistorySentToDiscoveryProvider":false,"readOnly":true,"absenceProvesUnwatched":false})
}
