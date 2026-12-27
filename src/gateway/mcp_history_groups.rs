//! Aggregate playback evidence without inferring completion from a play.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[path = "mcp_history_group_identity.rs"]
mod identity;

#[derive(Default)]
struct Group {
    title: Value,
    tmdb_id: Value,
    catalogue_id: Value,
    plex_id: Value,
    kind: Value,
    plex_genres: std::collections::BTreeSet<String>,
    plex_genre_rows: usize,
    genres: BTreeMap<String, String>,
    last_event: Option<String>,
    plays: usize,
    sources: BTreeMap<&'static str, usize>,
    completed: usize,
    unknown: usize,
    not_marked_complete: usize,
    episodes: BTreeSet<(u64, u64)>,
    completed_episodes: BTreeSet<(u64, u64)>,
}

impl Group {
    fn observe(&mut self, item: &Value) {
        self.plays += 1;
        let source = match item["source"].as_str() {
            Some("plex") => "plex",
            Some("quven") => "quven",
            Some("jellyfin") => "jellyfin",
            _ => return,
        };
        *self.sources.entry(source).or_default() += 1;
    }
}

fn external_id(item: &Value, prefix: &str, field: &str) -> Option<u64> {
    let mut ids = BTreeSet::new();
    if let Some(id) = item[field].as_u64().filter(|id| *id > 0) {
        ids.insert(id);
    }
    for value in item["externalIds"].as_array().into_iter().flatten() {
        if let Some(id) = value
            .as_str()
            .and_then(|value| value.strip_prefix(prefix))
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|id| *id > 0)
        {
            ids.insert(id);
        }
    }
    if ids.len() == 1 {
        ids.first().copied()
    } else {
        None
    }
}

/// Explains event, group and recommendation denominators before pagination.
pub(super) fn filtered(mut events: Vec<Value>, args: &Args, stats: &mut Value) -> Vec<Value> {
    if !args.combined {
        for event in events.iter_mut().filter(|item| item.is_object()) {
            event["source"] = json!(source_name(args.source));
        }
    }
    let groups = summarize(&events);
    let mut resolved = 0;
    let mut unresolved = 0_u64;
    let mut shared = 0;
    let mut eligible = 0;
    let mut by_kind = BTreeMap::<&str, (usize, usize)>::new();
    for group in &groups {
        if group["kind"] == "unresolved" {
            unresolved += group["playEvents"].as_u64().unwrap_or_default();
            continue;
        }
        resolved += 1;
        let kind = if group["kind"] == "series" {
            "series"
        } else {
            "movie"
        };
        let row = by_kind.entry(kind).or_default();
        row.0 += 1;
        if group["genres"].as_array().is_some_and(|g| !g.is_empty()) {
            row.1 += 1;
        }
        if group["observationsBySource"]
            .as_object()
            .is_some_and(|sources| sources.len() > 1)
        {
            shared += 1;
        }
        if group["tmdbId"].as_u64().is_some_and(|id| id > 0) {
            eligible += 1;
        }
    }
    let mut coverage = json!({});
    for (kind, (total, tagged)) in by_kind {
        coverage[kind] = json!({
            "resolvedGroups":total,"withGenres":tagged,"withoutGenres":total-tagged
        });
    }
    stats["grouping"] = json!({
        "byKind":coverage,
        "observations":events.len(),"resolvedGroups":resolved,"unresolvedObservations":unresolved,
        "multiSourceGroups":shared,"groupsWithTmdbId":eligible,"resultRows":groups.len(),
        "uniquePlayCountEstablished":false
    });
    groups
}

pub(super) fn summarize(items: &[Value]) -> Vec<Value> {
    let mut groups = BTreeMap::<(String, String), Group>::new();
    let mut unresolved = Group::default();
    let links = identity::Links::new(items);
    for item in items {
        let catalogue = &item["catalogue"];
        let plex = &item["plexMetadata"];
        let confirmed = catalogue["availability"] == "confirmed";
        let kind = match item["kind"].as_str() {
            Some("movie") if !confirmed || catalogue["mediaType"] != "series" => "movie",
            Some("episode") if !confirmed || catalogue["mediaType"] != "movie" => "series",
            None if confirmed && catalogue["mediaType"] == "movie" => "movie",
            None if confirmed && catalogue["mediaType"] == "series" => "series",
            _ => {
                unresolved.observe(item);
                continue;
            }
        };
        let arr_id = catalogue["id"].as_u64().filter(|_| confirmed);
        let plex_id = plex["id"].as_u64();
        let Some(key) = links.key(item, kind, arr_id, plex_id) else {
            unresolved.observe(item);
            continue;
        };
        let group = groups.entry((kind.to_owned(), key)).or_default();
        if confirmed || group.title.is_null() {
            group.title = if confirmed {
                catalogue["title"].clone()
            } else if plex["title"].is_string() {
                plex["title"].clone()
            } else if kind == "series" {
                item["seriesTitle"].clone()
            } else {
                item["title"].clone()
            };
        }
        if catalogue["tmdbId"].is_number() {
            group.tmdb_id = catalogue["tmdbId"].clone();
        } else if group.tmdb_id.is_null() {
            let field = if kind == "movie" {
                "tmdbId"
            } else {
                "seriesTmdbId"
            };
            group.tmdb_id = json!(external_id(item, "tmdb://", field));
        }
        if arr_id.is_some() {
            group.catalogue_id = json!(arr_id);
        }
        if plex_id.is_some() {
            group.plex_id = json!(plex_id);
        }
        group.kind = json!(kind);
        if item["source"] == "plex" {
            let history = item["historyGenres"].as_array();
            let metadata = item["plexMetadata"]["genres"].as_array();
            group.plex_genre_rows += usize::from(history.is_some() || metadata.is_some());
            for tag in history.into_iter().chain(metadata).flatten() {
                if let Some(name) = tag.as_str() {
                    group.plex_genres.insert(name.to_owned());
                }
            }
        }
        for name in catalogue["genres"].as_array().into_iter().flatten() {
            if let Some(name) = name.as_str() {
                let key = genre_key(name);
                if !key.is_empty() {
                    group.genres.entry(key).or_insert_with(|| name.to_owned());
                }
            }
        }
        let time = history_utc::event_time(item);
        if time > group.last_event {
            group.last_event = time;
        }
        group.observe(item);
        match item["completion"].as_str() {
            Some("completed") => group.completed += 1,
            Some("notMarkedComplete") => group.not_marked_complete += 1,
            _ => group.unknown += 1,
        }
        if let (Some(season), Some(episode)) = (
            item["seasonNumber"].as_u64(),
            item["episodeNumber"].as_u64(),
        ) {
            group.episodes.insert((season, episode));
            if item["completion"] == "completed" {
                group.completed_episodes.insert((season, episode));
            }
        }
    }
    let mut result: Vec<Value> = groups
        .into_values()
        .map(|group| {
            json!({
                "catalogueId":group.catalogue_id,"plexId":group.plex_id,"title":group.title,"kind":group.kind,"tmdbId":group.tmdb_id,
                "plexObservedGenres":group.plex_genres,"plexGenreRows":group.plex_genre_rows,
                "genres":group.genres.into_values().collect::<Vec<_>>(),"playEvents":group.plays,"lastEventUtc":group.last_event,
                "observationsBySource":group.sources,
                "filmCompletionObserved":(group.kind == "movie").then_some(group.completed > 0),
                "mixedCompletionMarkers":group.completed > 0 && group.not_marked_complete > 0,
                "completedEvents":group.completed,"unknownCompletionEvents":group.unknown,
                "notMarkedCompleteEvents":group.not_marked_complete,"uniquePlayCountEstablished":false,
                "observedEpisodes":group.episodes,
                "completedEpisodes":group.completed_episodes,
                "seriesCompletionEstablished":false
            })
        })
        .collect();
    result.sort_by(|a, b| b["lastEventUtc"].as_str().cmp(&a["lastEventUtc"].as_str()));
    if unresolved.plays > 0 {
        result.push(json!({
            "kind":"unresolved","playEvents":unresolved.plays,
            "observationsBySource":unresolved.sources,"uniquePlayCountEstablished":false
        }));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn film_completion_keeps_conflicting_observations_and_ignores_resume() {
        let items = [
            json!({"kind":"movie","tmdbId":1,"completion":"completed"}),
            json!({"kind":"movie","tmdbId":1,"completion":"notMarkedComplete"}),
            json!({"kind":"movie","tmdbId":2,"resume":{"state":"atEnd"}}),
        ];
        let groups = summarize(&items);
        let mixed = groups.iter().find(|row| row["playEvents"] == 2).unwrap();
        assert_eq!(mixed["filmCompletionObserved"], true);
        assert_eq!(mixed["mixedCompletionMarkers"], true);
        let other = groups.iter().find(|row| row["playEvents"] == 1).unwrap();
        assert_eq!(other["filmCompletionObserved"], false);
        assert_eq!(other["unknownCompletionEvents"], 1);
    }

    #[test]
    fn latest_event_orders_groups_without_counting_a_shared_episode_twice() {
        let items = [
            json!({"kind":"movie","tmdbId":1,"viewedAt":86400}),
            json!({"kind":"episode","seriesTvdbId":2,"seasonNumber":1,
                "episodeNumber":3,"viewedAt":100,"completion":"unknown"}),
            json!({"kind":"episode","seriesTvdbId":2,"seasonNumber":1,"episodeNumber":3,
                "endedUtc":"1970-01-03T11:00:00Z","completion":"completed"}),
        ];
        let result = summarize(&items);
        assert_eq!(result[0]["lastEventUtc"], "1970-01-03T11:00:00Z");
        assert_eq!(result[0]["observedEpisodes"], json!([[1, 3]]));
        assert_eq!(result[0]["completedEpisodes"], json!([[1, 3]]));
        assert_eq!(result[0]["playEvents"], 2);
        assert_eq!(result[0]["seriesCompletionEstablished"], false);
    }

    #[test]
    fn external_series_identity_groups_sources_without_arr() {
        let items = [
            json!({"kind":"episode","externalIds":["tvdb://42"],"plexMetadata":{"id":7,"title":"Example"}}),
            json!({"kind":"episode","seriesTvdbId":42,"seriesTitle":"Other title"}),
        ];
        let result = summarize(&items);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0]["playEvents"], 2);
        assert_eq!(result[0]["plexId"], 7);
    }

    #[test]
    fn plex_only_series_are_grouped_without_arr_ids() {
        let event = json!({"kind":"episode","plexMetadata":{"id":42,"title":"Example"},
            "catalogue":{"genres":["Crime","Documentary"]},"completion":"unknown"});
        let result = summarize(&[event.clone(), event]);
        assert_eq!(result[0]["plexId"], 42);
        assert!(result[0]["catalogueId"].is_null());
        assert_eq!(result[0]["playEvents"], 2);
    }

    #[test]
    fn groups_only_confirmed_identity_and_preserves_completion_uncertainty() {
        let catalogue = json!({"availability":"confirmed","id":1,"mediaType":"series"});
        let items = vec![
            json!({"catalogue":catalogue,"completion":"unknown","seasonNumber":1,"episodeNumber":2}),
            json!({"catalogue":catalogue,"completion":"completed","seasonNumber":1,"episodeNumber":2}),
            json!({"title":"Unresolved"}),
        ];
        let result = summarize(&items);
        assert_eq!(result[0]["playEvents"], 2);
        assert_eq!(result[0]["completedEvents"], 1);
        assert_eq!(result[0]["unknownCompletionEvents"], 1);
        assert_eq!(result[0]["observedEpisodes"], json!([[1, 2]]));
        assert_eq!(result[0]["completedEpisodes"], json!([[1, 2]]));
        assert_eq!(result[1]["kind"], "unresolved");
    }
}

#[cfg(test)]
#[test]
fn series_links_join_only_unambiguous_external_id_pairs() {
    let items = [
        json!({"kind":"episode","seriesTvdbId":44,"seriesTmdbId":123}),
        json!({"kind":"episode","seriesTvdbId":44}),
        json!({"kind":"episode","seriesTmdbId":123}),
    ];
    let groups = summarize(&items);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0]["playEvents"], 3);
    let mut conflicting = items.to_vec();
    conflicting.push(json!({"kind":"episode","seriesTvdbId":44,"seriesTmdbId":999}));
    let groups = summarize(&conflicting);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0]["kind"], "unresolved");
    assert_eq!(groups[0]["playEvents"], 4);
}

#[cfg(test)]
#[test]
fn confirmed_catalogue_and_external_only_movies_share_a_group() {
    let items = [
        json!({"kind":"movie","tmdbId":42,"source":"plex","historyGenres":["Isekaï"],
            "catalogue":{"availability":"confirmed","id":7,
            "tmdbId":42,"genres":["Crime","Documentaire"]},"completion":"completed"}),
        json!({"kind":"movie","externalIds":["tmdb://42"],"catalogue":{"genres":["Documentary","Drama"]},
            "completion":"notMarkedComplete"}),
    ];
    let groups = summarize(&items);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0]["plexObservedGenres"], json!(["Isekaï"]));
    assert_eq!(groups[0]["catalogueId"], 7);
    assert_eq!(groups[0]["playEvents"], 2);
    assert_eq!(groups[0]["notMarkedCompleteEvents"], 1);
    assert_eq!(groups[0]["genres"].as_array().unwrap().len(), 3);
}

#[cfg(test)]
#[test]
fn non_video_and_conflicting_kind_never_become_recommendation_seeds() {
    let items = [
        json!({"kind":"track","seriesTmdbId":123}),
        json!({"kind":"movie","catalogue":{"availability":"confirmed","mediaType":"series","tmdbId":44}}),
        json!({"kind":"episode","seriesTmdbId":123}),
    ];
    let result = summarize(&items);
    assert_eq!(result.len(), 2);
    assert_eq!(result[0]["tmdbId"], 123);
    assert_eq!(result[0]["playEvents"], 1);
    assert_eq!(result[1]["kind"], "unresolved");
    assert_eq!(result[1]["playEvents"], 2);
}
