//! Personal Plex music events. Never expose a raw server page or query external providers.
use super::*;
use crate::gateway::personal_identity;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MusicArgs {
    #[serde(default)]
    page: u64,
    #[serde(default)]
    lidarr: bool,
    #[serde(default = "default_pages")]
    pages: u64,
    artist: Option<String>,
    album: Option<String>,
    query: Option<String>,
    after: Option<String>,
    before: Option<String>,
}

fn valid_args(args: &MusicArgs, libraries: bool) -> bool {
    let labels = [&args.artist, &args.album, &args.query];
    let dates = [&args.after, &args.before];
    args.page <= MAX_PAGE
        && (1..=4).contains(&args.pages)
        && (!args.lidarr || libraries)
        && labels.into_iter().flatten().all(|label| {
            !label.trim().is_empty() && label.len() <= 180 && !label.chars().any(char::is_control)
        })
        && dates.into_iter().flatten().all(|date| valid_day(date))
        && args
            .after
            .as_ref()
            .zip(args.before.as_ref())
            .is_none_or(|(a, b)| a <= b)
}

fn filter_and_summarize(items: &mut Vec<Value>, args: &MusicArgs) -> Value {
    let contains = |field: &Value, query: &Option<String>| {
        query.as_ref().is_none_or(|query| {
            field
                .as_str()
                .is_some_and(|label| label.to_lowercase().contains(&query.trim().to_lowercase()))
        })
    };
    let date_requested = args.after.is_some() || args.before.is_some();
    let mut unknown_dates = 0;
    let considered = items.len();
    items.retain(|item| {
        if !contains(&item["artist"], &args.artist)
            || !contains(&item["album"], &args.album)
            || !contains(&item["title"], &args.query)
        {
            return false;
        }
        let date = history_utc::unix_day(item["viewedAt"].as_u64());
        if date.is_none() {
            unknown_dates += 1;
        }
        if !date_requested {
            return true;
        }
        date.is_some_and(|date| {
            args.after.as_ref().is_none_or(|start| &date >= start)
                && args.before.as_ref().is_none_or(|end| &date <= end)
        })
    });
    let mut labels = std::collections::BTreeMap::<String, usize>::new();
    for item in items.iter() {
        if let Some(artist) = item["artist"]
            .as_str()
            .filter(|name| !name.trim().is_empty())
        {
            *labels.entry(artist.trim().to_lowercase()).or_default() += 1;
        }
    }
    let mut labels: Vec<_> = labels.into_iter().collect();
    labels.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let distinct = labels.len();
    let top: Vec<_> = labels
        .into_iter()
        .take(20)
        .map(|(label, observations)| json!({"artistLabel":label,"observations":observations}))
        .collect();
    json!({"scope":"matchedScannedObservations","considered":considered,
        "matched":items.len(),"unknownDateBeforeDateFilter":unknown_dates,
        "distinctArtistLabels":distinct,"topArtistLabels":top,
        "artistIdentityEstablished":false,"uniquePlayCountEstablished":false,
        "listeningDurationEstablished":false,"completeHistoryEstablished":false})
}

fn unavailable(reason: &str) -> Value {
    json!({"availability":"unavailable","reason":reason,"items":[],"serverWide":false,
        "personalHistoryEstablished":false,"absenceProvesUnplayed":false,"completeHistoryEstablished":false})
}

fn tracks(page: &Value, identity: &personal_identity::PersonalIdentity) -> Vec<Value> {
    page["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["type"] == "track" && identity.matches_plex(row))
        .map(|row| {
            json!({"artist":row["artist"].as_str(),"album":row["album"].as_str(),
                "title":row["title"].as_str(),"viewedAt":row["viewedAt"].as_u64(),
                "artistProviderKey":row["seriesId"].as_u64().filter(|id| *id > 0),
                "completion":"unknown"})
        })
        .collect()
}

async fn scan(c: &Shared, args: &MusicArgs) -> Value {
    let Some(profile) = IdentitySnapshot::capture(c).await else {
        return unavailable("identityUnavailable");
    };
    let identity = &profile.identity;
    if !identity.configured(true) {
        return unavailable("personalIdentityNotConfigured");
    }
    let Some(snapshot) = Snapshot::capture(c, Source::Plex).await else {
        return unavailable("connectionUnavailable");
    };
    let Ok(_permit) = c.gateway.history_scan.try_acquire() else {
        return unavailable("collectionBusy");
    };
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(8);
    let mut items = Vec::new();
    let mut cursor = Some(args.page);
    let mut pages_read = 0;
    let mut interrupted = false;
    let mut limit_reached = false;
    for _ in 0..args.pages {
        let Some(number) = cursor else { break };
        let response = tokio::time::timeout_at(deadline, snapshot.page(c, identity, number * 50))
            .await
            .ok()
            .flatten();
        let Some(page) = response else {
            interrupted = true;
            break;
        };
        if !projection::valid_plex_page(&page, number * 50) {
            interrupted = true;
            break;
        }
        items.extend(tracks(&page, identity));
        pages_read += 1;
        let next = page["nextOffset"].as_u64().map(|n| n / 50);
        cursor = next.filter(|n| *n > number && *n <= MAX_PAGE);
        if next != cursor {
            limit_reached = true;
            break;
        }
    }
    if pages_read == 0 {
        let mut result = unavailable("historyPageUnavailableOrInconsistent");
        result["retryPage"] = json!(args.page);
        result["interrupted"] = json!(interrupted);
        return result;
    }
    let observed = !items.is_empty();
    let mut statistics = filter_and_summarize(&mut items, args);
    let lookup = if args.lidarr && !items.is_empty() {
        crate::plex::personal_artist_ids(c, &mut items, &snapshot.connection).await;
        tokio::time::timeout(
            std::time::Duration::from_secs(2),
            crate::app::lidarr::albums::link_artists(c, &mut items),
        )
        .await
        .unwrap_or("timeout")
    } else {
        "notRun"
    };
    for item in &mut items {
        if let Some(fields) = item.as_object_mut() {
            fields.remove("artistProviderKey");
        }
    }
    if !snapshot.current(c).await || !profile.current(c) {
        return unavailable("connectionOrIdentityChanged");
    }
    let verified = items
        .iter()
        .filter(|item| item["identityVerified"] == true)
        .count();
    statistics["lidarrIdentityCoverage"] = json!({"verifiedObservations":verified,
        "unverifiedObservations":items.len()-verified,"completeHistoryEstablished":false});
    json!({"availability":"partial","source":"plex","serverWide":false,
        "personalHistoryEstablished":observed,"absenceProvesUnplayed":false,"completeHistoryEstablished":false,
        "items":items,"page":args.page,"nextPage":cursor,"pageLimitReached":limit_reached,
        "pagesRead":pages_read,"interrupted":interrupted,"retryPage":if interrupted {cursor} else {None},
        "filterScope":"personalTracksOnScannedPages","dateFilterSemantics":"UTC-calendar-date",
        "statistics":statistics,"lidarrLookup":lookup,"readOnly":true})
}

/// Requires explicit history access at dispatch and separate library access for local matching.
pub(in crate::gateway::mcp) async fn read(
    c: Shared,
    input: Value,
    libraries: bool,
) -> Option<Value> {
    let args: MusicArgs = serde_json::from_value(input).ok()?;
    if !valid_args(&args, libraries) {
        return None;
    }
    let result = tokio::time::timeout(std::time::Duration::from_secs(12), scan(&c, &args)).await;
    Some(result.unwrap_or_else(|_| unavailable("timeout")))
}

#[cfg(test)]
#[test]
fn rejects_other_accounts_and_omits_raw_metadata() {
    let identity = serde_json::from_value(json!({"plexAccountId":7})).unwrap();
    let page = json!({"items":[
        {"accountId":7,"type":"track","title":"One","user":"secret","path":"secret"},
        {"accountId":8,"type":"track","title":"secret"},
        {"accountId":7,"type":"audiobook","title":"secret"},
        {"type":"track","title":"secret"}
    ]});
    let rows = tracks(&page, &identity);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["title"], "One");
    assert_eq!(rows[0]["completion"], "unknown");
    assert!(!json!(rows).to_string().contains("secret"));
}

#[cfg(test)]
#[tokio::test]
async fn music_lookup_requires_library_access_and_a_valid_page() {
    let c = crate::router_tests::test_state(&std::env::temp_dir());
    let lookup = json!({"lidarr":true});
    assert!(read(c.clone(), lookup, false).await.is_none());
    let invalid = json!({"page":MAX_PAGE + 1});
    assert!(read(c, invalid, true).await.is_none());
}

#[cfg(test)]
#[tokio::test]
async fn incomplete_music_page_retries_without_exposing_other_accounts() {
    let dir = std::env::temp_dir().join(format!("music-page-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let identity = serde_json::from_value(json!({"plexAccountId":7})).unwrap();
    let _ = personal_identity::save(State(c.clone()), Json(identity))
        .await
        .unwrap();
    let app = axum::Router::new().route(
        "/status/sessions/history/all",
        axum::routing::get(|| async {
            Json(json!({"MediaContainer":{"totalSize":52,"Metadata":[
                {"ratingKey":"1","type":"movie","title":"Other account","accountID":8}
            ]}}))
        }),
    );
    let (url, task) = crate::router_tests::test_server(app).await;
    *c.plex.write().await = Some(crate::models::RadarrSettings {
        url,
        api_key: "test-token".into(),
    });
    let result = read(c, json!({"page":1}), false).await.unwrap();
    assert_eq!(result["retryPage"], 1);
    assert_eq!(result["absenceProvesUnplayed"], false);
    assert_eq!(result["items"], json!([]));
    assert!(!result.to_string().contains("Other account"));
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[cfg(test)]
#[test]
fn music_filters_keep_unknown_dates_and_label_counts_explicit() {
    let args: MusicArgs = serde_json::from_value(json!({
        "artist":" example ","after":"1970-01-02","before":"1970-01-02","pages":4
    }))
    .unwrap();
    assert!(valid_args(&args, false));
    let mut rows = vec![
        json!({"artist":"Example","viewedAt":86400}),
        json!({"artist":"EXAMPLE","viewedAt":86401}),
        json!({"artist":"Example"}),
        json!({"artist":"Other","viewedAt":86400}),
    ];
    let stats = filter_and_summarize(&mut rows, &args);
    assert_eq!(rows.len(), 2);
    assert_eq!(stats["unknownDateBeforeDateFilter"], 1);
    assert_eq!(stats["topArtistLabels"][0]["observations"], 2);
    assert_eq!(stats["uniquePlayCountEstablished"], false);
    for invalid in [
        json!({"pages":5}),
        json!({"after":"2025-02-29"}),
        json!({"artist":" "}),
    ] {
        let args = serde_json::from_value(invalid).unwrap();
        assert!(!valid_args(&args, false));
    }
}

#[cfg(test)]
#[tokio::test]
async fn music_scan_preserves_observations_and_retry_after_failed_page() {
    let dir = std::env::temp_dir().join(format!("music-scan-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let identity = serde_json::from_value(json!({"plexAccountId":7})).unwrap();
    let _ = personal_identity::save(State(c.clone()), Json(identity))
        .await
        .unwrap();
    let app = axum::Router::new().route(
        "/status/sessions/history/all",
        axum::routing::get(
            |axum::extract::RawQuery(query): axum::extract::RawQuery| async move {
                if query
                    .unwrap_or_default()
                    .contains("X-Plex-Container-Start=0&")
                {
                    let mut rows = vec![json!({"type":"movie","accountID":8}); 49];
                    rows.push(json!({"type":"track","accountID":7,"title":"Fixture"}));
                    (
                        axum::http::StatusCode::OK,
                        Json(json!({"MediaContainer":{"totalSize":51,"Metadata":rows}})),
                    )
                } else {
                    (axum::http::StatusCode::BAD_GATEWAY, Json(json!({})))
                }
            },
        ),
    );
    let (url, task) = crate::router_tests::test_server(app).await;
    *c.plex.write().await = Some(crate::models::RadarrSettings {
        url,
        api_key: "test-token".into(),
    });
    let result = read(c, json!({"pages":2}), false).await.unwrap();
    assert_eq!(result["pagesRead"], 1);
    assert_eq!(result["items"][0]["title"], "Fixture");
    assert!(result["items"][0].get("artistProviderKey").is_none());
    assert_eq!(
        result["statistics"]["lidarrIdentityCoverage"]["verifiedObservations"],
        0
    );
    assert_eq!(result["nextPage"], 1);
    assert_eq!(result["retryPage"], 1);
    assert_eq!(result["interrupted"], true);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
