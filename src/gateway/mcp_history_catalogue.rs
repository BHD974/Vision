//! Read-only catalogue matching for playback events by verified external IDs.
use super::*;
use std::collections::BTreeMap;

#[path = "mcp_history_genre_counts.rs"]
mod genre_counts;

pub(super) async fn enrich(
    c: &Shared,
    items: &mut [Value],
    deadline: tokio::time::Instant,
    args: &Args,
    plex_binding: Option<(&str, u64)>,
) -> (bool, bool) {
    if let Some((connection, revision)) = plex_binding {
        // Only the background worker fetches provider metadata.
        crate::plex::personal_metadata(
            c,
            items,
            tokio::time::Instant::now(),
            args.combined,
            connection,
            revision,
        )
        .await;
    }
    if !args.libraries {
        fill_missing_genres(items);
        return (false, false);
    }
    let needs_movies = items.iter().any(|item| {
        item["kind"] == "movie"
            && (item["tmdbId"].as_u64().is_some_and(|id| id > 0)
                || has_external(item, "tmdb://")
                || has_external(item, "imdb://"))
    });
    let needs_series = items.iter().any(|item| {
        item["kind"] == "episode"
            && (item["seriesTvdbId"].as_u64().is_some_and(|id| id > 0)
                || item["seriesTmdbId"].as_u64().is_some_and(|id| id > 0)
                || has_external(item, "tvdb://")
                || has_external(item, "tmdb://")
                || has_external(item, "imdb://"))
    });
    let (movies, series) = tokio::join!(
        async {
            if !needs_movies {
                return None;
            }
            let fetch = crate::radarr_catalog::search_catalog(c.clone(), false);
            tokio::time::timeout_at(deadline, fetch)
                .await
                .ok()
                .and_then(Result::ok)
                .map(|Json(value)| value)
        },
        async {
            if !needs_series {
                return None;
            }
            let fetch = crate::sonarr_catalog::search_catalog(c.clone());
            tokio::time::timeout_at(deadline, fetch)
                .await
                .ok()
                .and_then(Result::ok)
                .map(|Json(value)| value)
        },
    );
    attach_catalogue(items, movies.as_ref(), series.as_ref());
    fill_missing_genres(items);
    (movies.is_some(), series.is_some())
}

fn has_genres(value: &Value) -> bool {
    value.as_array().is_some_and(|genres| {
        genres
            .iter()
            .filter_map(Value::as_str)
            .any(|name| !name.trim().is_empty())
    })
}

pub(super) fn fill_missing_genres(items: &mut [Value]) {
    for item in items {
        let history = &item["historyGenres"];
        let metadata = &item["plexMetadata"]["genres"];
        let (fallback, source) = if has_genres(history)
            || (history.as_array().is_some_and(Vec::is_empty) && !has_genres(metadata))
        {
            (history, "plexHistory")
        } else {
            (metadata, "plexMetadata")
        };
        if !has_genres(&item["catalogue"]["genres"]) {
            if has_genres(fallback) || fallback.as_array().is_some_and(Vec::is_empty) {
                item["catalogue"]["genres"] = fallback.clone();
                item["catalogue"]["genreEvidence"] = json!(source);
                item["catalogue"]["genreStatus"] = if has_genres(&item["catalogue"]["genres"]) {
                    json!("available")
                } else {
                    json!("explicitlyEmpty")
                };
            } else if item["catalogue"]["genreStatus"] != "explicitlyEmpty" {
                item["catalogue"]["genreStatus"] = json!("unknown");
            }
        } else {
            item["catalogue"]["genreStatus"] = json!("available");
        }
        if genre_known(item) {
            let evidence = item["catalogue"]["genreEvidence"].as_str();
            let scope = match (item["kind"].as_str(), evidence) {
                (Some("episode"), Some("plexHistory")) => "episode",
                (Some("episode"), Some("plexMetadata" | "arrCatalogue")) => "series",
                (Some("movie"), _) => "movie",
                _ => "unknown",
            };
            item["catalogue"]["genreScope"] = json!(scope);
        }
    }
}
fn genre_known(item: &Value) -> bool {
    has_genres(&item["catalogue"]["genres"])
        || item["catalogue"]["genreStatus"] == "explicitlyEmpty"
}

/// Counts missing evidence before filtering, independently of page size.
pub(super) fn filter_events(items: &mut Vec<Value>, args: &Args) -> Value {
    let mut missing_genres = 0;
    let mut empty_genres = 0;
    let mut metadata_status = std::collections::BTreeMap::<&str, usize>::new();
    let mut missing_dates = 0;
    let mut missing_titles = 0;
    let considered = items.len();
    let genre_coverage = genre_counts::summarize(items, args);
    items.retain(|item| {
        let status = match item["plexMetadataStatus"].as_str() {
            Some("matchedProviderKey") => "matchedProviderKey",
            Some("conflictingExternalIdentity") => "conflictingExternalIdentity",
            Some("parentLookupPending") => "parentLookupPending",
            Some("missingProviderKey") => "missingProviderKey",
            Some("lookupBudgetReached") => "lookupBudgetReached",
            Some("unavailable") => "unavailable",
            _ => "noPlexMetadataEvidence",
        };
        *metadata_status.entry(status).or_default() += 1;
        if args.genre.is_some() || !args.genres.is_empty() {
            if !genre_known(item) {
                missing_genres += 1;
            } else if item["catalogue"]["genreStatus"] == "explicitlyEmpty" {
                empty_genres += 1;
            }
        }
        let dated = args.after.is_some() || args.before.is_some();
        if dated && history_utc::event_time(item).is_none() {
            missing_dates += 1;
        }
        if args.query.is_some() {
            let titles = [
                &item["title"],
                &item["seriesTitle"],
                &item["catalogue"]["title"],
                &item["plexMetadata"]["title"],
            ];
            let mut names = titles.iter().filter_map(|v| v.as_str());
            if !names.any(|s| !s.trim().is_empty()) {
                missing_titles += 1;
            }
        }
        history_match(item, args)
    });
    json!({"considered":considered,"matched":items.len(),"genreMode":args.genre_mode,
        "missingRequestedGenres":missing_genres,
        "explicitlyEmptyRequestedGenres":empty_genres,"plexMetadataStatusCounts":metadata_status,
        "missingRequestedDates":missing_dates,"missingRequestedTitles":missing_titles,
        "genreCoverage":genre_coverage})
}
fn has_external(item: &Value, prefix: &str) -> bool {
    item["externalIds"].as_array().is_some_and(|ids| {
        ids.iter().filter_map(Value::as_str).any(|id| {
            id.strip_prefix(prefix)
                .is_some_and(|value| !value.is_empty())
        })
    })
}

// A missing Sonarr TMDB ID cannot contradict a verified parent TVDB match.
fn matched_identity(item: &Value, entry: &Value, kind: bool) -> bool {
    let source_field = if kind { "tmdbId" } else { "seriesTvdbId" };
    let target_field = if kind { "tmdbId" } else { "tvdbId" };
    let numeric = item[source_field].as_u64().filter(|id| *id > 0);
    if numeric.is_some_and(|id| entry[target_field].as_u64() != Some(id)) {
        return false;
    }
    let series_tmdb = (!kind)
        .then(|| item["seriesTmdbId"].as_u64().filter(|id| *id > 0))
        .flatten();
    if let Some(id) = series_tmdb {
        match entry["tmdbId"].as_u64() {
            None | Some(0) if numeric.is_some() => {}
            Some(actual) if actual == id => {}
            _ => return false,
        }
    }
    let external = item["externalIds"].as_array();
    let mut matched = numeric.is_some() || series_tmdb.is_some();
    for id in external.into_iter().flatten().filter_map(Value::as_str) {
        if !kind {
            if let Some(value) = id.strip_prefix("tmdb://") {
                if entry["tmdbId"]
                    .as_u64()
                    .is_none_or(|id| id == 0 || id.to_string() != value)
                {
                    return false;
                }
                matched = true;
            }
        }
        let fields = if kind {
            [("tmdb://", "tmdbId"), ("imdb://", "imdbId")]
        } else {
            [("tvdb://", "tvdbId"), ("imdb://", "imdbId")]
        };
        for (prefix, field) in fields {
            if let Some(value) = id.strip_prefix(prefix) {
                let candidate = &entry[field];
                let same = !value.is_empty()
                    && (candidate.as_str().is_some_and(|stored| stored == value)
                        || candidate
                            .as_u64()
                            .is_some_and(|stored| stored > 0 && stored.to_string() == value));
                if !same {
                    return false;
                }
                matched = true;
            }
        }
    }
    matched
}

type CatalogueRows<'a> = BTreeMap<(&'static str, String), Vec<&'a Value>>;

fn catalogue_rows(rows: &[Value]) -> CatalogueRows<'_> {
    let mut keys = CatalogueRows::new();
    for row in rows {
        for field in ["tmdbId", "tvdbId", "imdbId"] {
            let id = row[field]
                .as_u64()
                .filter(|id| *id > 0)
                .map(|id| id.to_string())
                .or_else(|| {
                    row[field]
                        .as_str()
                        .filter(|id| !id.is_empty())
                        .map(str::to_owned)
                });
            if let Some(id) = id {
                keys.entry((field, id)).or_default().push(row);
            }
        }
    }
    keys
}

fn primary_key(item: &Value, movie: bool) -> Option<(&'static str, String)> {
    let fields: &[(&str, &'static str)] = if movie {
        &[("tmdbId", "tmdbId")]
    } else {
        &[("seriesTvdbId", "tvdbId"), ("seriesTmdbId", "tmdbId")]
    };
    for &(source, target) in fields {
        if let Some(id) = item[source].as_u64().filter(|id| *id > 0) {
            return Some((target, id.to_string()));
        }
    }
    for id in item["externalIds"].as_array().into_iter().flatten() {
        let Some((provider, value)) = id.as_str().and_then(|id| id.split_once("://")) else {
            continue;
        };
        let field = match provider {
            "tmdb" => "tmdbId",
            "tvdb" if !movie => "tvdbId",
            "imdb" => "imdbId",
            _ => continue,
        };
        if !value.is_empty() {
            return Some((field, value.to_owned()));
        }
    }
    None
}

fn attach_catalogue(items: &mut [Value], movies: Option<&Value>, series: Option<&Value>) {
    let movies = movies
        .and_then(|catalogue| catalogue["movies"].as_array())
        .map(|rows| catalogue_rows(rows));
    let series = series
        .and_then(|catalogue| catalogue["series"].as_array())
        .map(|rows| catalogue_rows(rows));
    for item in items {
        let original = item["catalogue"].clone();
        attach_catalogue_item(item, movies.as_ref(), series.as_ref());
        if !has_genres(&item["catalogue"]["genres"])
            && (has_genres(&original["genres"]) || original["genreStatus"] == "explicitlyEmpty")
        {
            item["catalogue"]["genres"] = original["genres"].clone();
            item["catalogue"]["genreEvidence"] = original["genreEvidence"].clone();
            item["catalogue"]["genreStatus"] = original["genreStatus"].clone();
        }
    }
}

fn attach_catalogue_item(
    item: &mut Value,
    movies: Option<&CatalogueRows<'_>>,
    series: Option<&CatalogueRows<'_>>,
) {
    let kind = match item["kind"].as_str() {
        Some("movie") => true,
        Some("episode") => false,
        _ => return,
    };
    let Some(key) = primary_key(item, kind) else {
        item["catalogue"] = json!({"availability":"unknown","reason":"missingExternalId"});
        return;
    };
    let identity_source = if item["externalIds"]
        .as_array()
        .is_some_and(|ids| !ids.is_empty())
    {
        "plexGuid"
    } else if kind {
        "tmdbId"
    } else if key.0 == "tvdbId" {
        "tvdbId"
    } else {
        "seriesTmdbId"
    };
    let Some(matches) = (if kind { movies } else { series }) else {
        item["catalogue"] = json!({"availability":"unavailable"});
        return;
    };
    let mut found = matches
        .get(&key)
        .into_iter()
        .flatten()
        .copied()
        .filter(|entry| matched_identity(item, entry, kind));
    let first = found.next();
    let unique = first.is_some() && found.next().is_none();
    if let Some(entry) = first.filter(|_| unique) {
        item["catalogue"] = json!({
            "availability":"confirmed","identitySource":identity_source,
            "id":entry.get("id"),"title":entry.get("title"),"tmdbId":entry.get("tmdbId"),
            "tvdbId":entry.get("tvdbId"),
            "genres":entry.get("genres"),"hasFile":entry.get("hasFile"),
            "year":entry.get("year"),"mediaType":if kind {"movie"} else {"series"},
            "genreEvidence":"arrCatalogue","identityConfidence":"exactUniqueExternalId"
        });
        if kind {
            item["catalogue"]["currentFile"] = json!({
                "quality":entry.get("quality"),"videoCodec":entry.get("videoCodec"),
                "audioLanguages":entry.get("audioLanguages"),"resolution":entry.get("resolution"),
                "videoDynamicRange":entry.get("videoDynamicRange"),
                "evidence":"currentRadarrCatalogue","watchedFileEstablished":false
            });
        }
    } else {
        item["catalogue"] = json!({"availability":"unknown","reason":"unmatchedOrAmbiguousId"});
    }
}

#[cfg(test)]
#[path = "mcp_history_catalogue_tests.rs"]
mod tests;
