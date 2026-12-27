//! Loopback regressions for collector controls during provider I/O.
use super::*;
use axum::{routing::get, Router};
use std::sync::atomic::AtomicUsize;
use std::sync::Arc;
use tokio::sync::Notify;

#[tokio::test]
async fn throttled_inflight_page_keeps_retry_deadline_across_control_and_restart() {
    for cancel in [false, true] {
        let dir = std::env::temp_dir().join(format!(
            "global-control-throttle-{}-{cancel}",
            std::process::id()
        ));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let entered = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route(
                "/",
                get(|| async { Json(json!({"MediaContainer":{"machineIdentifier":"control"}})) }),
            )
            .route(
                "/library/sections",
                get(|| async {
                    Json(json!({"MediaContainer":{"size":1,"Directory":[{"key":"7","type":"movie"}]}}))
                }),
            )
            .fallback({
                let entered = entered.clone();
                let release = release.clone();
                let calls = calls.clone();
                move || {
                    let entered = entered.clone();
                    let release = release.clone();
                    let calls = calls.clone();
                    async move {
                        if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                            entered.notify_one();
                            release.notified().await;
                        }
                        (StatusCode::TOO_MANY_REQUESTS, [("retry-after", "900")])
                    }
                }
            });
        let (url, provider) = crate::router_tests::test_server(app).await;
        let settings = crate::models::RadarrSettings {
            url,
            api_key: "fixture-token".into(),
        };
        let c = crate::router_tests::test_state(&dir);
        *c.plex.write().await = Some(settings.clone());
        let start = || Command::Start {
            interval_seconds: 5,
            pages: 2,
        };
        let _ = configure(State(c.clone()), Json(start())).await.unwrap();
        let time = now();
        let control = async {
            tokio::time::timeout(Duration::from_secs(2), entered.notified())
                .await
                .unwrap();
            let command = if cancel {
                Command::Cancel
            } else {
                Command::Pause
            };
            let _ = configure(State(c.clone()), Json(command)).await.unwrap();
            release.notify_one();
        };
        let (pass, ()) = tokio::join!(tick(&c, time), control);
        pass.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let restarted = crate::router_tests::test_state(&dir);
        *restarted.plex.write().await = Some(settings);
        let stopped = status(State(restarted.clone())).await.unwrap().0;
        assert_eq!(
            stopped["phase"],
            if cancel { "cancelled" } else { "paused" }
        );
        let command = if cancel { start() } else { Command::Resume };
        let resumed = configure(State(restarted.clone()), Json(command))
            .await
            .unwrap()
            .0;
        assert_eq!(resumed["lastError"], "rateLimited");
        assert!(resumed["nextAtUnix"].as_u64().unwrap() >= time + 900);
        tick(&restarted, time + 60).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let result = indexed(restarted, json!({"mode":"watched"}), false)
            .await
            .unwrap();
        assert_eq!(result["reason"], "rateLimited");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        provider.abort();
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}

fn catalogue_page() -> Value {
    let rows: Vec<_> = (1..=PAGE)
        .map(|id| json!({"ratingKey":id,"type":"movie","title":"Synthetic"}))
        .collect();
    json!({"MediaContainer":{"offset":0,"size":PAGE,"totalSize":PAGE*2,"Metadata":rows}})
}

#[tokio::test]
async fn cancelled_pass_discards_inflight_page_and_never_requests_another() {
    for fail in [true, false] {
        let dir = std::env::temp_dir().join(format!(
            "global-control-cancel-{}-{fail}",
            std::process::id()
        ));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let entered = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route(
                "/",
                get(|| async { Json(json!({"MediaContainer":{"machineIdentifier":"cancel"}})) }),
            )
            .route(
                "/library/sections",
                get(|| async {
                    Json(json!({"MediaContainer":{"size":1,"Directory":[{"key":"7","type":"movie"}]}}))
                }),
            )
            .fallback({
                let entered = entered.clone();
                let release = release.clone();
                let calls = calls.clone();
                move || {
                    let entered = entered.clone();
                    let release = release.clone();
                    let calls = calls.clone();
                    async move {
                        if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                            entered.notify_one();
                            release.notified().await;
                        }
                        let code = if fail {
                            StatusCode::BAD_GATEWAY
                        } else {
                            StatusCode::OK
                        };
                        (code, Json(catalogue_page()))
                    }
                }
            });
        let (url, provider) = crate::router_tests::test_server(app).await;
        let c = crate::router_tests::test_state(&dir);
        *c.plex.write().await = Some(crate::models::RadarrSettings {
            url,
            api_key: "fixture-token".into(),
        });
        let _ = configure(
            State(c.clone()),
            Json(Command::Start {
                interval_seconds: 5,
                pages: 2,
            }),
        )
        .await
        .unwrap();
        let control = async {
            tokio::time::timeout(Duration::from_secs(2), entered.notified())
                .await
                .unwrap();
            let _ = configure(State(c.clone()), Json(Command::Cancel))
                .await
                .unwrap();
            release.notify_one();
        };
        let (pass, ()) = tokio::join!(tick(&c, now()), control);
        pass.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let stopped = status(State(c.clone())).await.unwrap().0;
        assert_eq!(stopped["phase"], "cancelled");
        let result = indexed(c, json!({"mode":"all"}), false).await.unwrap();
        assert_eq!(result["items"], json!([]));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        provider.abort();
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}

#[tokio::test]
async fn scheduled_pass_does_not_follow_replaced_plex_machine_after_restart() {
    use std::sync::atomic::AtomicBool;

    let dir = std::env::temp_dir().join(format!("global-machine-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let replaced = Arc::new(AtomicBool::new(false));
    let calls = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route(
            "/",
            get({
                let replaced = replaced.clone();
                move || {
                    let machine = if replaced.load(Ordering::SeqCst) {
                        "replacement"
                    } else {
                        "original"
                    };
                    async move { Json(json!({"MediaContainer":{"machineIdentifier":machine}})) }
                }
            }),
        )
        .route(
            "/library/sections",
            get(|| async {
                Json(json!({"MediaContainer":{"size":1,"Directory":[{"key":"7","type":"movie"}]}}))
            }),
        )
        .fallback({
            let calls = calls.clone();
            move || {
                let calls = calls.clone();
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    Json(catalogue_page())
                }
            }
        });
    let (url, provider) = crate::router_tests::test_server(app).await;
    let settings = crate::models::RadarrSettings {
        url,
        api_key: "fixture-token".into(),
    };
    let c = crate::router_tests::test_state(&dir);
    *c.plex.write().await = Some(settings.clone());
    let start = || Command::Start {
        interval_seconds: 5,
        pages: 1,
    };
    let _ = configure(State(c.clone()), Json(start())).await.unwrap();
    tick(&c, now()).await.unwrap();
    let first = status(State(c)).await.unwrap().0;
    assert_eq!(first["phase"], "scheduled");
    assert_eq!(first["progress"]["observedCatalogueRows"], PAGE);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    replaced.store(true, Ordering::SeqCst);
    let restarted = crate::router_tests::test_state(&dir);
    *restarted.plex.write().await = Some(settings);
    let due = first["nextAtUnix"].as_u64().unwrap();
    tick(&restarted, due).await.unwrap();
    let stopped = status(State(restarted.clone())).await.unwrap().0;
    assert_eq!(stopped["phase"], "disabled");
    assert!(stopped["progress"].is_null());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let _ = configure(State(restarted.clone()), Json(start()))
        .await
        .unwrap();
    tick(&restarted, due).await.unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    provider.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn acknowledged_cancel_cannot_be_followed_by_a_late_sqlite_reset() {
    let dir = std::env::temp_dir().join(format!("global-cancel-write-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let calls = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route(
            "/",
            get(|| async { Json(json!({"MediaContainer":{"machineIdentifier":"write-race"}})) }),
        )
        .route(
            "/library/sections",
            get({
                let entered = entered.clone();
                let release = release.clone();
                move || {
                    let entered = entered.clone();
                    let release = release.clone();
                    async move {
                        entered.notify_one();
                        release.notified().await;
                        Json(json!({"MediaContainer":{"size":1,"Directory":[{"key":"7","type":"movie"}]}}))
                    }
                }
            }),
        )
        .fallback({
            let calls = calls.clone();
            move || {
                let calls = calls.clone();
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    Json(catalogue_page())
                }
            }
        });
    let (url, provider) = crate::router_tests::test_server(app).await;
    let c = crate::router_tests::test_state(&dir);
    let key = digest_token(&format!("write-race\0{url}\0fixture-token"));
    *c.plex.write().await = Some(crate::models::RadarrSettings {
        url,
        api_key: "fixture-token".into(),
    });
    let _ = configure(
        State(c.clone()),
        Json(Command::Start {
            interval_seconds: 5,
            pages: 1,
        }),
    )
    .await
    .unwrap();
    let worker = {
        let c = c.clone();
        tokio::spawn(async move { tick(&c, now()).await.unwrap() })
    };
    tokio::time::timeout(Duration::from_secs(2), entered.notified())
        .await
        .unwrap();
    // The worker has created the schema but cannot commit the initial scan.
    let mut db = Connection::open(c.gateway.playback_path(&key)).unwrap();
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    assert!(store::progress(&tx).unwrap().is_none());
    release.notify_one();
    tokio::time::sleep(Duration::from_millis(150)).await;
    let mut cancel = {
        let c = c.clone();
        tokio::spawn(async move { configure(State(c), Json(Command::Cancel)).await.unwrap() })
    };
    let early = tokio::time::timeout(Duration::from_millis(150), &mut cancel).await;
    let before = store::progress(&tx).unwrap();
    tx.rollback().unwrap();
    let early_ack = early.is_ok();
    let stopped = match early {
        Ok(result) => result.unwrap(),
        Err(_) => cancel.await.unwrap(),
    };
    assert_eq!(stopped.0["phase"], "cancelled");
    worker.await.unwrap();
    let after = store::progress(&db).unwrap();
    if early_ack {
        assert!(
            before == after,
            "SQLite changed after cancellation acknowledgement"
        );
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    provider.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
