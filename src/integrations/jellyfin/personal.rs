//! User-scoped playback snapshots, not a chronological event log.
use super::*;

pub(crate) async fn personal_playback(
    c: &Shared,
    settings: &RadarrSettings,
    user: &str,
    offset: u64,
) -> Result<Value, ApiError> {
    if !valid_item_id(user) || offset > 10_000_000 {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Invalid personal playback query",
        ));
    }
    let path = format!("/Items?UserId={user}&Recursive=true&IncludeItemTypes=Movie,Episode&Fields=ProviderIds,Genres&EnableUserData=true&Limit=50&StartIndex={offset}");
    let page = read(settings, &path, c.network_policy).await?;
    let rows = page["Items"]
        .as_array()
        .filter(|rows| rows.len() <= 50)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Invalid Jellyfin playback page"))?;
    let total = page["TotalRecordCount"]
        .as_u64()
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Invalid Jellyfin playback total"))?;
    let next = next_offset(offset, rows.len(), total)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Incomplete Jellyfin playback page"))?;
    let items: Vec<_> = rows.iter().filter_map(project).collect();
    Ok(json!({"items":items,"totalCount":total,
        "nextOffset":next,
        "historySourceIdentity":"userPlaybackSnapshot"}))
}

fn next_offset(offset: u64, count: usize, total: u64) -> Option<Option<u64>> {
    let end = offset.checked_add(count as u64)?;
    if count > 50 || (count > 0 && end > total) || (end < total && count != 50) {
        return None;
    }
    Some((end < total).then_some(end))
}

fn project(row: &Value) -> Option<Value> {
    let data = row["UserData"].as_object()?;
    let played = data.get("Played").and_then(Value::as_bool);
    let count = data.get("PlayCount").and_then(Value::as_u64).unwrap_or(0);
    let position = data
        .get("PlaybackPositionTicks")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if played != Some(true) && count == 0 && position == 0 {
        return None;
    }
    let kind = match row["Type"].as_str()? {
        "Movie" => "movie",
        "Episode" => "episode",
        _ => return None,
    };
    let completion = match played {
        Some(true) => "completed",
        Some(false) => "notMarkedComplete",
        None => "unknown",
    };
    let genre_status = if row["Genres"].as_array().is_some_and(Vec::is_empty) {
        "explicitlyEmpty"
    } else if row["Genres"].as_array().is_some_and(|genres| {
        genres
            .iter()
            .filter_map(Value::as_str)
            .any(|name| !name.trim().is_empty())
    }) {
        "available"
    } else {
        "unknown"
    };
    Some(
        json!({"kind":kind,"title":row["Name"].as_str()?.chars().take(256).collect::<String>(),
        "seriesTitle":row["SeriesName"],"seasonNumber":row["ParentIndex"],"episodeNumber":row["IndexNumber"],
        "endedUtc":data.get("LastPlayedDate"),"completion":completion,
        "tmdbId":row["ProviderIds"]["Tmdb"].as_str().and_then(|id|id.parse::<u64>().ok()),
        "catalogue":{"genres":row["Genres"],"genreEvidence":"jellyfinMetadata","genreStatus":genre_status},
        "source":"jellyfin","evidenceType":"userPlaybackSnapshot"}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_pages_and_unknown_completion_remain_explicit() {
        assert_eq!(next_offset(50, 1, 52), None);
        assert_eq!(next_offset(50, 50, 101), Some(Some(100)));
        assert_eq!(next_offset(50, 1, 51), Some(None));
        let item = project(&json!({
            "Type":"Movie","Name":"Example","Genres":[],"UserData":{"PlayCount":1}
        }))
        .unwrap();
        assert_eq!(item["completion"], "unknown");
        assert_eq!(item["catalogue"]["genreStatus"], "explicitlyEmpty");
    }

    #[test]
    fn only_observed_playback_is_projected() {
        assert!(
            project(&json!({"Type":"Movie","Name":"Example","UserData":{"Played":false}}))
                .is_none()
        );
        let item =
            project(&json!({"Type":"Movie","Name":"Example","UserData":{"Played":true}})).unwrap();
        assert_eq!(item["completion"], "completed");
        assert_eq!(item["evidenceType"], "userPlaybackSnapshot");
    }
}
