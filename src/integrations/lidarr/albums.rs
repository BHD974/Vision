//! Paginated, read-only album evidence from the configured Lidarr library.
use super::*;

#[path = "discography.rs"]
pub(crate) mod discography;
#[path = "album_tracks.rs"]
mod tracks;

pub(crate) fn schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["artistId"],
        "properties":{"artistId":{"type":"integer","minimum":1,"maximum":2147483647},
            "albumId":{"type":"integer","minimum":1,"maximum":2147483647,"description":"Optional exact local album ID for track-level evidence; omit query and coverage in track mode"},
            "query":{"type":"string","minLength":1,"maxLength":180},
            "offset":{"type":"integer","minimum":0,"maximum":100000},
            "coverage":{"type":"string","enum":["noFiles","belowTotal","equalTotal","aboveTotal","unknown"]},
            "files":{"type":"string","enum":["present","absent","unknown"]}}})
}

const LIMIT: usize = 25;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct QueryArgs {
    artist_id: i32,
    query: Option<String>,
    #[serde(default)]
    offset: usize,
    files: Option<Files>,
    coverage: Option<Coverage>,
}

#[derive(Clone, Copy, PartialEq, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Files {
    Present,
    Absent,
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
enum Coverage {
    NoFiles,
    BelowTotal,
    EqualTotal,
    AboveTotal,
    Unknown,
}

fn coverage(files: Option<u64>, total: Option<u64>) -> Coverage {
    match (files, total) {
        (Some(0), _) => Coverage::NoFiles,
        (Some(n), Some(t)) if t > 0 => match n.cmp(&t) {
            std::cmp::Ordering::Less => Coverage::BelowTotal,
            std::cmp::Ordering::Equal => Coverage::EqualTotal,
            std::cmp::Ordering::Greater => Coverage::AboveTotal,
        },
        _ => Coverage::Unknown,
    }
}

fn file_state(count: Option<u64>) -> Files {
    match count {
        Some(0) => Files::Absent,
        Some(_) => Files::Present,
        None => Files::Unknown,
    }
}

fn parse(value: Value) -> Option<QueryArgs> {
    let args: QueryArgs = serde_json::from_value(value).ok()?;
    let valid = args.query.as_ref().is_none_or(|query| {
        !query.trim().is_empty()
            && query.chars().count() <= 180
            && !query.chars().any(char::is_control)
    });
    if !valid {
        return None;
    }
    (args.artist_id > 0 && args.offset <= 100_000).then_some(args)
}

fn duplicate_ids(items: &[Value]) -> HashSet<u64> {
    let mut seen = HashSet::new();
    let mut duplicates = HashSet::new();
    for id in items.iter().filter_map(|row| row["id"].as_u64()) {
        if !seen.insert(id) {
            duplicates.insert(id);
        }
    }
    duplicates
}

fn project(items: &[Value], args: &QueryArgs) -> Value {
    let mut albums = Vec::new();
    let mut skipped = 0;
    let duplicates = duplicate_ids(items);
    let query = args.query.as_ref().map(|q| q.trim().to_lowercase());
    for row in items {
        let Some(id) = row["id"].as_u64().filter(|n| *n > 0) else {
            skipped += 1;
            continue;
        };
        if row["artistId"] != args.artist_id || duplicates.contains(&id) {
            skipped += 1;
            continue;
        }
        let title = row["title"].as_str().unwrap_or_default();
        let excluded = |q: &str| !title.to_lowercase().contains(q);
        if query.as_deref().is_some_and(excluded) {
            continue;
        }
        let count = row["statistics"]["trackFileCount"].as_u64();
        let state = file_state(count);
        let total = row["statistics"]["totalTrackCount"].as_u64();
        let evidence = coverage(count, total);
        if args.files.is_none_or(|filter| filter == state)
            && args.coverage.is_none_or(|filter| filter == evidence)
        {
            albums.push((id, row, count, state, evidence));
        }
    }
    albums.sort_unstable_by_key(|(id, ..)| *id);
    let total = albums.len();
    let summary = tracks::album_summary(albums.iter().map(|(_, row, ..)| *row));
    let matches: Vec<_> = albums
        .into_iter()
        .skip(args.offset)
        .take(LIMIT)
        .map(|(id, row, count, state, evidence)| {
            let mbid = row["foreignAlbumId"].as_str().and_then(normalized_id);
            json!({
                "id":id,"foreignAlbumId":mbid,"title":row["title"].as_str(),
                "albumType":row["albumType"].as_str(),"releaseDate":row["releaseDate"].as_str(),
                "monitored":row["monitored"].as_bool(),"files":state,"trackFileCount":count,
                "coverage":evidence,"totalTrackCount":row["statistics"]["totalTrackCount"].as_u64(),
                "operationalDiagnosis":tracks::album_diagnosis(row)
            })
        })
        .collect();
    let next = args.offset.saturating_add(matches.len());
    json!({"source":"lidarr","artistId":args.artist_id,"scope":"localAlbums",
        "availability":if skipped == 0 {"confirmed"} else {"partial"},
        "matches":matches,"matchingAlbums":total,"offset":args.offset,"skipped":skipped,
        "duplicateAlbumIds":duplicates.len(),
        "operationalSummary":summary,
        "nextOffset":(next < total).then_some(next),"readOnly":true,
        "externalDiscographyComplete":false,"albumCompletionEstablished":false})
}

async fn fetch(config: Shared, args: &QueryArgs) -> Result<Value, ApiError> {
    let settings = config
        .lidarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Lidarr non configuré"))?;
    let client = ArrClient::new(&settings, config.network_policy).await?;
    let query = [("artistId", args.artist_id as u64)];
    let albums: Vec<Value> = client
        .get_json_with_query("/api/v1/album", &query, ERRORS)
        .await?;
    let unchanged =
        config.lidarr.read().await.as_ref().is_some_and(|current| {
            current.url == settings.url && current.api_key == settings.api_key
        });
    if !unchanged {
        return Err(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Lidarr connection changed",
        ));
    }
    Ok(project(&albums, args))
}

/// Returns no result for invalid parameters and explicit errors for unavailable libraries.
pub(crate) async fn read(config: Shared, input: Value) -> Option<Value> {
    if input.get("albumId").is_some() {
        return tracks::read(config, input).await;
    }
    let args = parse(input)?;
    let result = tokio::time::timeout(Duration::from_secs(12), fetch(config, &args)).await;
    Some(match result {
        Ok(Ok(page)) => page,
        Ok(Err(_)) => json!({"availability":"unavailable","reason":"libraryUnavailable"}),
        Err(_) => json!({"availability":"unavailable","reason":"timeout"}),
    })
}

#[path = "history_match.rs"]
mod history_match;
#[cfg(test)]
use history_match::attach_artists;
pub(crate) use history_match::link_artists;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_filters_do_not_infer_missing_files_or_leak_provider_fields() {
        let items = [
            json!({"id":1,"artistId":2,"path":"private","statistics":{"trackFileCount":0}}),
            json!({"id":2,"artistId":2,"statistics":{}}),
            json!({"id":3,"artistId":3,"title":"private","statistics":{"trackFileCount":0}}),
        ];
        let args = parse(json!({"artistId":2,"files":"absent"})).unwrap();
        let page = project(&items, &args);
        assert_eq!(page["matchingAlbums"], 1);
        assert_eq!(page["matches"][0]["id"], 1);
        assert_eq!(page["availability"], "partial");
        assert!(!page.to_string().contains("private"));
        assert!(parse(json!({"artistId":0})).is_none());
        assert!(parse(json!({"artistId":2,"write":true})).is_none());
    }

    #[test]
    fn album_pages_are_stable_across_provider_order() {
        let albums: Vec<_> = (1..=26)
            .rev()
            .map(|id| json!({"id":id,"artistId":1}))
            .collect();
        let mut args = parse(json!({"artistId":1})).unwrap();
        let first = project(&albums, &args);
        assert_eq!(first["nextOffset"], 25);
        args.offset = 25;
        let last = project(&albums, &args);
        assert_eq!(last["matches"][0]["id"], 26);
        assert_eq!(last["matches"][0]["files"], "unknown");
        assert!(last["nextOffset"].is_null());
    }

    #[test]
    fn coverage_distinguishes_counts_without_claiming_completeness() {
        for (files, total, expected) in [
            (Some(0), None, "noFiles"),
            (Some(1), Some(2), "belowTotal"),
            (Some(2), Some(2), "equalTotal"),
            (Some(3), Some(2), "aboveTotal"),
            (Some(1), Some(0), "unknown"),
            (None, Some(2), "unknown"),
        ] {
            let item = json!({"artistId":2,"id":1,
                "statistics":{"trackFileCount":files,"totalTrackCount":total}});
            let args = parse(json!({"artistId":2,"coverage":expected})).unwrap();
            let page = project(&[item], &args);
            assert_eq!(page["matches"][0]["coverage"], expected);
            assert_eq!(page["albumCompletionEstablished"], false);
        }
    }

    #[test]
    fn coverage_and_file_filters_apply_before_pagination() {
        let albums: Vec<_> = (1..=52)
            .rev()
            .map(|id| {
                json!({"artistId":2,"id":id,
                    "statistics":{"trackFileCount":id % 2,"totalTrackCount":2}})
            })
            .collect();
        let input = json!({"artistId":2,"files":"present","coverage":"belowTotal"});
        let mut args = parse(input).unwrap();
        let first = project(&albums, &args);
        assert_eq!(first["matchingAlbums"], 26);
        assert_eq!(first["nextOffset"], 25);
        args.offset = 25;
        let last = project(&albums, &args);
        assert_eq!(last["matches"][0]["id"], 51);
        assert!(last["nextOffset"].is_null());
        args.files = Some(Files::Absent);
        assert_eq!(project(&albums, &args)["matchingAlbums"], 0);
    }
}

/// Returns exact names first, with stable local IDs for continuation.
pub(super) fn artist_page(artists: &[Value], query: &str, offset: usize) -> Value {
    let query = query.trim().to_lowercase();
    let mut seen = HashSet::new();
    let mut skipped = 0;
    let mut matches = Vec::new();
    for artist in artists {
        let name = artist["artistName"].as_str().unwrap_or_default().trim();
        let id = artist["id"].as_u64().unwrap_or_default();
        if id == 0 || id > i32::MAX as u64 || name.is_empty() || !seen.insert(id) {
            skipped += 1;
            continue;
        }
        let key = name.to_lowercase();
        if key.contains(&query) {
            matches.push((key != query, id, artist));
        }
    }
    matches.sort_unstable_by_key(|&(partial, id, _)| (partial, id));
    let total = matches.len();
    let exact = matches.iter().take_while(|item| !item.0).count();
    let page: Vec<_> = matches
        .into_iter()
        .skip(offset)
        .take(20)
        .map(|(_, id, artist)| {
            json!({"id":id,"artistName":artist["artistName"].as_str(),
                "foreignArtistId":identity(artist),"monitored":artist["monitored"].as_bool()})
        })
        .collect();
    let next = offset + page.len();
    json!({"availability":if skipped == 0 {"confirmed"} else {"partial"},
        "matches":page,"matchingArtists":total,"exactNameCount":exact,"offset":offset,
        "hasMore":next < total,"nextOffset":(next < total && next <= 100_000).then_some(next),
        "skipped":skipped,"readOnly":true})
}

#[cfg(test)]
#[test]
fn gateway_artist_search_hides_private_fields() {
    let artists = vec![
        json!({"id":1,"artistName":"Example Duo","path":"/private"}),
        json!({"id":2,"artistName":"Example"}),
        json!({"id":3,"artistName":"EXAMPLE"}),
        json!({"id":0,"artistName":"Example"}),
    ];
    let result = artist_page(&artists, "EXAMPLE", 0);
    assert_eq!(result["matches"][0]["id"], 2);
    assert_eq!(result["exactNameCount"], 2);
    assert_eq!(result["skipped"], 1);
    assert!(!result.to_string().contains("/private"));
}

#[cfg(test)]
#[test]
fn duplicate_album_and_artist_ids_cannot_establish_candidates() {
    let albums = [
        json!({"id":1,"artistId":2,"statistics":{"trackFileCount":0}}),
        json!({"id":1,"artistId":2,"statistics":{"trackFileCount":9}}),
    ];
    let args = parse(json!({"artistId":2,"files":"absent"})).unwrap();
    let result = project(&albums, &args);
    assert_eq!(result["matchingAlbums"], 0);
    assert_eq!(result["duplicateAlbumIds"], 1);
    let artists = [
        json!({"id":2,"artistName":"First"}),
        json!({"id":2,"artistName":"Second"}),
    ];
    let mut items = [json!({"artist":"First"})];
    attach_artists(&artists, &mut items);
    assert!(items[0]["lidarrArtistCandidate"].is_null());
}
