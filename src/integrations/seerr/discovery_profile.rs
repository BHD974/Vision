use serde_json::{json, Value};
use std::collections::BTreeSet;

const MAX_HISTORY_SAMPLE: usize = 1000;

/// Summarizes distinct observed native media identities within one source only.
pub(super) fn summarize(payload: Option<&Value>, kind_field: &str) -> Value {
    let Some(items) = payload
        .and_then(|v| v.get("items"))
        .and_then(Value::as_array)
    else {
        return json!({"coverage":"unavailable"});
    };
    let mut viewers = BTreeSet::new();
    let mut unidentified = false;
    let mut movies = BTreeSet::new();
    let mut episodes = BTreeSet::new();
    for item in items.iter().take(MAX_HISTORY_SAMPLE) {
        let Some(id) = item.get("mediaId").and_then(Value::as_str) else {
            continue;
        };
        if id.trim().is_empty() {
            continue;
        }
        let viewer = if kind_field == "type" {
            item.get("accountId").and_then(|id| {
                id.as_u64().map(|n| n.to_string()).or_else(|| {
                    id.as_str()
                        .filter(|s| !s.trim().is_empty())
                        .map(str::to_owned)
                })
            })
        } else {
            item.pointer("/viewer/id")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
        };
        if let Some(viewer) = viewer {
            viewers.insert(viewer);
        } else {
            unidentified = true;
        }
        match item.get(kind_field).and_then(Value::as_str) {
            Some("movie" | "Movie") => {
                movies.insert(id);
            }
            Some("episode" | "Episode") => {
                episodes.insert(id);
            }
            _ => {}
        }
    }
    json!({
        "coverage":"sample",
        "scope":"server",
        "distinctViewers":viewers.len(),
        "singleIdentifiedViewer":viewers.len() == 1 && !unidentified,
        "sampleSize":items.len().min(MAX_HISTORY_SAMPLE),
        "distinctMovies":movies.len(),
        "distinctEpisodes":episodes.len()
    })
}

// Require independent agreement when both sources provide enough observations.
fn source_preference(profile: &Value) -> Option<&'static str> {
    let movies = profile["distinctMovies"].as_u64()?;
    let episodes = profile["distinctEpisodes"].as_u64()?;
    if movies >= 5 && episodes == 0 {
        Some("movie")
    } else if episodes >= 5 && movies == 0 {
        Some("tv")
    } else {
        None
    }
}

/// Returns a conservative format signal, not a genre or individual preference.
pub(super) fn format_preference(plex: &Value, quven: &Value) -> Option<&'static str> {
    match (source_preference(plex), source_preference(quven)) {
        (Some(a), Some(b)) if a == b => Some(a),
        (Some(a), None) if quven["coverage"] == "unavailable" => Some(a),
        (None, Some(b)) if plex["coverage"] == "unavailable" => Some(b),
        _ => None,
    }
}

/// Preserves provider order within each format and explains the optional boost.
pub(super) fn rank_formats(items: &mut [Value], preference: Option<&str>) {
    if let Some(kind) = preference {
        for item in items.iter_mut() {
            if item["mediaType"].as_str() == Some(kind) && item["reason"] == "provider_trending" {
                item["reason"] = json!("server_format_signal");
            }
        }
        items.sort_by_key(|item| match item["reason"].as_str() {
            Some("observed_media_similarity") => 0,
            Some("server_format_signal") => 1,
            _ => 2,
        });
    }
}

/// Classifies anime conservatively, using provider-declared TV genre 16 only.
/// A Japanese origin alone is not sufficient evidence for anime.
pub(super) fn tv_category(item: &Value) -> &'static str {
    if item["mediaType"] != "tv" {
        return "other";
    }
    let animation = item["genreIds"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|id| id.as_u64() == Some(16));
    let japanese = item["originCountry"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|country| country.as_str() == Some("JP"));
    let japanese_language = item["originalLanguage"] == "ja";
    if animation && (japanese || japanese_language) {
        "anime"
    } else {
        "tv"
    }
}

/// Diversifies recent canonical seeds without counting episodes as repeat viewings.
pub(super) fn balanced_seeds(
    seeds: &[(&'static str, u64)],
    limit: usize,
) -> Vec<(&'static str, u64)> {
    let mut movies = seeds.iter().copied().filter(|(kind, _)| *kind == "movie");
    let mut series = seeds.iter().copied().filter(|(kind, _)| *kind == "tv");
    let mut result = Vec::new();
    while result.len() < limit {
        let Some(seed) = movies.next().or_else(|| series.next()) else {
            break;
        };
        result.push(seed);
        if result.len() < limit {
            if let Some(seed) = series.next() {
                result.push(seed);
            }
        }
    }
    result
}

/// Prioritizes movies with distinct, completed playback events within one server.
pub(super) fn prioritize_rewatched_movies(
    seeds: &mut [(&'static str, u64)],
    payload: Option<&Value>,
) {
    let mut events = std::collections::BTreeMap::<u64, BTreeSet<(&str, &str)>>::new();
    for item in payload
        .and_then(|v| v["items"].as_array())
        .into_iter()
        .flatten()
        .take(MAX_HISTORY_SAMPLE)
    {
        if !matches!(item["kind"].as_str(), Some("movie" | "Movie")) || item["watchedToEnd"] != true
        {
            continue;
        }
        let id = item["tmdbId"]
            .as_u64()
            .or_else(|| item["tmdbId"].as_str()?.parse().ok());
        if let (Some(id), Some(start), Some(end)) =
            (id, item["startedUtc"].as_str(), item["endedUtc"].as_str())
        {
            if id > 0 && !start.is_empty() && !end.is_empty() && start < end {
                events.entry(id).or_default().insert((start, end));
            }
        }
    }
    seeds.sort_by_key(|(kind, id)| {
        std::cmp::Reverse(if *kind == "movie" {
            events
                .get(id)
                .map_or(0, |plays| plays.len().saturating_sub(1))
        } else {
            0
        })
    });
}

/// Extracts canonical movie and parent-series identities from observed Quven plays.
pub(super) fn quven_seeds(payload: Option<&Value>) -> Vec<(&'static str, u64)> {
    let mut seen = BTreeSet::new();
    payload
        .and_then(|v| v["items"].as_array())
        .into_iter()
        .flatten()
        .take(MAX_HISTORY_SAMPLE)
        .filter_map(|item| {
            let (kind, raw) = match item["kind"].as_str()? {
                "movie" | "Movie" => ("movie", &item["tmdbId"]),
                "episode" | "Episode" => ("tv", item.pointer("/series/tmdbId")?),
                _ => return None,
            };
            let id = raw
                .as_u64()
                .or_else(|| raw.as_str()?.parse::<u64>().ok())
                .filter(|id| *id > 0)?;
            seen.insert((kind, id)).then_some((kind, id))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeat_movie_signal_requires_distinct_completed_events() {
        let data = json!({"items":[
            {"kind":"movie","tmdbId":2,"watchedToEnd":true,"startedUtc":"a","endedUtc":"b"},
            {"kind":"movie","tmdbId":2,"watchedToEnd":true,"startedUtc":"a","endedUtc":"b"},
            {"kind":"movie","tmdbId":2,"watchedToEnd":true,"startedUtc":"c","endedUtc":"d"},
            {"kind":"movie","tmdbId":1,"watchedToEnd":false,"startedUtc":"e","endedUtc":"f"}
        ]});
        let mut seeds = [("movie", 1), ("movie", 2)];
        prioritize_rewatched_movies(&mut seeds, Some(&data));
        assert_eq!(seeds, [("movie", 2), ("movie", 1)]);
    }

    #[test]
    fn seed_balance_preserves_recent_order_and_both_formats() {
        let seeds = [("movie", 1), ("movie", 2), ("movie", 3), ("tv", 4)];
        assert_eq!(
            balanced_seeds(&seeds, 3),
            vec![("movie", 1), ("tv", 4), ("movie", 2)]
        );
        assert!(balanced_seeds(&seeds, 0).is_empty());
    }

    #[test]
    fn quven_seeds_use_parent_identity_and_deduplicate() {
        let data = json!({"items":[
            {"kind":"episode","tmdbId":99,"series":{"tmdbId":42}},
            {"kind":"episode","tmdbId":100,"series":{"tmdbId":42}},
            {"kind":"episode","tmdbId":101},
            {"kind":"movie","tmdbId":"42"},
            {"kind":"movie","tmdbId":0}
        ]});
        assert_eq!(quven_seeds(Some(&data)), vec![("tv", 42), ("movie", 42)]);
    }

    #[test]
    fn conflicting_or_mixed_sources_do_not_create_a_preference() {
        let movies = json!({"coverage":"sample","distinctMovies":5,"distinctEpisodes":0});
        let tv = json!({"coverage":"sample","distinctMovies":0,"distinctEpisodes":5});
        let missing = json!({"coverage":"unavailable"});
        assert_eq!(format_preference(&movies, &tv), None);
        assert_eq!(format_preference(&movies, &missing), Some("movie"));
        let mut items = [
            json!({"mediaType":"tv","reason":"provider_trending"}),
            json!({"mediaType":"movie","reason":"provider_trending"}),
        ];
        rank_formats(&mut items, Some("movie"));
        assert_eq!(items[0]["reason"], "server_format_signal");
    }

    #[test]
    fn anime_requires_both_animation_and_japanese_origin() {
        assert_eq!(
            tv_category(&json!({"mediaType":"tv","genreIds":[16],"originCountry":["JP"]})),
            "anime"
        );
        assert_eq!(
            tv_category(&json!({"mediaType":"tv","genreIds":[16],"originCountry":["US"]})),
            "tv"
        );
        assert_eq!(
            tv_category(&json!({"mediaType":"tv","genreIds":[18],"originCountry":["JP"]})),
            "tv"
        );
        assert_eq!(
            tv_category(&json!({"mediaType":"tv","genreIds":[16]})),
            "tv"
        );
        assert_eq!(
            tv_category(&json!({"mediaType":"tv","genreIds":[16],"originalLanguage":"ja"})),
            "anime"
        );
    }

    #[test]
    fn viewer_scope_requires_every_observation_to_be_identified() {
        let data = json!({"items":[
            {"mediaId":"1","type":"movie","accountId":1},
            {"mediaId":"2","type":"movie","accountId":2}
        ]});
        let profile = summarize(Some(&data), "type");
        assert_eq!(profile["distinctViewers"], 2);
        assert_eq!(profile["singleIdentifiedViewer"], false);
        let data = json!({"items":[
            {"mediaId":"1","kind":"movie","viewer":{"id":"a"}},
            {"mediaId":"2","kind":"movie"}
        ]});
        assert_eq!(
            summarize(Some(&data), "kind")["singleIdentifiedViewer"],
            false
        );
        let data = json!({"items":[
            {"mediaId":"1","kind":"movie","viewer":{"id":"a"}}
        ]});
        assert_eq!(
            summarize(Some(&data), "kind")["singleIdentifiedViewer"],
            true
        );
    }

    #[test]
    fn ranking_never_relabels_observed_similarity_as_trending() {
        let mut items = [
            json!({"mediaType":"tv","reason":"observed_media_similarity"}),
            json!({"mediaType":"movie","reason":"provider_trending"}),
        ];
        rank_formats(&mut items, Some("movie"));
        assert_eq!(items[0]["reason"], "observed_media_similarity");
        assert_eq!(items[1]["reason"], "server_format_signal");
    }

    #[test]
    fn history_is_source_scoped_and_deduplicated() {
        let data = json!({"items":[
            {"mediaId":"1","type":"movie"},
            {"mediaId":"1","type":"movie"},
            {"mediaId":"1","type":"episode"},
            {"mediaId":"","type":"movie"},
            {"mediaId":"2","type":"unknown"}
        ]});
        let result = summarize(Some(&data), "type");
        assert_eq!(result["distinctMovies"], 1);
        assert_eq!(result["distinctEpisodes"], 1);
        assert_eq!(summarize(None, "type")["coverage"], "unavailable");
    }
}
