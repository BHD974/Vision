//! Read-only catalogue matching for playback events by verified external IDs.
use super::*;

pub(super) async fn enrich(
    c: &Shared,
    items: &mut [Value],
    deadline: tokio::time::Instant,
) -> (bool, bool) {
    let needs_movies = items.iter().any(|item| {
        item["kind"] == "movie"
            && (item["tmdbId"].as_u64().is_some_and(|id| id > 0)
                || has_external(item, "tmdb://")
                || has_external(item, "imdb://"))
    });
    let needs_series = items.iter().any(|item| {
        item["kind"] == "episode"
            && (item["seriesTvdbId"].as_u64().is_some_and(|id| id > 0)
                || has_external(item, "tvdb://")
                || has_external(item, "imdb://"))
    });
    let (movies, series) = tokio::join!(
        async {
            if !needs_movies {
                return None;
            }
            tokio::time::timeout_at(
                deadline,
                crate::radarr_catalog::radarr_movies(State(c.clone())),
            )
            .await
            .ok()
            .and_then(Result::ok)
            .map(|Json(value)| value)
        },
        async {
            if !needs_series {
                return None;
            }
            tokio::time::timeout_at(
                deadline,
                crate::sonarr_catalog::sonarr_series(State(c.clone())),
            )
            .await
            .ok()
            .and_then(Result::ok)
            .map(|Json(value)| value)
        },
    );
    attach_catalogue(items, movies.as_ref(), series.as_ref());
    (movies.is_some(), series.is_some())
}

fn has_external(item: &Value, prefix: &str) -> bool {
    item["externalIds"].as_array().is_some_and(|ids| {
        ids.iter().filter_map(Value::as_str).any(|id| {
            id.strip_prefix(prefix)
                .is_some_and(|value| !value.is_empty())
        })
    })
}

// Every supplied supported ID must agree with the same catalogue entry.
fn matched_identity(item: &Value, entry: &Value, kind: bool) -> bool {
    let source_field = if kind { "tmdbId" } else { "seriesTvdbId" };
    let target_field = if kind { "tmdbId" } else { "tvdbId" };
    let numeric = item[source_field].as_u64().filter(|id| *id > 0);
    if numeric.is_some_and(|id| entry[target_field].as_u64() != Some(id)) {
        return false;
    }
    let external = item["externalIds"].as_array();
    let mut matched = numeric.is_some();
    for id in external.into_iter().flatten().filter_map(Value::as_str) {
        let fields = if kind {
            [("tmdb://", "tmdbId"), ("imdb://", "imdbId")]
        } else {
            [("tvdb://", "tvdbId"), ("imdb://", "imdbId")]
        };
        for (prefix, field) in fields {
            if let Some(value) = id.strip_prefix(prefix) {
                let candidate = &entry[field];
                let same = candidate.as_str().is_some_and(|stored| stored == value)
                    || candidate
                        .as_u64()
                        .is_some_and(|stored| stored > 0 && stored.to_string() == value);
                if !same {
                    return false;
                }
                matched = true;
            }
        }
    }
    matched
}

fn attach_catalogue(items: &mut [Value], movies: Option<&Value>, series: Option<&Value>) {
    for item in items {
        let kind = item["kind"] == "movie";
        let external = item["externalIds"].as_array().is_some();
        let identity_source = if external {
            "plexGuid"
        } else if kind {
            "tmdbId"
        } else {
            "tvdbId"
        };
        let matches = if kind {
            movies.and_then(|catalogue| catalogue["movies"].as_array())
        } else {
            series.and_then(|catalogue| catalogue["series"].as_array())
        };
        let has_identity = if kind {
            item["tmdbId"].as_u64().is_some_and(|id| id > 0)
                || has_external(item, "tmdb://")
                || has_external(item, "imdb://")
        } else {
            item["seriesTvdbId"].as_u64().is_some_and(|id| id > 0)
                || has_external(item, "tvdb://")
                || has_external(item, "imdb://")
        };
        if !has_identity {
            item["catalogue"] = json!({"availability":"unknown","reason":"missingExternalId"});
            continue;
        }
        let Some(matches) = matches else {
            item["catalogue"] = json!({"availability":"unavailable"});
            continue;
        };
        let mut found = matches
            .iter()
            .filter(|entry| matched_identity(item, entry, kind));
        let first = found.next();
        let unique = first.is_some() && found.next().is_none();
        if let Some(entry) = first.filter(|_| unique) {
            item["catalogue"] = json!({
                "availability":"confirmed","identitySource":identity_source,
                "id":entry.get("id"),"title":entry.get("title"),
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plex_guids_require_consistent_external_identity() {
        let movies = json!({"movies":[
            {"id":7,"tmdbId":123,"imdbId":"tt123"},
            {"id":8,"tmdbId":999,"imdbId":"tt999"}
        ]});
        let mut events = vec![
            json!({"kind":"movie","externalIds":["tmdb://123","imdb://tt123"]}),
            json!({"kind":"movie","externalIds":["tmdb://123","imdb://tt999"]}),
            json!({"kind":"movie","externalIds":["tmdb://123","imdb://ttUNKNOWN"]}),
        ];
        attach_catalogue(&mut events, Some(&movies), None);
        assert_eq!(events[0]["catalogue"]["id"], 7);
        assert_eq!(events[1]["catalogue"]["availability"], "unknown");
        assert_eq!(events[2]["catalogue"]["availability"], "unknown");
    }

    #[test]
    fn ambiguous_catalogue_ids_are_never_confirmed() {
        let mut events = vec![json!({"kind":"movie","tmdbId":123})];
        let movies = json!({"movies":[
            {"id":1,"tmdbId":123},
            {"id":2,"tmdbId":123}
        ]});
        attach_catalogue(&mut events, Some(&movies), None);
        assert_eq!(events[0]["catalogue"]["availability"], "unknown");
    }

    #[test]
    fn exact_id_match_enriches_only_unique_catalogue_entry() {
        let mut events = vec![
            json!({"kind":"movie","tmdbId":123,"title":"Other Title"}),
            json!({"kind":"episode","seriesTvdbId":44}),
            json!({"kind":"movie","title":"Crime"}),
        ];
        let movies = json!({"movies":[{"id":7,"tmdbId":123,
            "title":"Alien","genres":["Science Fiction"],"hasFile":true}]});
        let series = json!({"series":[{"id":9,"tvdbId":44,
            "title":"Series","genres":["Documentary"]}]});
        attach_catalogue(&mut events, Some(&movies), Some(&series));
        assert_eq!(events[0]["catalogue"]["availability"], "confirmed");
        assert_eq!(events[0]["catalogue"]["id"], 7);
        assert_eq!(
            events[0]["catalogue"]["identityConfidence"],
            "exactUniqueExternalId"
        );
        assert_eq!(events[1]["catalogue"]["id"], 9);
        assert_eq!(events[2]["catalogue"]["availability"], "unknown");
    }
}
