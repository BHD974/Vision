use super::*;

fn start(db: &mut Connection, kind: &str) -> Scan {
    assert!(store::load(db).unwrap().is_none());
    let data = json!({"MediaContainer":{"size":1,"Directory":[{"key":"7","type":kind}]}});
    store::reset(db, sections(&data).unwrap()).unwrap()
}

fn page(offset: u64, total: u64, rows: Value) -> Value {
    let count = rows.as_array().unwrap().len();
    json!({"MediaContainer":{"offset":offset,"size":count,"totalSize":total,"Metadata":rows}})
}

// Exercise individual sources in legacy order; the scheduler has separate loopback tests.
fn append(db: &mut Connection, scan: Scan, data: Value, salt: &str) -> rusqlite::Result<Scan> {
    let index = scan
        .tasks
        .iter()
        .rposition(|task| task.kind != Kind::History)
        .unwrap_or_else(|| scan.tasks.len().saturating_sub(1));
    store::append(db, scan, index, data, salt)
}

fn report_for(db: &mut Connection, input: Value) -> Value {
    let scan = store::load(db).unwrap().unwrap();
    let args = query::parse(input, true).unwrap();
    query::result(db, args, Some(store::viewer("salt", 5)), scan, false).unwrap()
}

#[test]
fn no_crossed_mode_without_personal_scope_or_external_identity_override() {
    for mode in ["notMe", "onlyMe", "othersNotMe"] {
        assert!(query::parse(json!({"mode":mode}), false).is_none());
        assert!(query::parse(json!({"mode":mode}), true).is_some());
    }
    for input in [
        json!({"accountId":5}),
        json!({"kind":"history"}),
        json!({"page":-1}),
        json!({"genre":"\n"}),
        json!({"refresh":true,"page":1}),
        json!({"restartScan":true}),
        json!({"restartScan":true,"refresh":true,"advance":false}),
        json!({"restartScan":true,"refresh":true,"page":1}),
    ] {
        assert!(query::parse(input, true).is_none());
    }
}

#[test]
fn resumed_scan_uses_stable_ids_and_never_exposes_accounts() {
    let mut db = Connection::open_in_memory().unwrap();
    let scan = start(&mut db, "movie");
    let rows = json!([
        {"type":"movie","ratingKey":"1","title":"Sample","year":2001},
        {"type":"movie","ratingKey":"2","title":"Sample","year":2000,
            "Genre":[{"tag":"Drama"}],"Media":[{"Part":[{"id":7,"size":"45"}]}]}
    ]);
    let scan = append(&mut db, scan, page(0, 2, rows), "salt").unwrap();
    assert_eq!(report_for(&mut db, json!({}))["items"], json!([]));
    let event = json!({"ratingKey":"1","historyKey":"private","accountID":5,
        "viewedAt":100,"User":{"title":"private"}});
    let first = page(0, 2, json!([event]));
    let scan = append(&mut db, scan, first, "salt").unwrap();
    assert_eq!(scan.tasks.last().unwrap().cursor.offset, 1);
    let wrong = page(0, 2, json!([event]));
    assert!(append(&mut db, scan, wrong, "salt").is_err());
    let resumed = store::load(&mut db).unwrap().unwrap();
    assert_eq!(resumed.tasks.last().unwrap().cursor.offset, 1);
    let next = page(1, 2, json!([event]));
    assert!(append(&mut db, resumed, next, "salt").is_err());
    let resumed = store::load(&mut db).unwrap().unwrap();
    let event = json!({"ratingKey":1,"historyKey":2,"accountID":5,"viewedAt":200});
    let next = page(1, 2, json!([event]));
    append(&mut db, resumed, next, "salt").unwrap();
    let report = report_for(&mut db, json!({"mode":"onlyMe"}));
    assert_eq!(report["items"][0]["plays"], 2);
    assert_eq!(report["items"][0]["observedDistinctViewers"], 1);
    assert_eq!(report["items"][0]["lastObservedAtUnix"], 200);
    assert!(!report.to_string().contains("private"));
    assert!(!report.to_string().contains("accountID"));
    let input = json!({"genre":"drama","library":7,"yearBefore":2001});
    let report = report_for(&mut db, input);
    assert_eq!(report["items"][0]["id"], 2);
    assert_eq!(report["knownLogicalBytes"], 45);
    assert_eq!(report["absenceProvesUnwatched"], false);
}

#[test]
fn series_counts_unique_viewers_across_episodes() {
    let mut db = Connection::open_in_memory().unwrap();
    let scan = start(&mut db, "show");
    let show = json!([{"ratingKey":1,"type":"show","title":"Example","Genre":[{"tag":"Drama"}]}]);
    let scan = append(&mut db, scan, page(0, 1, show), "salt").unwrap();
    let episodes = json!([
        {"ratingKey":2,"type":"episode","grandparentRatingKey":1,"title":"First"},
        {"ratingKey":3,"type":"episode","grandparentRatingKey":1,"title":"Next"}
    ]);
    let scan = append(&mut db, scan, page(0, 2, episodes), "salt").unwrap();
    let rows = json!([
        {"ratingKey":2,"historyKey":11,"accountID":6,"viewedAt":100},
        {"ratingKey":3,"historyKey":12,"accountID":6,"viewedAt":110},
        {"ratingKey":3,"historyKey":13,"accountID":7,"viewedAt":120}
    ]);
    append(&mut db, scan, page(0, 3, rows), "salt").unwrap();
    let input = json!({"kind":"series","mode":"othersNotMe","minViewers":2});
    let report = report_for(&mut db, input);
    assert_eq!(report["items"][0]["plays"], 3);
    assert_eq!(report["items"][0]["observedDistinctViewers"], 2);
    assert_eq!(report["unknownSizes"], 1);
    let me = report_for(&mut db, json!({"kind":"series","mode":"notMe"}));
    assert_eq!(me["scope"], "personal");
    assert_eq!(me["items"][0]["plays"], 0);
    assert!(me["items"][0]["lastObservedAtUnix"].is_null());
    assert!(me["items"][0]["observedDistinctViewers"].is_null());
    let input = json!({"kind":"episode","mode":"all","genre":"Drama","inactiveSince":115});
    assert_eq!(report_for(&mut db, input)["matched"], 1);
}

#[tokio::test]
async fn plex_failure_then_restart_resumes_history_without_reloading_catalogue() {
    use axum::{routing::get, Json, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let dir = std::env::temp_dir().join(format!("global-plex-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let calls = hits.clone();
    let attempts = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route(
            "/",
            get(|| async { Json(json!({"MediaContainer":{"machineIdentifier":"fixture"}})) }),
        )
        .route(
            "/library/sections",
            get(|| async {
                let rows = json!([{"key":"7","type":"movie"}]);
                Json(json!({"MediaContainer":{"size":1,"Directory":rows}}))
            }),
        )
        .route(
            "/library/sections/7/all",
            get(move || {
                calls.fetch_add(1, Ordering::SeqCst);
                async {
                    let row = json!({"ratingKey":1,"title":"Example","type":"movie"});
                    Json(page(0, 1, json!([row])))
                }
            }),
        )
        .route(
            "/status/sessions/history/all",
            get(move || {
                let n = attempts.fetch_add(1, Ordering::SeqCst);
                async move {
                    if n < 2 {
                        return Json(json!({"MediaContainer":{"error":"private"}}));
                    }
                    Json(page(0, 0, json!([])))
                }
            }),
        );
    let (url, task) = crate::router_tests::test_server(app).await;
    let settings = super::super::RadarrSettings {
        url,
        api_key: "fixture-token".into(),
    };
    for (finished, refresh, restart, coalesced) in [
        (false, false, false, false),
        (false, true, true, false),
        (true, true, false, true),
        (true, false, false, false),
        (true, true, false, false),
        (true, true, true, false),
    ] {
        let c = crate::router_tests::test_state(&dir);
        *c.plex.write().await = Some(settings.clone());
        let input = json!({"refresh":refresh,"restartScan":restart});
        let report = report(c, input, false).await.unwrap();
        assert_eq!(report["scanFinished"], finished);
        assert_eq!(report["refreshCoalesced"], coalesced);
        let count = report["items"].as_array().unwrap().len();
        assert_eq!(count, usize::from(finished));
        assert_eq!(report["absenceProvesUnwatched"], false);
        assert!(!report.to_string().contains("private"));
        assert!(!report.to_string().contains("fixture-token"));
    }
    assert_eq!(hits.load(Ordering::SeqCst), 4);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[test]
fn response_pagination_keeps_total_sizes_and_missing_viewers_explicit() {
    let mut db = Connection::open_in_memory().unwrap();
    let scan = start(&mut db, "movie");
    let rows: Vec<_> = (1..=50)
        .map(|id| json!({"ratingKey":id,"type":"movie","title":"Sample"}))
        .collect();
    let scan = append(&mut db, scan, page(0, 51, json!(rows)), "salt").unwrap();
    let row = json!({"ratingKey":51,"type":"movie","title":"Other"});
    let scan = append(&mut db, scan, page(50, 51, json!([row])), "salt").unwrap();
    let row = json!({"ratingKey":51,"historyKey":1,"viewedAt":100});
    append(&mut db, scan, page(0, 1, json!([row])), "salt").unwrap();
    let first = report_for(&mut db, json!({"mode":"all"}));
    assert_eq!(first["nextPage"], 1);
    assert_eq!(first["unknownSizes"], 51);
    assert_eq!(first["coverage"], "partial");
    let second = report_for(&mut db, json!({"mode":"all","page":1}));
    assert!(second["nextPage"].is_null());
    assert_eq!(second["items"][0]["viewerCountIncomplete"], true);
    assert_eq!(second["items"][0]["plays"], 1);
    let crossed = report_for(&mut db, json!({"mode":"othersNotMe"}));
    assert_eq!(crossed["matched"], 0);
}

#[test]
fn unknown_coverage_does_not_establish_never_played() {
    let mut db = Connection::open_in_memory().unwrap();
    let scan = start(&mut db, "movie");
    let row = json!({"ratingKey":1,"type":"movie","title":"Sample"});
    let scan = append(&mut db, scan, page(0, 1, json!([row])), "salt").unwrap();
    let data = json!({"MediaContainer":{"size":0}});
    append(&mut db, scan, data, "salt").unwrap();
    let report = report_for(&mut db, json!({}));
    assert_eq!(report["coverage"], "unknown");
    assert_eq!(report["availability"], "partial");
    assert_eq!(report["absenceProvesUnwatched"], false);
    let evidence = &report["items"][0]["evidence"];
    assert_eq!(evidence, "noneObservedInAvailableHistory");
}

#[test]
fn empty_result_page_preserves_totals_and_sizes() {
    let mut db = Connection::open_in_memory().unwrap();
    let scan = start(&mut db, "movie");
    let rows = json!([
        {"ratingKey":1,"type":"movie","title":"Example","Media":[{"Part":[{"id":1,"size":42}]}]},
        {"ratingKey":2,"type":"movie","title":"Unknown size"}
    ]);
    let scan = append(&mut db, scan, page(0, 2, rows), "salt").unwrap();
    append(&mut db, scan, page(0, 0, json!([])), "salt").unwrap();
    let result = report_for(&mut db, json!({"page":2}));
    assert_eq!(result["items"], json!([]));
    assert_eq!(result["matched"], 2);
    assert_eq!(result["knownLogicalBytes"], 42);
    assert_eq!(result["unknownSizes"], 1);
    assert!(result["nextPage"].is_null());
    assert_eq!(result["historyScanFinished"], true);
    assert_eq!(result["catalogueScanFinished"], true);
}

#[test]
fn conflicting_part_sizes_do_not_become_confirmed_bytes() {
    let mut db = Connection::open_in_memory().unwrap();
    let scan = start(&mut db, "movie");
    let rows = json!([{"ratingKey":1,"type":"movie","title":"Example","Media":[
        {"Part":[{"id":1,"size":42}]},{"Part":[{"id":1,"size":43}]}
    ]}]);
    let scan = append(&mut db, scan, page(0, 1, rows), "salt").unwrap();
    append(&mut db, scan, page(0, 0, json!([])), "salt").unwrap();
    let result = report_for(&mut db, json!({}));
    assert!(result["items"][0]["logicalBytes"].is_null());
    assert_eq!(result["unknownSizes"], 1);
}

#[test]
fn crossed_query_without_bound_account_fails_closed() {
    let mut db = Connection::open_in_memory().unwrap();
    let scan = start(&mut db, "movie");
    let args = query::parse(json!({"mode":"notMe"}), true).unwrap();
    let result = query::result(&db, args, None, scan, false).unwrap();
    assert_eq!(result["reason"], "personalIdentityUnavailable");
    assert_eq!(result["items"], json!([]));
}

#[test]
fn malformed_page_metadata_does_not_advance_the_cursor() {
    let mut db = Connection::open_in_memory().unwrap();
    let scan = start(&mut db, "movie");
    let mut data = page(0, 0, json!([]));
    data["MediaContainer"]["offset"] = json!("invalid");
    assert!(append(&mut db, scan, data, "salt").is_err());
    let scan = store::load(&mut db).unwrap().unwrap();
    let mut data = page(0, 0, json!([]));
    data["MediaContainer"]["totalSize"] = json!("invalid");
    assert!(append(&mut db, scan, data, "salt").is_err());
    let scan = store::load(&mut db).unwrap().unwrap();
    assert_eq!(scan.tasks.last().unwrap().cursor.offset, 0);
    assert!(scan.catalogue_updated.is_none());
}

#[test]
fn observation_coverage_distinguishes_unmatched_undated_and_missing_viewers() {
    let mut db = Connection::open_in_memory().unwrap();
    let scan = start(&mut db, "movie");
    let movie = json!({"ratingKey":1,"type":"movie","title":"Sample"});
    let scan = append(&mut db, scan, page(0, 1, json!([movie])), "salt").unwrap();
    assert!(scan.catalogue_updated.is_some());
    assert!(scan.history_updated.is_none());
    let rows = json!([
        {"ratingKey":1,"historyKey":1,"accountID":6},
        {"ratingKey":99,"historyKey":2,"viewedAt":100},
        {"ratingKey":1,"historyKey":3,"accountID":6,"viewedAt":110}
    ]);
    append(&mut db, scan, page(0, 3, rows), "salt").unwrap();
    let result = report_for(&mut db, json!({"mode":"watched","mostPopular":true}));
    assert_eq!(result["indexedHistoryObservations"], 3);
    assert_eq!(result["observationsWithoutViewer"], 1);
    assert_eq!(result["observationsWithoutDate"], 1);
    assert_eq!(result["observationsWithoutCatalogueMatch"], 1);
    assert_eq!(result["items"][0]["observationsWithoutDate"], 1);
    assert_eq!(result["items"][0]["lastObservationIncomplete"], true);
    assert!(result["historyAgeSeconds"].is_u64());
    assert_eq!(result["rankingIsExhaustive"], false);
    let inactive = report_for(&mut db, json!({"mode":"all","inactiveSince":200}));
    assert_eq!(inactive["matched"], 0);
    let personal = report_for(&mut db, json!({"mode":"notMe"}));
    assert!(personal.get("indexedHistoryObservations").is_none());
    assert!(personal["items"][0]["observationsWithoutDate"].is_null());
}

#[test]
fn old_scan_records_keep_unknown_source_freshness() {
    let mut db = Connection::open_in_memory().unwrap();
    let scan = start(&mut db, "movie");
    let mut value = serde_json::to_value(scan).unwrap();
    value.as_object_mut().unwrap().remove("catalogue_updated");
    value.as_object_mut().unwrap().remove("history_updated");
    let restored: Scan = serde_json::from_value(value).unwrap();
    assert!(restored.catalogue_updated.is_none());
    assert!(restored.history_updated.is_none());
}

#[test]
fn conflicting_event_keys_never_support_absence_or_crossed_matches() {
    let mut db = Connection::open_in_memory().unwrap();
    let scan = start(&mut db, "movie");
    let movies = json!([
        {"ratingKey":1,"type":"movie","title":"First"},
        {"ratingKey":2,"type":"movie","title":"Second"},
        {"ratingKey":3,"type":"movie","title":"Third"}
    ]);
    let scan = append(&mut db, scan, page(0, 3, movies), "salt").unwrap();
    let events = json!([
        {"ratingKey":1,"historyKey":1,"accountID":5,"viewedAt":100},
        {"ratingKey":2,"historyKey":1,"accountID":6,"viewedAt":110},
        {"ratingKey":1,"historyKey":1,"accountID":5,"viewedAt":100},
        {"ratingKey":1,"historyKey":2,"accountID":5,"viewedAt":120},
        {"ratingKey":1,"historyKey":2,"accountID":5,"viewedAt":120}
    ]);
    append(&mut db, scan, page(0, 5, events), "salt").unwrap();
    let all = report_for(&mut db, json!({"mode":"all","mostPopular":true}));
    assert_eq!(all["conflictingHistoryObservations"], 1);
    assert_eq!(all["indexedHistoryObservations"], 1);
    assert_eq!(all["items"][0]["id"], 1);
    assert_eq!(all["items"][0]["plays"], 1);
    assert_eq!(all["items"][0]["viewerCountIncomplete"], true);
    for mode in ["unwatched", "notMe"] {
        let result = report_for(&mut db, json!({"mode":mode}));
        assert_eq!(result["matched"], 1);
        assert_eq!(result["items"][0]["id"], 3);
    }
    for mode in ["onlyMe", "othersNotMe"] {
        assert_eq!(report_for(&mut db, json!({"mode":mode}))["matched"], 0);
    }
    let inactive = report_for(&mut db, json!({"mode":"all","inactiveSince":200}));
    assert_eq!(inactive["matched"], 1);
    assert_eq!(inactive["items"][0]["id"], 3);
}

#[test]
fn stale_page_cannot_overwrite_a_refresh_or_a_newer_cursor() {
    let mut db = Connection::open_in_memory().unwrap();
    let old = start(&mut db, "movie");
    let new = store::load(&mut db).unwrap().unwrap();
    let current = store::reset(&mut db, new).unwrap();
    let rows = json!([{"type":"movie","ratingKey":"7","title":"A"}]);
    let data = page(0, 2, rows);
    assert!(append(&mut db, old, data.clone(), "salt").is_err());
    let stale = store::load(&mut db).unwrap().unwrap();
    let next = append(&mut db, current, data.clone(), "salt").unwrap();
    assert!(append(&mut db, stale, data, "salt").is_err());
    assert!(store::load(&mut db).unwrap() == Some(next));
}
