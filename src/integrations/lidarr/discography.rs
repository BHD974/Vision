//! Provider-local releases with optional, identity-checked local album candidates.
use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Args {
    deezer_artist_id: u64,
    lidarr_artist_id: Option<i32>,
    #[serde(default)]
    offset: u32,
}

/// Describes the public read-only parameters shared by REST and MCP.
pub(crate) fn schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["deezerArtistId"],
        "properties":{"deezerArtistId":{"type":"integer","minimum":1},
        "lidarrArtistId":{"type":"integer","minimum":1,"maximum":2147483647},
        "offset":{"type":"integer","minimum":0,"maximum":100000}}})
}

async fn local(c: &Shared, args: &Args, id: i32) -> Result<Vec<Value>, &'static str> {
    let settings = c.lidarr.read().await.clone().ok_or("notConfigured")?;
    let client = ArrClient::new(&settings, c.network_policy)
        .await
        .map_err(|_| "libraryUnavailable")?;
    let artist: Value = client
        .get_json(&format!("/api/v1/artist/{id}"), ERRORS)
        .await
        .map_err(|_| "artistUnavailable")?;
    let mbid = identity(&artist).ok_or("identityUnavailable")?;
    if artist["id"] != id {
        return Err("artistMismatch");
    }
    let linked = musicbrainz::resolve_deezer(args.deezer_artist_id, &c.musicbrainz_gate)
        .await
        .map_err(|_| "identityUnavailable")?
        .ok_or("identityUnavailable")?;
    if linked != mbid {
        return Err("artistMismatch");
    }
    let query = [("artistId", id as u64)];
    let albums: Vec<Value> = client
        .get_json_with_query("/api/v1/album", &query, ERRORS)
        .await
        .map_err(|_| "libraryUnavailable")?;
    if albums.iter().any(|a| a["artistId"] != id) {
        return Err("artistMismatch");
    }
    let unchanged =
        c.lidarr.read().await.as_ref().is_some_and(|current| {
            current.url == settings.url && current.api_key == settings.api_key
        });
    if !unchanged {
        return Err("connectionChanged");
    }
    Ok(albums)
}

fn release_kind(raw: &Value) -> &'static str {
    let name = raw.as_str().unwrap_or_default().trim().to_ascii_lowercase();
    match name.as_str() {
        "album" => "album",
        "single" => "single",
        "ep" => "ep",
        "compilation" => "compilation",
        _ => "unknown",
    }
}

fn edition_base(key: &str) -> &str {
    for (open, close) in [(" (", ')'), (" [", ']')] {
        let Some((base, suffix)) = key.rsplit_once(open) else {
            continue;
        };
        let Some(label) = suffix.strip_suffix(close) else {
            continue;
        };
        let labels = [
            "deluxe",
            "deluxe edition",
            "expanded edition",
            "remastered",
            "special edition",
        ];
        if labels.contains(&label.trim()) && !base.trim().is_empty() {
            return base.trim();
        }
    }
    key
}

fn candidate(rows: &[Value], title: &str, kind: &str) -> Value {
    let key = title.trim().to_lowercase();
    let mut matches = rows.iter().filter(|row| {
        row["title"]
            .as_str()
            .is_some_and(|s| s.trim().to_lowercase() == key)
    });
    let Some(row) = matches.next() else {
        let base = edition_base(&key);
        let mut titles = rows.iter().filter_map(|row| row["title"].as_str());
        let variant = titles.any(|s| {
            let other = s.trim().to_lowercase();
            edition_base(&other) == base
        });
        let status = if variant {
            "possibleOtherEdition"
        } else {
            "noTitleMatch"
        };
        return json!({"status":status,"absenceProven":false,"editionVerified":false});
    };
    if matches.next().is_some() {
        return json!({"status":"ambiguousTitle","absenceProven":false,"editionVerified":false});
    }
    let Some(id) = row["id"].as_u64().filter(|id| *id > 0) else {
        return json!({"status":"invalidLocalId","absenceProven":false});
    };
    if rows.iter().filter(|other| other["id"] == id).count() != 1 {
        return json!({"status":"ambiguousLocalId","absenceProven":false,"editionVerified":false});
    }
    let local_kind = release_kind(&row["albumType"]);
    if kind != "unknown" && local_kind != "unknown" && kind != local_kind {
        return json!({"status":"releaseTypeConflict","albumType":local_kind,
            "absenceProven":false,"editionVerified":false});
    }
    let files = row["statistics"]["trackFileCount"].as_u64();
    let state = file_state(files);
    let total = row["statistics"]["totalTrackCount"].as_u64();
    json!({"status":"titleCandidate","albumId":id,"albumType":local_kind,
        "coverage":coverage(files,total),"totalTrackCount":total,
        "trackFileCount":files,"files":state,"absenceProven":false,
        "editionVerified":false})
}

fn page(body: &Value, args: &Args, comparison: Result<Vec<Value>, &str>) -> Option<Value> {
    let items = body["data"].as_array()?;
    let total = body["total"].as_u64();
    let mut albums = Vec::new();
    let duplicates = duplicate_ids(items);
    for row in items.iter().take(25) {
        let artist = &row["artist"]["id"];
        if !artist.is_null() && artist.as_u64() != Some(args.deezer_artist_id) {
            continue;
        }
        let Some(id) = row["id"].as_u64().filter(|id| *id > 0) else {
            continue;
        };
        let Some(title) = row["title"].as_str() else {
            continue;
        };
        if title.trim().is_empty() || title.len() > 512 || title.chars().any(char::is_control) {
            continue;
        }
        if duplicates.contains(&id) {
            continue;
        }
        let date = row["release_date"].as_str().filter(|date| {
            date.len() == 10 && date.bytes().all(|b| b.is_ascii_digit() || b == b'-')
        });
        let kind = release_kind(&row["record_type"]);
        let local = comparison
            .as_ref()
            .ok()
            .map(|rows| candidate(rows, title, kind));
        albums.push(json!({"deezerAlbumId":id,"title":title,"releaseDate":date,
            "releaseKind":kind,"recordType":row["record_type"].as_str(),"local":local}));
    }
    let count = items.len().min(25);
    let next = u64::from(args.offset) + count as u64;
    let more = body["next"].is_string() || total.is_some_and(|n| n > next) || items.len() > count;
    let status = comparison.err().unwrap_or("artistVerified");
    let skipped = count - albums.len();
    let inconsistent = total.is_some_and(|n| n < next && count > 0)
        || (!body["total"].is_null() && total.is_none())
        || (!body["next"].is_null() && !body["next"].is_string());
    let blocked = inconsistent || (more && (count == 0 || next > 100_000));
    let mut comparison_counts = std::collections::BTreeMap::<String, usize>::new();
    for album in &albums {
        if let Some(status) = album["local"]["status"].as_str() {
            *comparison_counts.entry(status.to_owned()).or_default() += 1;
        }
    }
    let failed = !matches!(status, "artistVerified" | "notRequested");
    Some(json!({
        "availability":if skipped > 0 || blocked || failed {"partial"} else {"confirmed"},
        "paginationBlocked":blocked,"inconsistentPagination":inconsistent,"absenceProven":false,
        "comparisonSummary":comparison_counts,"comparisonScope":"returnedProviderPage",
        "duplicateAlbumIds":duplicates.len(),
        "source":"deezer","deezerArtistId":args.deezer_artist_id,"matches":albums,
        "offset":args.offset,"total":total,"skipped":skipped,"artistComparison":status,
        "nextOffset":(more && !blocked).then_some(next),
        "hasMore":more,"discographyComplete":false,"readOnly":true
    }))
}

async fn fetch_page(c: &Shared, args: &Args) -> Option<Value> {
    let body = crate::deezer::artist_albums(c, args.deezer_artist_id, args.offset)
        .await
        .ok()?;
    let comparison = if let Some(id) = args.lidarr_artist_id {
        tokio::time::timeout(Duration::from_secs(6), local(c, args, id))
            .await
            .unwrap_or(Err("comparisonTimeout"))
    } else {
        Err("notRequested")
    };
    page(&body, args, comparison)
}

/// Resolves explicit identifiers only, without sending listening history to a provider.
pub(crate) async fn read(c: Shared, input: Value) -> Option<Value> {
    let args: Args = serde_json::from_value(input).ok()?;
    let invalid_artist = args.lidarr_artist_id.is_some_and(|id| id < 1);
    if args.deezer_artist_id == 0 || args.offset > 100_000 || invalid_artist {
        return None;
    }
    let data = tokio::time::timeout(Duration::from_secs(15), fetch_page(&c, &args)).await;
    Some(match data {
        Ok(Some(value)) => value,
        Ok(None) => json!({"availability":"unavailable","reason":"providerUnavailable"}),
        Err(_) => json!({"availability":"unavailable","reason":"timeout"}),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambiguous_releases_do_not_establish_ownership() {
        let a = json!({"id":1,"title":"Example","path":"private"});
        let b = json!({"id":2,"title":"EXAMPLE"});
        let result = candidate(&[a, b], "Example", "album");
        assert_eq!(result["status"], "ambiguousTitle");
        assert!(result.get("albumId").is_none());
        let missing = candidate(&[], "Example", "album");
        assert_eq!(missing["absenceProven"], false);
    }

    #[test]
    fn paging_never_exposes_provider_links_or_cross_artist_evidence() {
        let args: Args = serde_json::from_value(json!({"deezerArtistId":7})).unwrap();
        let data = json!({"total":3,"next":"private","data":[
            {"id":9,"title":"Example","release_date":"2025-01-02"},{"id":10,"title":"private","artist":{"id":8}}
        ]});
        let result = page(&data, &args, Err("artistMismatch")).unwrap();
        assert_eq!(result["matches"][0]["releaseDate"], "2025-01-02");
        assert!(result["matches"][0]["local"].is_null());
        assert_eq!(result["nextOffset"], 2);
        assert_eq!(result["skipped"], 1);
        assert!(!result.to_string().contains("private"));
    }

    #[test]
    fn release_types_and_file_counts_do_not_verify_an_edition() {
        for kind in ["single", "album", "ep", "compilation"] {
            assert_eq!(release_kind(&json!(kind.to_uppercase())), kind);
        }
        assert_eq!(release_kind(&Value::Null), "unknown");
        let mut row = json!({"title":"Example","id":9,"albumType":"EP"});
        let cases = [
            (Value::Null, "unknown"),
            (json!(0), "absent"),
            (json!(2), "present"),
        ];
        for (count, state) in cases {
            row["statistics"] = json!({"trackFileCount":count});
            let result = candidate(std::slice::from_ref(&row), "Example", "ep");
            assert_eq!(result["files"], state);
            assert_eq!(result["albumType"], "ep");
            assert_eq!(result["editionVerified"], false);
            assert_eq!(result["absenceProven"], false);
        }
    }

    #[test]
    fn partial_comparison_and_pagination_are_explicit() {
        let args: Args = serde_json::from_value(json!({"deezerArtistId":7})).unwrap();
        let data = json!({"data":[{"id":1,"title":"A"},{"id":1,"title":"A"}],"total":3});
        let result = page(&data, &args, Err("notRequested")).unwrap();
        assert_eq!(result["skipped"], 2);
        assert_eq!(result["nextOffset"], 2);
        let missing = json!({"data":[],"total":1});
        let empty = page(&missing, &args, Err("notRequested")).unwrap();
        assert_eq!(empty["paginationBlocked"], true);
        assert!(empty["nextOffset"].is_null());
        let single = json!({"data":[{"id":1,"title":"A"}]});
        let failed = page(&single, &args, Err("comparisonTimeout")).unwrap();
        assert_eq!(failed["availability"], "partial");
        assert_eq!(failed["matches"][0]["title"], "A");
        assert_eq!(failed["absenceProven"], false);
    }

    #[test]
    fn different_editions_and_types_never_inherit_local_files() {
        let local = json!({"id":4,"title":"Example","albumType":"Album",
            "statistics":{"trackFileCount":12}});
        let rows = &[local];
        for (title, kind, expected) in [
            ("Example", "single", "releaseTypeConflict"),
            ("Example (Deluxe Edition)", "album", "possibleOtherEdition"),
            ("Example [Remastered]", "album", "possibleOtherEdition"),
            ("Example (Part Two)", "album", "noTitleMatch"),
        ] {
            let result = candidate(rows, title, kind);
            assert_eq!(result["status"], expected);
            assert_eq!(result["absenceProven"], false);
            assert_eq!(result["editionVerified"], false);
            assert!(result.get("trackFileCount").is_none());
        }
    }
}

#[cfg(test)]
#[test]
fn inconsistent_discography_pages_and_duplicate_local_ids_are_not_evidence() {
    let args: Args = serde_json::from_value(json!({"deezerArtistId":7})).unwrap();
    let body = json!({"total":0,"data":[{"id":1,"title":"Example"}]});
    let result = page(&body, &args, Err("notRequested")).unwrap();
    assert_eq!(result["availability"], "partial");
    assert_eq!(result["inconsistentPagination"], true);
    assert!(result["nextOffset"].is_null());
    let rows = [
        json!({"id":1,"title":"Example","statistics":{"trackFileCount":0}}),
        json!({"id":1,"title":"Another"}),
    ];
    let result = candidate(&rows, "Example", "album");
    assert_eq!(result["status"], "ambiguousLocalId");
    assert!(result.get("files").is_none());
}
