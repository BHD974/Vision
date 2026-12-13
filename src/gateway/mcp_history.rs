//! Bounded playback history with explicit source and completion uncertainty.
use super::*;
use serde::Deserialize;

#[path = "mcp_history_catalogue.rs"]
mod catalogue;
#[path = "mcp_history_utc.rs"]
pub(super) mod history_utc;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Source {
    Plex,
    Quven,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Args {
    source: Source,
    #[serde(default)]
    page: u64,
    query: Option<String>,
    kind: Option<String>,
    #[serde(default = "default_pages")]
    pages: u64,
    after: Option<String>,
    before: Option<String>,
    genre: Option<String>,
    #[serde(default)]
    enrich: bool,
}

fn default_pages() -> u64 {
    1
}

pub(super) fn parse(value: Value) -> Option<Args> {
    let args: Args = serde_json::from_value(value).ok()?;
    let valid_query = args.query.as_ref().is_none_or(|query| {
        !query.trim().is_empty() && query.len() <= 180 && !query.chars().any(char::is_control)
    });
    let valid_genre = args.genre.as_ref().is_none_or(|value| {
        !value.trim().is_empty() && value.len() <= 80 && !value.chars().any(char::is_control)
    });
    let valid_kind = args
        .kind
        .as_deref()
        .is_none_or(|kind| matches!(kind, "movie" | "episode"));
    let dates_valid = [args.after.as_deref(), args.before.as_deref()]
        .into_iter()
        .flatten()
        .all(valid_day);
    let range_valid = match (&args.after, &args.before) {
        (Some(start), Some(end)) => start <= end,
        _ => true,
    };
    (args.page <= 200_000
        && (1..=4).contains(&args.pages)
        && valid_query
        && valid_kind
        && valid_genre
        && dates_valid
        && range_valid)
        .then_some(args)
}

fn valid_day(value: &str) -> bool {
    let bytes = value.as_bytes();
    let (year, month, day) = (
        value.get(..4).and_then(|v| v.parse::<u32>().ok()),
        value.get(5..7).and_then(|v| v.parse::<u32>().ok()),
        value.get(8..10).and_then(|v| v.parse::<u32>().ok()),
    );
    let calendar_valid = match (year, month, day) {
        (Some(y), Some(m @ 1..=12), Some(d)) => {
            let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
            let max_day = match m {
                2 if leap => 29,
                2 => 28,
                4 | 6 | 9 | 11 => 30,
                _ => 31,
            };
            y >= 1 && (1..=max_day).contains(&d)
        }
        _ => false,
    };
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, ch)| index == 4 || index == 7 || ch.is_ascii_digit())
        && calendar_valid
}

fn project(source: Source, page: &Value, offset: u64) -> Value {
    let Some(rows) = page["items"].as_array() else {
        return json!({"availability":"unavailable","items":[]});
    };
    let items: Vec<Value> = rows
        .iter()
        .take(50)
        .filter_map(|row| match source {
            Source::Plex => {
                let kind = row["type"].as_str()?;
                if !matches!(kind, "movie" | "episode") {
                    return None;
                }
                Some(
                    json!({"kind":kind,"title":row["title"],"seriesTitle":row["series"],
                    "viewedAt":row["viewedAt"],"completion":"unknown",
                    "mediaId":row["mediaId"],"parentLookupId":row["posterId"],
                    "externalIds":row["externalIds"]}),
                )
            }
            Source::Quven => {
                let kind = row["kind"].as_str()?.to_ascii_lowercase();
                if !matches!(kind.as_str(), "movie" | "episode") {
                    return None;
                }
                let completion = match row["watchedToEnd"].as_bool() {
                    Some(true) => "completed",
                    Some(false) => "notMarkedComplete",
                    None => "unknown",
                };
                Some(json!({"kind":kind,"title":row["title"],
                    "seriesTitle":row["series"]["title"],"tmdbId":row["tmdbId"],
                    "tvdbId":row["tvdbId"],"seriesTmdbId":row["series"]["tmdbId"],
                    "seriesTvdbId":row["series"]["tvdbId"],
                    "seasonNumber":row["seasonNumber"],"episodeNumber":row["episodeNumber"],
                    "endedUtc":row["endedUtc"],"completion":completion}))
            }
        })
        .collect();
    let (name, total, next) = match source {
        Source::Plex => ("plex", page["total"].clone(), page["nextOffset"].as_u64()),
        Source::Quven => (
            "quven",
            page["totalCount"].clone(),
            page["totalCount"]
                .as_u64()
                .filter(|total| offset + 50 < *total && rows.len() == 50)
                .map(|_| offset + 50),
        ),
    };
    json!({"availability":"partial","source":name,"items":items,"offset":offset,
        "totalSourceEvents":total,"nextPage":next.map(|n| n / 50),
        "coverage":match source {
            Source::Plex => Value::Null,
            Source::Quven => json!({"oldestStartedUtc":page["coverage"]["oldestStartedUtc"],
                "newestStartedUtc":page["coverage"]["newestStartedUtc"],
                "recordedSinceUtc":page["coverage"]["recordedSinceUtc"],
                "importedCount":page["coverage"]["importedCount"],
                "recordedCount":page["coverage"]["recordedCount"]}),
        },
        "serverWide":true,"personalHistoryEstablished":false,"completeHistoryEstablished":false,
        "historySourceIdentity":"event","identityMatchAcrossSources":false})
}

fn history_match(item: &Value, args: &Args) -> bool {
    let kind_matches = args.kind.as_deref().is_none_or(|kind| item["kind"] == kind);
    let title_matches = args.query.as_ref().is_none_or(|query| {
        let needle = query.trim().to_lowercase();
        ["title", "seriesTitle"].iter().any(|field| {
            item[*field]
                .as_str()
                .is_some_and(|title| title.to_lowercase().contains(&needle))
        })
    });
    let genre_matches = args.genre.as_ref().is_none_or(|genre| {
        item["catalogue"]["genres"]
            .as_array()
            .is_some_and(|genres| {
                genres.iter().any(|name| {
                    name.as_str()
                        .is_some_and(|name| name.eq_ignore_ascii_case(genre.trim()))
                })
            })
    });
    let timestamp = item["viewedAt"]
        .as_str()
        .or_else(|| item["endedUtc"].as_str());
    let plex_day = history_utc::unix_day(item["viewedAt"].as_u64());
    let timestamp = timestamp.or(plex_day.as_deref());
    let after_matches = args.after.as_ref().is_none_or(|after| {
        timestamp.is_some_and(|stamp| stamp.get(..10).is_some_and(|day| day >= after.as_str()))
    });
    let before_matches = args.before.as_ref().is_none_or(|before| {
        timestamp.is_some_and(|stamp| stamp.get(..10).is_some_and(|day| day <= before.as_str()))
    });
    kind_matches && title_matches && genre_matches && after_matches && before_matches
}

#[cfg(test)]
fn filter_page(result: &mut Value, args: &Args) {
    if let Some(items) = result["items"].as_array_mut() {
        items.retain(|item| history_match(item, args));
    }
    result["filterScope"] = json!("sourcePage");
    result["absenceProvesUnwatched"] = json!(false);
}

async fn fetch_page(c: &Shared, source: Source, offset: u64) -> Option<Value> {
    match source {
        Source::Plex => crate::plex::playback_history(State(c.clone()), Path(offset))
            .await
            .ok()
            .map(|Json(value)| value),
        Source::Quven => crate::quven::history(State(c.clone()), Path(offset))
            .await
            .ok()
            .and_then(|Json(value)| serde_json::to_value(value).ok()),
    }
}

pub(super) async fn read_history(c: Shared, args: Args) -> Value {
    let mut items = Vec::new();
    let mut next = Some(args.page);
    let mut pages_read = 0;
    let mut last = json!({"availability":"unavailable","items":[]});
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(12);
    let mut interrupted = false;
    for _ in 0..args.pages {
        let Some(page_number) = next else {
            break;
        };
        let offset = page_number * 50;
        let response = tokio::time::timeout_at(deadline, fetch_page(&c, args.source, offset))
            .await
            .ok()
            .flatten();
        let Some(page) = response else {
            interrupted = true;
            break;
        };
        let mut result = project(args.source, &page, offset);
        if result["availability"] == "unavailable" {
            interrupted = true;
            break;
        }
        if let Some(rows) = result["items"].as_array_mut() {
            items.append(rows);
        }
        next = result["nextPage"].as_u64().filter(|n| *n > page_number);
        pages_read += 1;
        last = result;
    }
    let requested = args.enrich || args.genre.is_some();
    let (movies, series) = if requested {
        catalogue::enrich(&c, &mut items, deadline).await
    } else {
        (false, false)
    };
    items.retain(|item| history_match(item, &args));
    last["items"] = json!(items);
    last["offset"] = json!(args.page * 50);
    last["nextPage"] = json!(next);
    last["pagesRead"] = json!(pages_read);
    last["interrupted"] = json!(interrupted);
    last["filterScope"] = json!("scannedSourcePages");
    last["dateFilterSemantics"] = json!("UTC-calendar-date");
    last["matchedEventsInScannedPages"] = json!(last["items"].as_array().map_or(0, Vec::len));
    last["absenceProvesUnwatched"] = json!(false);
    last["resultsMayRepeatAcrossSources"] = json!(true);
    last["catalogueEnrichment"] = json!(if args.enrich || args.genre.is_some() {
        "exactExternalIdOnly"
    } else {
        "notRequested"
    });
    last["genreFilterRequiresCatalogue"] = json!(args.genre.is_some());
    last["catalogueSourcesAvailable"] = json!({
        "radarr":movies,"sonarr":series
    });
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_date_range_handles_quven_and_empty_timestamps() {
        let args = parse(json!({
            "source":"quven",
            "after":"2026-12-01",
            "before":"2026-12-10",
            "kind":"movie",
            "query":"Alien"
        }))
        .unwrap();
        let page = json!({"items":[
            {"kind":"Movie","title":"Alien","endedUtc":"2026-12-01T10:00:00Z"},
            {"kind":"Movie","title":"Alien","endedUtc":"2026-12-11T10:00:00Z"},
            {"kind":"Movie","title":"Alien"},
            {"kind":"Episode","title":"Alien","endedUtc":"2026-12-04T10:00:00Z"}
        ]});
        let mut result = project(Source::Quven, &page, 0);
        filter_page(&mut result, &args);
        assert_eq!(result["items"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn genre_filter_never_guesses_from_history_title() {
        let args = parse(json!({"source":"quven","genre":"Documentary"})).unwrap();
        let page = json!({"items":[
            {"kind":"Movie","title":"Crime Documentary","tmdbId":123}
        ]});
        let mut result = project(Source::Quven, &page, 0);
        filter_page(&mut result, &args);
        assert!(result["items"].as_array().unwrap().is_empty());
    }

    #[test]
    fn history_excludes_viewers_and_does_not_invent_completion() {
        let page = json!({"items":[{"type":"episode","title":"Crime","user":"private",
            "accountId":123,"series":"Documentary"},{"type":"track","title":"Music"}]});
        let result = project(Source::Plex, &page, 0);
        assert_eq!(result["items"].as_array().unwrap().len(), 1);
        assert_eq!(result["items"][0]["completion"], "unknown");
        assert!(!result.to_string().contains("private"));
        assert_eq!(result["personalHistoryEstablished"], false);
    }

    #[test]
    fn quven_preserves_explicit_completion_and_parent_identity() {
        let page = json!({"items":[{"kind":"Episode","title":"Episode","watchedToEnd":true,
            "series":{"title":"Crime","tvdbId":123},"viewer":{"name":"private"}}]});
        let result = project(Source::Quven, &page, 0);
        assert_eq!(result["items"][0]["completion"], "completed");
        assert_eq!(result["items"][0]["seriesTvdbId"], 123);
        assert!(!result.to_string().contains("private"));
    }

    #[test]
    fn filtered_empty_page_preserves_next_page() {
        let args = parse(json!({"source":"plex","query":"Crime","kind":"episode"})).unwrap();
        let mut result = project(
            Source::Plex,
            &json!({"items":[{"type":"movie","title":"Other"}],"nextOffset":50}),
            0,
        );
        filter_page(&mut result, &args);
        assert_eq!(result["items"], json!([]));
        assert_eq!(result["nextPage"], 1);
        assert_eq!(result["absenceProvesUnwatched"], false);
    }

    #[test]
    fn plex_unix_timestamp_date_filter_is_utc_based() {
        let args = parse(json!({"source":"plex","after":"1970-01-02",
            "before":"1970-01-02"}))
        .unwrap();
        let data = json!({"items":[
            {"type":"movie","title":"Before","viewedAt":86_399},
            {"type":"movie","title":"Match","viewedAt":86_400},
            {"type":"movie","title":"After","viewedAt":172_800},
            {"type":"movie","title":"Unknown"}
        ]});
        let mut result = project(Source::Plex, &data, 0);
        filter_page(&mut result, &args);
        assert_eq!(result["items"].as_array().unwrap().len(), 1);
        assert_eq!(result["items"][0]["title"], "Match");
    }

    #[test]
    fn history_date_filter_rejects_unknown_timestamps() {
        let args = parse(json!({"source":"plex","after":"2026-12-01"})).unwrap();
        let page = json!({"items":[
            {"type":"movie","title":"Old","viewedAt":"2026-11-30T23:59:00Z"},
            {"type":"movie","title":"New","viewedAt":"2026-12-01T10:00:00Z"},
            {"type":"movie","title":"Unknown"}
        ]});
        let mut result = project(Source::Plex, &page, 0);
        filter_page(&mut result, &args);
        assert_eq!(result["items"].as_array().unwrap().len(), 1);
        assert_eq!(result["items"][0]["title"], "New");
    }

    #[test]
    fn rejects_unknown_sources_and_excessive_pages() {
        assert!(parse(json!({"source":"plex","page":200001})).is_none());
        assert!(parse(json!({"source":"other"})).is_none());
        assert!(parse(json!({"source":"quven"})).is_some());
        assert!(parse(json!({"source":"quven","pages":5})).is_none());
        assert!(parse(json!({"source":"quven","pages":4})).is_some());
        assert!(parse(json!({"source":"quven","genre":" " })).is_none());
        assert!(
            parse(json!({"source":"plex","after":"2026-12-15","before":"2026-12-01"})).is_none()
        );
        assert!(parse(json!({"source":"plex","after":"2026-13-01"})).is_none());
        assert!(parse(json!({"source":"plex","after":"2026-02-29"})).is_none());
        assert!(parse(json!({"source":"plex","after":"2024-02-29"})).is_some());
        assert!(parse(json!({"source":"plex","before":"2026-04-31"})).is_none());
    }
}
