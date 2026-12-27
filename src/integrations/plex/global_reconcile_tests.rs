//! Bounded incremental reconciliation of a completed playback index.
use super::*;
use axum::{extract::Query, routing::get, Router};
use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

fn page(offset: u64, total: u64, rows: Vec<Value>) -> Value {
    json!({"MediaContainer":{"offset":offset,"size":rows.len(),"totalSize":total,"Metadata":rows}})
}

#[tokio::test]
async fn completed_schedule_collects_new_history_without_reset_or_full_replay() {
    let dir = std::env::temp_dir().join(format!("global-reconcile-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let total = Arc::new(AtomicU64::new(100));
    let history = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route(
            "/",
            get(|| async { Json(json!({"MediaContainer":{"machineIdentifier":"reconcile"}})) }),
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
                Json(page(
                    0,
                    2,
                    vec![
                        json!({"ratingKey":1,"type":"movie","title":"First"}),
                        json!({"ratingKey":2,"type":"movie","title":"Second"}),
                    ],
                ))
            }),
        )
        .route(
            "/status/sessions/history/all",
            get({
                let total = total.clone();
                let history = history.clone();
                move |Query(query): Query<HashMap<String, String>>| async move {
                    let start: u64 = query["X-Plex-Container-Start"].parse().unwrap();
                    let count = total.load(Ordering::SeqCst);
                    history.lock().unwrap().push(start);
                    let rows = (start..(start + PAGE).min(count))
                        .map(|id| {
                            json!({"ratingKey":if id < 100 {1} else {2},"historyKey":id+1,"accountID":5,"viewedAt":id+100})
                        })
                        .collect();
                    Json(page(start, count, rows))
                }
            }),
        );
    let (url, provider) = crate::router_tests::test_server(app).await;
    let settings = crate::models::RadarrSettings {
        url,
        api_key: "fixture-token".into(),
    };
    let c = crate::router_tests::test_state(&dir);
    *c.plex.write().await = Some(settings.clone());
    let _ = configure(
        State(c.clone()),
        Json(Command::Start {
            interval_seconds: 5,
            pages: 3,
        }),
    )
    .await
    .unwrap();
    tick(&c, now()).await.unwrap();
    let done = status(State(c.clone())).await.unwrap().0;
    assert_eq!(done["phase"], "finished");
    assert_eq!(done["progress"]["coverageComplete"], true);
    assert_eq!(*history.lock().unwrap(), vec![0, 50]);
    let first = indexed(c, json!({"mode":"watched"}), false).await.unwrap();
    assert_eq!(first["matched"], 1);

    // Reconciliation is autonomous, persists across restart and respects cadence.
    let due = done["nextAtUnix"]
        .as_u64()
        .expect("completed plan must have a next reconciliation deadline");
    total.store(101, Ordering::SeqCst);
    let restarted = crate::router_tests::test_state(&dir);
    *restarted.plex.write().await = Some(settings);
    tick(&restarted, due - 1).await.unwrap();
    assert_eq!(*history.lock().unwrap(), vec![0, 50]);
    let old = indexed(restarted.clone(), json!({"mode":"watched"}), false)
        .await
        .unwrap();
    assert_eq!(old["matched"], 1);
    let mut time = due;
    for _ in 0..4 {
        tick(&restarted, time).await.unwrap();
        let data = status(State(restarted.clone())).await.unwrap().0;
        if data["phase"] == "finished" {
            break;
        }
        time = data["nextAtUnix"].as_u64().unwrap();
    }
    let fresh = indexed(restarted.clone(), json!({"mode":"watched"}), false)
        .await
        .unwrap();
    assert_eq!(fresh["matched"], 2);
    assert_eq!(fresh["observedHistoryRows"], 101);
    assert_eq!(fresh["observedCatalogueRows"], 2);
    assert_eq!(fresh["pageRequests"], 0);
    let calls = history.lock().unwrap().clone();
    assert!(calls.len() > 2);
    assert!(calls[2..].iter().all(|offset| *offset >= PAGE));
    assert!(calls.len() <= 5);
    let due = status(State(restarted.clone())).await.unwrap().0["nextAtUnix"]
        .as_u64()
        .unwrap();
    total.store(20, Ordering::SeqCst);
    tick(&restarted, due).await.unwrap();
    let failed = status(State(restarted.clone())).await.unwrap().0;
    assert_eq!(failed["phase"], "failed");
    assert_eq!(failed["lastError"], "historyBoundaryChanged");
    let retained = indexed(restarted.clone(), json!({"mode":"watched"}), false)
        .await
        .unwrap();
    assert_eq!(retained["matched"], 2);
    assert_eq!(retained["observedHistoryRows"], 101);
    assert_eq!(retained["coverageComplete"], false);
    assert_eq!(retained["queryCoverageComplete"], false);
    let stopped_calls = history.lock().unwrap().clone();
    assert_eq!(stopped_calls.len(), calls.len() + 1);
    tick(&restarted, due + 86_400).await.unwrap();
    assert_eq!(*history.lock().unwrap(), stopped_calls);
    let _ = configure(State(restarted.clone()), Json(Command::Resume))
        .await
        .unwrap();
    let _ = configure(State(restarted.clone()), Json(Command::Cancel))
        .await
        .unwrap();
    tick(&restarted, due + 172_800).await.unwrap();
    assert_eq!(*history.lock().unwrap(), stopped_calls);

    // An explicit restart after repair checks the old boundary before new rows.
    total.store(102, Ordering::SeqCst);
    let command = Command::Start {
        interval_seconds: 5,
        pages: 3,
    };
    let _ = configure(State(restarted.clone()), Json(command))
        .await
        .unwrap();
    tick(&restarted, due + 259_200).await.unwrap();
    let recovered = indexed(restarted, json!({"mode":"watched"}), false)
        .await
        .unwrap();
    assert_eq!(recovered["observedHistoryRows"], 102);
    assert_eq!(recovered["matched"], 2);
    assert_eq!(recovered["coverageComplete"], false);
    assert_eq!(recovered["queryCoverageComplete"], false);
    assert_eq!(&history.lock().unwrap()[stopped_calls.len()..], &[100, 101]);
    provider.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn changed_catalogue_is_reconciled_without_erasing_playback_evidence() {
    let dir = std::env::temp_dir().join(format!("global-catalogue-refresh-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let changed = Arc::new(AtomicU64::new(0));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route(
            "/",
            get(|| async {
                Json(json!({"MediaContainer":{"machineIdentifier":"catalogue-refresh"}}))
            }),
        )
        .route(
            "/library/sections",
            get({
                let changed = changed.clone();
                move || async move {
                    let mut libraries = vec![json!({"key":"7","type":"movie"})];
                    let phase = changed.load(Ordering::SeqCst);
                    if matches!(phase, 1 | 2 | 4) {
                        libraries.push(json!({"key":"8","type":"movie"}));
                    }
                    let size = libraries.len() + usize::from(phase == 2);
                    Json(json!({"MediaContainer":{"size":size,"Directory":libraries}}))
                }
            }),
        )
        .route(
            "/library/sections/7/all",
            get({
                let changed = changed.clone();
                let calls = calls.clone();
                move |Query(query): Query<HashMap<String, String>>| async move {
                    let start: u64 = query["X-Plex-Container-Start"].parse().unwrap();
                    calls.lock().unwrap().push((7, start));
                    let phase = changed.load(Ordering::SeqCst);
                    if phase == 3 {
                        return Json(page(start, 0, vec![]));
                    }
                    let title = if phase == 0 { "Original" } else { "Renamed" };
                    Json(page(
                        start,
                        1,
                        vec![json!({"ratingKey":1,"type":"movie","title":title})],
                    ))
                }
            }),
        )
        .route(
            "/library/sections/8/all",
            get({
                let calls = calls.clone();
                move |Query(query): Query<HashMap<String, String>>| async move {
                    let start: u64 = query["X-Plex-Container-Start"].parse().unwrap();
                    calls.lock().unwrap().push((8, start));
                    Json(page(
                        start,
                        1,
                        vec![json!({"ratingKey":2,"type":"movie","title":"Added"})],
                    ))
                }
            }),
        )
        .route(
            "/status/sessions/history/all",
            get(|| async {
                Json(page(
                    0,
                    1,
                    vec![json!({"ratingKey":1,"historyKey":1,"accountID":5,"viewedAt":100})],
                ))
            }),
        );
    let (url, provider) = crate::router_tests::test_server(app).await;
    let settings = crate::models::RadarrSettings {
        url,
        api_key: "fixture-token".into(),
    };
    let c = crate::router_tests::test_state(&dir);
    *c.plex.write().await = Some(settings.clone());
    let _ = configure(
        State(c.clone()),
        Json(Command::Start {
            interval_seconds: 5,
            pages: 1,
        }),
    )
    .await
    .unwrap();
    let mut time = now();
    for _ in 0..4 {
        tick(&c, time).await.unwrap();
        let data = status(State(c.clone())).await.unwrap().0;
        time = data["nextAtUnix"].as_u64().unwrap();
        if data["phase"] == "finished" {
            break;
        }
    }
    let initial = indexed(c.clone(), json!({"mode":"watched"}), false)
        .await
        .unwrap();
    assert_eq!(initial["matched"], 1);
    assert_eq!(initial["items"][0]["title"], "Original");
    assert_eq!(*calls.lock().unwrap(), vec![(7, 0)]);
    changed.store(1, Ordering::SeqCst);

    // A recent catalogue stays readable while history alone is reconciled.
    tick(&c, time).await.unwrap();
    let deferred = status(State(c.clone())).await.unwrap().0;
    assert_eq!(deferred["phase"], "finished");
    assert_eq!(*calls.lock().unwrap(), vec![(7, 0)]);
    let cached = indexed(c.clone(), json!({"mode":"watched"}), false)
        .await
        .unwrap();
    assert_eq!(cached["items"][0]["title"], "Original");
    assert_eq!(cached["coverageComplete"], false);
    time = deferred["nextAtUnix"].as_u64().unwrap() + reconcile::CATALOGUE_RECONCILE_SECONDS;

    // Every pass may restart independently; queries never drive the refresh.
    for _ in 0..12 {
        let restarted = crate::router_tests::test_state(&dir);
        *restarted.plex.write().await = Some(settings.clone());
        tick(&restarted, time).await.unwrap();
        let data = status(State(restarted.clone())).await.unwrap().0;
        assert!(data["progress"]["pageRequests"].as_u64().unwrap_or(0) <= 1);
        let watched = indexed(restarted, json!({"mode":"watched"}), false)
            .await
            .unwrap();
        assert_eq!(watched["matched"], 1);
        assert_eq!(watched["observedHistoryRows"], 1);
        time = data["nextAtUnix"].as_u64().unwrap();
        if calls.lock().unwrap().contains(&(8, 0)) {
            break;
        }
    }
    let result = indexed(c.clone(), json!({"mode":"all"}), false)
        .await
        .unwrap();
    assert_eq!(result["matched"], 2);
    assert_eq!(result["observedCatalogueRows"], 2);
    assert!(result["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == 1 && item["title"] == "Renamed"));
    assert!(result["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == 2 && item["title"] == "Added"));
    // An inconsistent inventory must not withdraw previous catalogue observations.
    changed.store(2, Ordering::SeqCst);
    time += reconcile::CATALOGUE_RECONCILE_SECONDS;
    tick(&c, time).await.unwrap();
    let failed = status(State(c.clone())).await.unwrap().0;
    assert_eq!(failed["phase"], "backoff");
    assert_eq!(failed["lastError"], "invalidSections");
    let retained = indexed(c.clone(), json!({"mode":"all"}), false)
        .await
        .unwrap();
    assert_eq!(retained["matched"], 2);

    // Library 8 disappears and library 7 is now explicitly empty.
    changed.store(3, Ordering::SeqCst);
    let time = failed["nextAtUnix"].as_u64().unwrap();
    tick(&c, time).await.unwrap();
    let pending = status(State(c.clone())).await.unwrap().0;
    assert_eq!(pending["phase"], "scheduled");
    let pending_read = indexed(c.clone(), json!({"mode":"all"}), false)
        .await
        .unwrap();
    assert_eq!(pending_read["matched"], 2);
    let restarted = crate::router_tests::test_state(&dir);
    *restarted.plex.write().await = Some(settings.clone());
    tick(&restarted, pending["nextAtUnix"].as_u64().unwrap())
        .await
        .unwrap();
    let done = status(State(restarted.clone())).await.unwrap().0;
    assert_eq!(done["phase"], "finished");
    let removed = indexed(restarted.clone(), json!({"mode":"all"}), false)
        .await
        .unwrap();
    assert_eq!(removed["matched"], 0);
    assert_eq!(removed["items"], json!([]));
    assert_eq!(removed["indexedHistoryObservations"], 1);
    assert_eq!(removed["observationsWithoutCatalogueMatch"], 1);
    assert_eq!(removed["coverageComplete"], false);

    // Returning media regain their known playback evidence, not a duplicate play.
    changed.store(4, Ordering::SeqCst);
    let mut time = done["nextAtUnix"].as_u64().unwrap() + reconcile::CATALOGUE_RECONCILE_SECONDS;
    for _ in 0..4 {
        tick(&restarted, time).await.unwrap();
        let data = status(State(restarted.clone())).await.unwrap().0;
        time = data["nextAtUnix"].as_u64().unwrap();
        if data["phase"] == "finished" {
            break;
        }
    }
    let returned = indexed(restarted.clone(), json!({"mode":"watched"}), false)
        .await
        .unwrap();
    assert_eq!(returned["matched"], 1);
    assert_eq!(returned["items"][0]["id"], 1);
    assert_eq!(returned["items"][0]["plays"], 1);
    assert_eq!(returned["indexedHistoryObservations"], 1);
    let _ = configure(State(restarted), Json(Command::Cancel))
        .await
        .unwrap();
    provider.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
