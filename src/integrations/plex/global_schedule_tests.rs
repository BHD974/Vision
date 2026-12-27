use super::*;
use axum::{extract::Query, routing::get, Json, Router};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

fn page(offset: u64, total: u64, rows: Vec<Value>) -> Value {
    json!({"MediaContainer":{"offset":offset,"size":rows.len(),"totalSize":total,"Metadata":rows}})
}

fn offset(query: &HashMap<String, String>) -> u64 {
    assert_eq!(query["X-Plex-Container-Size"], "50");
    query["X-Plex-Container-Start"].parse().unwrap()
}

#[tokio::test]
async fn large_catalogue_yields_history_before_completion_and_resumes_after_failure() {
    let dir = std::env::temp_dir().join(format!(
        "global-fair-{}-{}",
        std::process::id(),
        crate::security::session::now()
    ));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let catalogue = Arc::new(Mutex::new(Vec::new()));
    let history = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route(
            "/",
            get(|| async { Json(json!({"MediaContainer":{"machineIdentifier":"fair-fixture"}})) }),
        )
        .route(
            "/library/sections",
            get(|| async {
                Json(json!({"MediaContainer":{"size":1,"Directory":[{"key":"7","type":"movie"}]}}))
            }),
        )
        .route(
            "/library/sections/7/all",
            get({
                let catalogue = catalogue.clone();
                move |Query(query): Query<HashMap<String, String>>| async move {
                    let start = offset(&query);
                    catalogue.lock().unwrap().push(start);
                    let rows = (start..(start + PAGE).min(1200))
                        .map(|id| json!({"ratingKey":id+1,"type":"movie","title":"Sample"}))
                        .collect();
                    Json(page(start, 1200, rows))
                }
            }),
        )
        .route(
            "/status/sessions/history/all",
            get({
                let history = history.clone();
                move |Query(query): Query<HashMap<String, String>>| async move {
                    let start = offset(&query);
                    let fail = {
                        let mut calls = history.lock().unwrap();
                        let fail = start == 50 && !calls.contains(&50);
                        calls.push(start);
                        fail
                    };
                    if fail {
                        return Json(json!({"MediaContainer":{"error":"private"}}));
                    }
                    let rows = (start..(start + PAGE).min(101))
                        .map(|id| {
                            json!({"ratingKey":id+1,"historyKey":id+1,"accountID":5,"viewedAt":id+100})
                        })
                        .collect();
                    Json(page(start, 101, rows))
                }
            }),
        );
    let (url, task) = crate::router_tests::test_server(app).await;
    let settings = super::super::RadarrSettings {
        url,
        api_key: "fixture-token".into(),
    };
    let mut prior = 0;
    for first in [true, false] {
        let c = crate::router_tests::test_state(&dir);
        *c.plex.write().await = Some(settings.clone());
        let result = report(
            c.clone(),
            json!({"mode":"watched","mostPopular":true}),
            false,
        )
        .await
        .unwrap();
        assert_eq!(result["scanFinished"], false);
        assert_eq!(result["catalogueScanFinished"], false);
        assert_eq!(result["interrupted"], first);
        assert_eq!(result["historyScanFinished"], !first);
        assert_eq!(result["coverage"], "partial");
        assert!(!result["items"].as_array().unwrap().is_empty());
        assert_eq!(result["observedHistoryRows"], if first { 50 } else { 101 });
        let calls = catalogue.lock().unwrap().len() + history.lock().unwrap().len();
        assert!(calls - prior <= STEPS);
        prior = calls;
        let negative = report(c, json!({"mode":"unwatched","advance":false}), false)
            .await
            .unwrap();
        assert_eq!(negative["items"], json!([]));
        assert_eq!(negative["absenceProvesUnwatched"], false);
        assert_eq!(
            catalogue.lock().unwrap().len() + history.lock().unwrap().len(),
            prior
        );
        assert!(!result.to_string().contains("fixture-token"));
    }
    assert_eq!(*history.lock().unwrap(), vec![0, 50, 50, 100]);

    // Changing the credential must not expose the previous index.
    let c = crate::router_tests::test_state(&dir);
    let mut changed = settings.clone();
    changed.api_key = "different-token".into();
    *c.plex.write().await = Some(changed);
    let result = report(c, json!({"mode":"all","advance":false}), false)
        .await
        .unwrap();
    assert_eq!(result["reason"], "indexNotStarted");
    assert_eq!(result["items"], json!([]));
    {
        let calls = catalogue.lock().unwrap();
        assert!(calls
            .iter()
            .copied()
            .eq((0..calls.len() as u64).map(|n| n * PAGE)));
    }
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[test]
fn legacy_active_cursor_is_preserved_when_history_is_scheduled() {
    let mut db = Connection::open_in_memory().unwrap();
    store::load(&mut db).unwrap();
    let old = json!({
        "generation":"legacy","tasks":[{"library":0,"kind":"history"},{"library":7,"kind":"movie"}],
        "previous":"legacy-fingerprint","offset":400,"total":1200,"started":1,"updated":2,
        "skipped":0,"uncertain":false,"events":0,"titles":400
    });
    db.execute("INSERT INTO progress VALUES(1,?)", [old.to_string()])
        .unwrap();
    let scan = store::load(&mut db).unwrap().unwrap();
    let index = scan.next_task(&[]).unwrap();
    assert_eq!(scan.tasks[index].kind.name(), "history");
    let event = json!({"ratingKey":1,"historyKey":1,"accountID":5,"viewedAt":100});
    let next = store::append(&mut db, scan, index, page(0, 1, vec![event]), "salt").unwrap();
    let restored = store::load(&mut db).unwrap().unwrap();
    assert!(restored == next);
    let movie = &restored.tasks[restored.next_task(&[]).unwrap()];
    assert_eq!(movie.cursor.offset, 400);
    assert_eq!(movie.cursor.total, Some(1200));
    assert_eq!(movie.cursor.previous.as_deref(), Some("legacy-fingerprint"));
}

#[tokio::test]
async fn global_index_isolates_server_and_selected_personal_account() {
    use std::sync::atomic::AtomicBool;

    let dir = std::env::temp_dir().join(format!(
        "global-isolation-{}-{}",
        std::process::id(),
        crate::security::session::now()
    ));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let changed = Arc::new(AtomicBool::new(false));
    let server = changed.clone();
    let app = Router::new()
        .route(
            "/",
            get(move || {
                let machine = if server.load(Ordering::SeqCst) {
                    "other-server"
                } else {
                    "original-server"
                };
                async move { Json(json!({"MediaContainer":{"machineIdentifier":machine}})) }
            }),
        )
        .route(
            "/library/sections",
            get(|| async {
                Json(json!({"MediaContainer":{"size":1,"Directory":[{"key":"7","type":"movie"}]}}))
            }),
        )
        .route(
            "/library/sections/7/all",
            get(|| async {
                let rows = vec![
                    json!({"ratingKey":1,"type":"movie","title":"First"}),
                    json!({"ratingKey":2,"type":"movie","title":"Second"}),
                ];
                Json(page(0, 2, rows))
            }),
        )
        .route(
            "/status/sessions/history/all",
            get(|| async {
                let rows = vec![
                    json!({"ratingKey":1,"historyKey":1,"accountID":5,"viewedAt":100}),
                    json!({"ratingKey":2,"historyKey":2,"accountID":6,"viewedAt":110}),
                ];
                Json(page(0, 2, rows))
            }),
        );
    let (url, task) = crate::router_tests::test_server(app).await;
    let c = crate::router_tests::test_state(&dir);
    *c.plex.write().await = Some(super::super::RadarrSettings {
        url,
        api_key: "fixture-token".into(),
    });
    let args = json!({"mode":"onlyMe"});
    assert!(report(c.clone(), args.clone(), false).await.is_none());
    let missing = report(c.clone(), args.clone(), true).await.unwrap();
    assert_eq!(missing["reason"], "personalIdentityUnavailable");

    for account in [5, 6] {
        let identity = serde_json::from_value(json!({"plexAccountId":account})).unwrap();
        let state = axum::extract::State(c.clone());
        let saved = crate::gateway::personal_identity::save(state, Json(identity))
            .await
            .unwrap();
        assert_eq!(saved.0.plex_id(), Some(account));
        let report = report(c.clone(), args.clone(), true).await.unwrap();
        assert_eq!(report["matched"], 1);
        assert_eq!(report["items"][0]["id"], account - 4);
        assert!(!report.to_string().contains("accountID"));
        assert!(!report.to_string().contains("fixture-token"));
    }
    changed.store(true, Ordering::SeqCst);
    let unavailable = report(c, json!({"mode":"all","advance":false}), false)
        .await
        .unwrap();
    assert_eq!(unavailable["reason"], "indexNotStarted");
    assert_eq!(unavailable["items"], json!([]));
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn large_scan_persists_each_page_and_reuses_the_completed_index() {
    const ROWS: u64 = 10_000;
    let dir = std::env::temp_dir().join(format!("global-volume-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let (settings, task, seen, _) = fixture(ROWS, ROWS / 2).await;
    let mut passes = 0;
    let mut requests = 0_u64;
    let started = std::time::Instant::now();
    loop {
        let c = crate::router_tests::test_state(&dir);
        *c.plex.write().await = Some(settings.clone());
        // A client repeating refresh must still finish the same generation.
        let result = report(c, json!({"mode":"unwatched","refresh":true}), false)
            .await
            .unwrap();
        assert_eq!(result["refreshCoalesced"], passes > 0);
        passes += 1;
        requests += result["pageRequests"].as_u64().unwrap();
        assert!(passes <= ROWS / PAGE);
        assert!(result["pageRequests"].as_u64().unwrap() <= LARGE_PASS_STEPS as u64);
        if result["scanFinished"] == true {
            assert_eq!(result["matched"], ROWS / 2);
            assert_eq!(result["absenceProvesUnwatched"], false);
            break;
        }
        assert_eq!(result["matchesPending"], true);
        assert_eq!(result["items"], json!([]));
        assert_eq!(result["pageBudget"], LARGE_PASS_STEPS);
    }
    let c = crate::router_tests::test_state(&dir);
    *c.plex.write().await = Some(settings);
    assert_eq!(requests, (ROWS + ROWS / 2) / PAGE);
    assert!(passes < requests.div_ceil(STEPS as u64));
    let identity = serde_json::from_value(json!({"plexAccountId":5})).unwrap();
    let state = axum::extract::State(c.clone());
    let _saved = crate::gateway::personal_identity::save(state, Json(identity))
        .await
        .unwrap();
    for (mode, count) in [
        ("all", ROWS),
        ("watched", ROWS / 2),
        ("unwatched", ROWS / 2),
        ("onlyMe", ROWS / 4),
        ("othersNotMe", ROWS / 4),
        ("notMe", ROWS * 3 / 4),
    ] {
        let result = report(c.clone(), json!({"mode":mode}), true).await.unwrap();
        assert_eq!(result["matched"], count);
        assert_eq!(result["matchCountComplete"], true);
        assert!(!result.to_string().contains("accountID"));
        if mode == "all" {
            assert_eq!(result["pageRequests"], 0);
        }
    }
    let elapsed = started.elapsed();
    eprintln!("Synthetic global scan: {requests} pages, {passes} passes, {elapsed:?}");
    let expected: Vec<_> = (0..ROWS).step_by(PAGE as usize).collect();
    assert_eq!(*seen.lock().unwrap(), expected);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

use std::sync::atomic::AtomicU64;

fn measured(data: Value, bytes: &AtomicU64) -> Json<Value> {
    let len = serde_json::to_vec(&data).unwrap().len();
    bytes.fetch_add(len as u64, Ordering::Relaxed);
    Json(data)
}

async fn fixture(
    films: u64,
    events: u64,
) -> (
    super::super::RadarrSettings,
    tokio::task::JoinHandle<()>,
    Arc<Mutex<Vec<u64>>>,
    Arc<AtomicU64>,
) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let calls = seen.clone();
    let bytes = Arc::new(AtomicU64::default());
    let counter = bytes.clone();
    let history = bytes.clone();
    let app = Router::new()
        .route(
            "/",
            get(|| async { Json(json!({"MediaContainer":{"machineIdentifier":"volume"}})) }),
        )
        .route(
            "/library/sections",
            get(|| async {
                Json(json!({"MediaContainer":{"size":1,"Directory":[{"key":"7","type":"movie"}]}}))
            }),
        )
        .route(
            "/library/sections/7/all",
            get(
                move |Query(query): Query<HashMap<String, String>>| async move {
                    let start = offset(&query);
                    calls.lock().unwrap().push(start);
                    let rows = (start..(start + PAGE).min(films))
                        .map(|n| json!({"ratingKey":n+1,"type":"movie","title":"Sample"}))
                        .collect();
                    measured(page(start, films, rows), &counter)
                },
            ),
        )
        .route(
            "/status/sessions/history/all",
            get(move |Query(query): Query<HashMap<String, String>>| {
                let counter = history.clone();
                async move {
                    let start = offset(&query);
                    let rows = (start..(start + PAGE).min(events))
                        .map(|n| {
                            json!({"ratingKey":n%(films/2)+1,"historyKey":n+1,
                                "accountID":5+n%2,"viewedAt":n+10})
                        })
                        .collect();
                    measured(page(start, events, rows), &counter)
                }
            }),
        );
    let (url, task) = crate::router_tests::test_server(app).await;
    let settings = super::super::RadarrSettings {
        url,
        api_key: "fixture-token".into(),
    };
    (settings, task, seen, bytes)
}

#[path = "global_benchmark.rs"]
mod benchmark;
