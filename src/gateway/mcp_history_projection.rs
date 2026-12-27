use super::*;
use sha2::{Digest, Sha256};

// Only a bounded provider event key is fingerprinted; raw values never enter the index.
fn plex_event_ref(row: &Value) -> Option<String> {
    let key = row["historyId"].as_str()?;
    if key.is_empty() || key.len() > 256 || key.chars().any(char::is_control) {
        return None;
    }
    Some(crate::security::crypto::lower_hex(&Sha256::digest(
        key.as_bytes(),
    )))
}

pub(super) fn remove_private_event_refs(items: &mut [Value]) {
    for item in items {
        if let Some(fields) = item.as_object_mut() {
            fields.remove("privateEventRef");
        }
    }
}

// A resume marker is not a measurement of how much of a title was watched.
fn quven_resume(row: &Value) -> Value {
    let position = row["positionSeconds"].as_u64();
    let duration = row["durationSeconds"].as_u64().filter(|n| *n > 0);
    let state = match (position, duration) {
        (Some(p), Some(d)) if p > d => "inconsistent",
        (Some(0), _) => "atStart",
        (Some(p), Some(d)) if p == d => "atEnd",
        (Some(_), Some(_)) => "partialPosition",
        (Some(_), None) => "positionOnly",
        (None, _) => "unknown",
    };
    json!({
        "positionSeconds":position,"durationSeconds":duration,
        "state":state,"evidence":"providerResumePosition","watchedDurationEstablished":false
    })
}

pub(super) fn project(source: Source, page: &Value, offset: u64) -> Value {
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
                let mut event = json!({"kind":kind,"title":row["title"],"seriesTitle":row["series"],
                    "viewedAt":row["viewedAt"],"completion":"unknown",
                    "mediaId":row["mediaId"],"parentLookupId":row["seriesId"],
                    "seasonNumber":row["seasonNumber"],"episodeNumber":row["episodeNumber"],
                    "externalIds":if kind == "movie" { row["externalIds"].clone() } else { Value::Null }});
                if row["genres"].is_array() {
                    event["historyGenres"] = row["genres"].clone();
                }
                if let Some(key) = plex_event_ref(row) {
                    event["privateEventRef"] = json!(key);
                }
                Some(event)
            }
            Source::Jellyfin => Some(row.clone()),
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
                    "endedUtc":row["endedUtc"],"completion":completion,"resume":quven_resume(row)}))
            }
        })
        .collect();
    let (name, total, next) = match source {
        Source::Jellyfin => (
            "jellyfin",
            page["totalCount"].clone(),
            page["nextOffset"].as_u64(),
        ),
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
            Source::Plex | Source::Jellyfin => Value::Null,
            Source::Quven => json!({"oldestStartedUtc":page["coverage"]["oldestStartedUtc"],
                "newestStartedUtc":page["coverage"]["newestStartedUtc"],
                "recordedSinceUtc":page["coverage"]["recordedSinceUtc"],
                "importedCount":page["coverage"]["importedCount"],
                "recordedCount":page["coverage"]["recordedCount"]}),
        },
        "serverWide":true,"personalHistoryEstablished":false,"completeHistoryEstablished":false,
        "historySourceIdentity":match source {
            Source::Plex => "event",
            Source::Quven => "recentProfileObservation",
            Source::Jellyfin => "userPlaybackSnapshot",
        },"identityMatchAcrossSources":false})
}

/// Checks the raw page before filtering other accounts out of the result.
pub(super) fn valid_plex_page(page: &Value, offset: u64) -> bool {
    let Some(rows) = page["items"].as_array() else {
        return false;
    };
    if rows.len() > 50 {
        return false;
    }
    let end = offset + rows.len() as u64;
    if !rows.is_empty() && page["total"].as_u64().is_some_and(|total| end > total) {
        return false;
    }
    let more = page["total"].as_u64().is_some_and(|total| total > end);
    if page["nextOffset"].is_null() {
        return !more;
    }
    rows.len() == 50
        && page["nextOffset"].as_u64() == Some(end)
        && page["total"].as_u64().is_none_or(|total| total > end)
}
