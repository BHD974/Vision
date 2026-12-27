//! Read-only bounded ARR import history; independent of Gotify delivery preferences.
use super::*;
use crate::arr_client::{ArrClient, ReadErrors};
use serde::Deserialize;
use std::collections::BTreeSet;

#[path = "mcp_arr_history_date.rs"]
pub(super) mod dates;
#[path = "history_transfer.rs"]
mod transfer;
use dates::local_date;

const ERRORS: ReadErrors = ReadErrors {
    transport: "ARR history unavailable",
    status: "ARR history rejected",
    json: "ARR history invalid",
};
const PAGE_SIZE: usize = 100;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Source {
    Radarr,
    Sonarr,
    Lidarr,
}
impl Source {
    fn name(self) -> &'static str {
        match self {
            Self::Radarr => "radarr",
            Self::Sonarr => "sonarr",
            Self::Lidarr => "lidarr",
        }
    }
    fn path(self) -> &'static str {
        match self {
            Self::Lidarr => "/api/v1/history",
            _ => "/api/v3/history",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Args {
    source: Source,
    #[serde(default = "first_page")]
    page: u64,
    #[serde(default = "single_page")]
    pages: u64,
    movie_id: Option<u64>,
    series_id: Option<u64>,
    episode_id: Option<u64>,
    kind: Option<String>,
    transfer_ref: Option<String>,
    after: Option<String>,
    before: Option<String>,
    #[serde(default)]
    utc_offset_minutes: i32,
}
fn first_page() -> u64 {
    1
}
fn single_page() -> u64 {
    1
}

pub(super) fn parse(value: Value) -> Option<Args> {
    let args: Args = serde_json::from_value(value).ok()?;
    match (args.source, args.movie_id, args.series_id, args.episode_id) {
        (_, None, None, None) => {}
        (Source::Radarr, Some(movie), None, None) if movie > 0 => {}
        (Source::Sonarr, None, Some(series), Some(episode)) if series > 0 && episode > 0 => {}
        _ => return None,
    }
    transfer::validate(&args)?;
    let days_valid = [args.after.as_deref(), args.before.as_deref()]
        .into_iter()
        .flatten()
        .all(valid_day);
    let dates_ordered = args
        .after
        .as_ref()
        .zip(args.before.as_ref())
        .is_none_or(|(a, b)| a <= b);
    ((1..=200_000).contains(&args.page)
        && (1..=4).contains(&args.pages)
        && (-720..=840).contains(&args.utc_offset_minutes)
        && args
            .kind
            .as_deref()
            .is_none_or(|kind| matches!(kind, "new" | "upgrade" | "unknown"))
        && days_valid
        && dates_ordered)
        .then_some(args)
}
fn valid_day(value: &str) -> bool {
    let b = value.as_bytes();
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || !b
            .iter()
            .enumerate()
            .all(|(i, v)| i == 4 || i == 7 || v.is_ascii_digit())
    {
        return false;
    }
    let y = value[..4].parse::<u32>().ok();
    let m = value[5..7].parse::<u32>().ok();
    let d = value[8..10].parse::<u32>().ok();
    match (y, m, d) {
        (Some(y), Some(m @ 1..=12), Some(d)) if y > 0 => {
            let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
            let max = match m {
                2 if leap => 29,
                2 => 28,
                4 | 6 | 9 | 11 => 30,
                _ => 31,
            };
            (1..=max).contains(&d)
        }
        _ => false,
    }
}

#[path = "arr_history_page.rs"]
mod pagination;
use pagination::Page;
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    id: u64,
    date: Option<String>,
    event_type: Option<String>,
    movie_id: Option<u64>,
    series_id: Option<u64>,
    episode_id: Option<u64>,
    artist_id: Option<u64>,
    album_id: Option<u64>,
    download_id: Option<String>,
    movie: Option<Value>,
    series: Option<Value>,
    album: Option<Value>,
    data: Option<Value>,
}

fn event_import(source: Source, event: &Event) -> bool {
    if event.id == 0 {
        return false;
    }
    match source {
        Source::Radarr => {
            event.movie_id.is_some_and(|id| id > 0)
                && matches!(
                    event.event_type.as_deref(),
                    Some("movieFolderImported" | "downloadFolderImported")
                )
        }
        Source::Sonarr => {
            event.series_id.is_some_and(|id| id > 0)
                && event.episode_id.is_some_and(|id| id > 0)
                && event.event_type.as_deref() == Some("downloadFolderImported")
        }
        Source::Lidarr => {
            event.artist_id.is_some_and(|id| id > 0)
                && event.album_id.is_some_and(|id| id > 0)
                && event.event_type.as_deref() == Some("downloadImported")
        }
    }
}

// Conservative classification: an import is only called an upgrade if an
// immediately preceding entity deletion explicitly reports reason=Upgrade.
// Mere repetition of an import is not proof of an upgrade.
fn classify(source: Source, event: &Event, prior: &[Event], complete: bool) -> &'static str {
    let same = |other: &Event| match source {
        Source::Radarr => other.movie_id == event.movie_id,
        Source::Sonarr => {
            other.series_id == event.series_id && other.episode_id == event.episode_id
        }
        Source::Lidarr => other.artist_id == event.artist_id && other.album_id == event.album_id,
    };
    let deletion = match source {
        Source::Radarr => "movieFileDeleted",
        Source::Sonarr => "episodeFileDeleted",
        Source::Lidarr => "trackFileDeleted",
    };
    let latest = prior
        .iter()
        .filter(|row| row.id < event.id && same(row))
        .filter(|row| {
            row.event_type.as_deref() == Some(deletion)
                || matches!(
                    row.event_type.as_deref(),
                    Some(
                        "downloadFolderImported"
                            | "movieFolderImported"
                            | "downloadImported"
                            | "trackFileImported"
                    )
                )
        })
        .max_by_key(|row| row.id);
    let upgraded = latest.is_some_and(|row| {
        row.event_type.as_deref() == Some(deletion)
            && row
                .data
                .as_ref()
                .and_then(|d| d.get("reason").or_else(|| d.get("Reason")))
                .and_then(Value::as_str)
                == Some("Upgrade")
    });
    if upgraded {
        "upgrade"
    } else if latest.is_none() && complete {
        // First import observed in the complete scanned provider window.
        // Provider retention may still have pruned older events.
        "new"
    } else {
        "unknown"
    }
}

fn output(source: Source, event: &Event, kind: &str, offset: i32) -> Value {
    let title = match source {
        Source::Radarr => event.movie.as_ref(),
        Source::Sonarr => event.series.as_ref(),
        Source::Lidarr => event.album.as_ref(),
    }
    .and_then(|item| item.get("title"))
    .and_then(Value::as_str)
    .filter(|s| !s.trim().is_empty() && s.len() <= 180 && !s.chars().any(char::is_control));
    json!({"eventId":event.id,"source":source.name(),"kind":kind,
        "title":title,"dateUtc":event.date.as_deref().filter(|_| local_date(event.date.as_deref(), 0).is_some()),"localDate":local_date(event.date.as_deref(), offset),
        "movieId":event.movie_id.filter(|_| matches!(source, Source::Radarr)),
        "seriesId":event.series_id.filter(|_| matches!(source, Source::Sonarr)),
        "episodeId":event.episode_id.filter(|_| matches!(source, Source::Sonarr)),
        "artistId":event.artist_id.filter(|_| matches!(source, Source::Lidarr)),
        "albumId":event.album_id.filter(|_| matches!(source, Source::Lidarr))})
}

fn summarize(source: Source, rows: &[Event], args: &Args, complete: bool) -> (Vec<Value>, usize) {
    let mut newest_first = rows.to_vec();
    newest_first.sort_by_key(|row| std::cmp::Reverse(row.id));
    let mut items = Vec::new();
    let mut seen = BTreeSet::new();
    let mut prior = Vec::new();
    for row in newest_first.iter().rev() {
        if !event_import(source, row) {
            prior.push(row.clone());
            continue;
        }
        let download = row
            .download_id
            .as_deref()
            .filter(|id| !id.trim().is_empty() && id.len() <= 256);
        let group = match (source, download) {
            (Source::Lidarr, Some(id)) => (row.album_id.unwrap_or(0), Some(id), 0),
            _ => (0, None, row.id),
        };
        let kind = classify(source, row, &prior, complete);
        prior.push(row.clone());
        if args.movie_id.is_some() && args.movie_id != row.movie_id {
            continue;
        }
        if args.series_id.is_some()
            && (args.series_id != row.series_id || args.episode_id != row.episode_id)
        {
            continue;
        }
        if args.kind.as_deref().is_some_and(|wanted| wanted != kind) {
            continue;
        }
        let date = local_date(row.date.as_deref(), args.utc_offset_minutes);
        if args
            .after
            .as_ref()
            .is_some_and(|after| date.as_ref().is_none_or(|d| d < after))
            || args
                .before
                .as_ref()
                .is_some_and(|before| date.as_ref().is_none_or(|d| d > before))
        {
            continue;
        }
        if seen.insert(group) {
            items.push(output(source, row, kind, args.utc_offset_minutes));
        }
    }
    items.sort_by_key(|v| std::cmp::Reverse(v["eventId"].as_u64().unwrap_or(0)));
    let count = items.len();
    (items, count)
}

pub(super) async fn read_history(c: Shared, args: Args) -> Value {
    let name = args.source.name();
    let settings = match args.source {
        Source::Radarr => c.settings.read().await.clone(),
        Source::Sonarr => c.sonarr.read().await.clone(),
        Source::Lidarr => c.lidarr.read().await.clone(),
    };
    let Some(settings) = settings else {
        return json!({"source":name,"readOnly":true,"configured":false,
            "availability":"unavailable","items":[]});
    };
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(12);
    let result = tokio::time::timeout_at(deadline, async {
        let client = ArrClient::new(&settings, c.network_policy).await.ok()?;
        let mut rows = Vec::new();
        let mut last_id = None;
        let mut pages = 0;
        let mut next = Some(args.page);
        let mut total = None;
        let mut complete = false;
        for n in args.page..args.page.saturating_add(args.pages).min(200_001) {
            let page: Page = client
                .get_json_with_text_query(
                    args.source.path(),
                    &[
                        ("page", n.to_string().as_str()),
                        ("pageSize", "100"),
                        ("sortKey", "id"),
                        ("sortDirection", "descending"),
                        (
                            match args.source {
                                Source::Radarr => "includeMovie",
                                Source::Sonarr => "includeSeries",
                                Source::Lidarr => "includeAlbum",
                            },
                            "true",
                        ),
                    ],
                    ERRORS,
                )
                .await
                .ok()?;
            let short = page.end(n, &mut total)?;
            for row in page.records {
                if row.id == 0 || last_id.is_some_and(|id| row.id >= id) {
                    return None;
                }
                last_id = Some(row.id);
                rows.push(row);
            }
            pages += 1;
            next = (!short && n < 200_000).then_some(n + 1);
            if short {
                complete = total.is_some();
                break;
            }
        }
        let (mut items, _) = summarize(args.source, &rows, &args, complete);
        let events: std::collections::HashMap<_, _> = rows.iter().map(|e| (e.id, e)).collect();
        for item in &mut items {
            let Some(event) = item["eventId"].as_u64().and_then(|id| events.get(&id)) else {
                continue;
            };
            let Some(id) = event.download_id.as_deref() else {
                continue;
            };
            let (movie, episode) = match args.source {
                Source::Radarr => (event.movie_id, None),
                Source::Sonarr => (None, event.series_id.zip(event.episode_id)),
                Source::Lidarr => continue,
            };
            let key = crate::manual_grab::transfer_ref(&settings.url, id, movie, episode);
            item["transferRef"] = json!(key);
        }
        if let Some(key) = args.transfer_ref.as_deref() {
            items.retain(|row| row["transferRef"].as_str() == Some(key));
        }
        let matched = items.len();
        Some(json!({"source":name,"readOnly":true,"configured":true,
            "availability":"partial","items":items,"pagesRead":pages,"nextPage":next,
            "matchedEventsInScannedPages":matched,"filterScope":"scannedSourcePages",
            "localUtcOffsetMinutes":args.utc_offset_minutes,
            "completeHistoryEstablished":false,"unknownMeansUnclassified":true,
            "providerWindowReachedEnd":complete,"newMeansFirstObservedWithinRetainedHistory":true,
            "absenceProvesNoImport":false,"classificationScope":"scannedPagesOnly",
            "totalSourceEvents":Value::Null}))
    })
    .await
    .ok()
    .flatten();
    result.unwrap_or_else(|| {
        json!({"source":name,"readOnly":true,"configured":true,
        "availability":"unavailable","items":[],"nextPage":args.page,
        "completeHistoryEstablished":false,"absenceProvesNoImport":false})
    })
}

#[cfg(test)]
#[path = "mcp_arr_history_tests.rs"]
mod tests;
