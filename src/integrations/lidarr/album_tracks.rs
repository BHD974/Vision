//! Album-scoped Lidarr file evidence, independent of external discography claims.
use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Args {
    artist_id: i32,
    album_id: i32,
    #[serde(default)]
    offset: usize,
    files: Option<Files>,
}

fn parse(input: Value) -> Option<Args> {
    let args: Args = serde_json::from_value(input).ok()?;
    (args.artist_id > 0 && args.album_id > 0 && args.offset <= 100_000).then_some(args)
}

fn album_assessment(row: &Value) -> &'static str {
    let count = row["statistics"]["trackFileCount"].as_u64();
    let total = row["statistics"]["totalTrackCount"].as_u64();
    match coverage(count, total) {
        Coverage::NoFiles => "noFilesReported",
        Coverage::BelowTotal => "belowReportedTrackTotal",
        Coverage::EqualTotal => "equalReportedCounts",
        Coverage::AboveTotal => "aboveReportedTrackTotal",
        Coverage::Unknown => "unknown",
    }
}

pub(super) fn album_diagnosis(row: &Value) -> Value {
    json!({"assessment":album_assessment(row),"albumMonitored":row["monitored"].as_bool(),
        "individualMissingTracksEstablished":false,"downloadFailureEstablished":false})
}

pub(super) fn album_summary<'a>(rows: impl Iterator<Item = &'a Value>) -> Value {
    let mut counts = std::collections::BTreeMap::new();
    for label in [
        "noFilesReported",
        "belowReportedTrackTotal",
        "equalReportedCounts",
        "aboveReportedTrackTotal",
        "unknown",
    ] {
        counts.insert(label, 0);
    }
    let mut monitored = 0;
    let mut unmonitored = 0;
    let mut unknown = 0;
    for row in rows {
        *counts.entry(album_assessment(row)).or_default() += 1;
        match row["monitored"].as_bool() {
            Some(true) => monitored += 1,
            Some(false) => unmonitored += 1,
            None => unknown += 1,
        }
    }
    json!({"scope":"allFilteredLocalAlbums","assessments":counts,
        "albumMonitoring":{"monitored":monitored,"unmonitored":unmonitored,"unknown":unknown}})
}

fn track_state(row: &Value) -> (Files, bool) {
    let flag = row["hasFile"].as_bool();
    let association = row["trackFileId"].as_u64().map(|id| id > 0);
    if flag.zip(association).is_some_and(|(a, b)| a != b) {
        return (Files::Unknown, true);
    }
    match flag.or(association) {
        Some(true) => (Files::Present, false),
        Some(false) => (Files::Absent, false),
        None => (Files::Unknown, false),
    }
}

fn project(args: &Args, artist: &Value, album: &Value, rows: &[Value]) -> Option<Value> {
    if artist["id"].as_i64() != Some(i64::from(args.artist_id))
        || album["id"].as_i64() != Some(i64::from(args.album_id))
        || album["artistId"].as_i64() != Some(i64::from(args.artist_id))
        || rows.len() > 10_000
    {
        return None;
    }
    let duplicates = duplicate_ids(rows);
    let mut tracks = Vec::new();
    let mut present = 0;
    let mut absent = 0;
    let mut unknown = 0;
    let mut conflicting = 0;
    let mut skipped = 0;
    for row in rows {
        let Some(id) = row["id"].as_u64().filter(|id| *id > 0) else {
            skipped += 1;
            continue;
        };
        if row["albumId"].as_i64() != Some(i64::from(args.album_id))
            || row
                .get("artistId")
                .is_some_and(|id| id.as_i64() != Some(i64::from(args.artist_id)))
            || duplicates.contains(&id)
        {
            skipped += 1;
            continue;
        }
        let (state, conflict) = track_state(row);
        match state {
            Files::Present => present += 1,
            Files::Absent => absent += 1,
            Files::Unknown => unknown += 1,
        }
        conflicting += usize::from(conflict);
        if args.files.is_none_or(|filter| filter == state) {
            tracks.push((id, row, state, conflict));
        }
    }
    tracks.sort_unstable_by_key(|(id, ..)| *id);
    let total = tracks.len();
    let matches: Vec<_> = tracks
        .into_iter()
        .skip(args.offset)
        .take(LIMIT)
        .map(|(id, row, state, conflict)| {
            json!({"id":id,"title":row["title"].as_str(),"trackNumber":row["trackNumber"].as_str(),
                "absoluteTrackNumber":row["absoluteTrackNumber"].as_u64(),"mediumNumber":row["mediumNumber"].as_u64(),
                "files":state,"fileMetadataConflict":conflict,"foreignTrackId":row["foreignTrackId"].as_str().and_then(normalized_id)})
        })
        .collect();
    let next = args.offset.saturating_add(matches.len());
    Some(
        json!({"source":"lidarr","scope":"localAlbumTracks","artistId":args.artist_id,"albumId":args.album_id,
            "availability":if skipped == 0 && conflicting == 0 {"confirmed"} else {"partial"},"albumTitle":album["title"].as_str(),
            "artistMonitored":artist["monitored"].as_bool(),"albumMonitored":album["monitored"].as_bool(),
            "trackEvidence":{"present":present,"absent":absent,"unknown":unknown,"conflicting":conflicting,
                "skipped":skipped,"duplicateTrackIds":duplicates.len(),"scope":"allReturnedLocalAlbumTracks"},
            "matches":matches,"matchingTracks":total,"offset":args.offset,
            "nextOffset":(next < total).then_some(next),"readOnly":true,"executionAllowed":false,
            "downloadFailureEstablished":false,"filesystemVerified":false,"albumCompletionEstablished":false}),
    )
}

async fn fetch(c: &Shared, args: &Args) -> Option<Value> {
    let settings = c.lidarr.read().await.clone()?;
    let client = ArrClient::new(&settings, c.network_policy).await.ok()?;
    let artist_path = format!("/api/v1/artist/{}", args.artist_id);
    let album_path = format!("/api/v1/album/{}", args.album_id);
    let (artist, album): (Value, Value) = tokio::try_join!(
        client.get_json(&artist_path, ERRORS),
        client.get_json(&album_path, ERRORS),
    )
    .ok()?;
    if artist["id"] != args.artist_id
        || album["id"] != args.album_id
        || album["artistId"] != args.artist_id
    {
        return None;
    }
    let tracks: Vec<Value> = client
        .get_json_with_query(
            "/api/v1/track",
            &[("albumId", args.album_id as u64)],
            ERRORS,
        )
        .await
        .ok()?;
    let unchanged =
        c.lidarr.read().await.as_ref().is_some_and(|current| {
            current.url == settings.url && current.api_key == settings.api_key
        });
    if !unchanged {
        return None;
    }
    project(args, &artist, &album, &tracks)
}

pub(super) async fn read(c: Shared, input: Value) -> Option<Value> {
    let args = parse(input)?;
    let result = tokio::time::timeout(Duration::from_secs(12), fetch(&c, &args)).await;
    Some(result.ok().flatten().unwrap_or_else(|| {
        json!({"availability":"unavailable","scope":"localAlbumTracks","readOnly":true,
            "executionAllowed":false,"albumCompletionEstablished":false})
    }))
}

#[cfg(test)]
#[path = "album_tracks_tests.rs"]
mod tests;
