use super::*;
use axum::{
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

async fn fake_servers(
    invalid_receipt: bool,
) -> (String, tokio::task::JoinHandle<()>, Arc<AtomicUsize>) {
    let scans = Arc::new(AtomicUsize::new(0));
    let posts = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route(
            "/api/v3/history",
            get({
                let scans = scans.clone();
                move || {
                    let scans = scans.clone();
                    async move {
                        let mut items = vec![json!({
                            "id":1,"movieId":1,"sourceTitle":"Avant","eventType":"movieFolderImported","data":{"fileId":"12"},"date":"2026-12-02T15:00:00Z"
                        })];
                        if scans.fetch_add(1, Ordering::SeqCst) > 0 {
                            items.push(json!({
                                "id":2,"movieId":2,"sourceTitle":"Après","eventType":"movieFolderImported","data":{"fileId":"12"},"date":"2026-12-02T15:01:00Z"
                            }));
                        }
                        Json(json!({"records":items}))
                    }
                }
            }),
        )
        .route(
            "/api/v3/history/movie",
            get(|| async {
                Json(json!([
                    {"id":2,"movieId":2,"eventType":"downloadFolderImported","data":{"fileId":"12"}},
                    {"id":3,"movieId":2,"eventType":"movieFileDeleted","data":{"reason":"Upgrade"}},
                    {"id":4,"movieId":2,"eventType":"downloadFolderImported","data":{"fileId":"13"}}
                ]))
            }),
        )
        .route(
            "/api/v3/movie/2",
            get(|| async {
                Json(json!({
                    "id":2,"title":"Après","year":2020,
                    "overview":"épisode ".repeat(100),
                    "images":[{"coverType":"poster",
                        "remoteUrl":"https://image.tmdb.org/t/p/w500/demo.jpg"}]
                }))
            }),
        )
        .route(
            "/message",
            post({
                let posts = posts.clone();
                move |headers: HeaderMap, Json(body): Json<Value>| {
                    let posts = posts.clone();
                    async move {
                        if headers.get("x-gotify-key").and_then(|v| v.to_str().ok())
                            != Some("test-token")
                            || body["title"] != "Vision · Nouveau film"
                            || !body["message"]
                                .as_str()
                                .is_some_and(|s| {
                                    s.contains("Après (2020)")
                                        && s.contains("épisode…")
                                        && s.contains("![Affiche](https://image.tmdb.org/t/p/w342/demo.jpg)")
                                        && s.contains("[Affiche originale](https://image.tmdb.org/t/p/w500/demo.jpg)")
                                        && !s.contains("[![")
                                })
                            || body["priority"] != settings().priority
                            || body["extras"]["client::display"]["contentType"] != "text/markdown"
                        {
                            return (StatusCode::BAD_REQUEST, Json(json!({"id":0})));
                        }
                        posts.fetch_add(1, Ordering::SeqCst);
                        let id = if invalid_receipt { 0 } else { 42 };
                        (StatusCode::OK, Json(json!({"id":id})))
                    }
                }
            }),
        );
    let (base, task) = crate::router_tests::test_server(app).await;
    (base, task, posts)
}

pub(super) async fn configured_state(dir: &std::path::Path, base: &str) -> Shared {
    let state = crate::router_tests::test_state(dir);
    *state.settings.write().await = Some(crate::models::RadarrSettings {
        url: base.into(),
        api_key: "plex-token".into(),
    });
    *state.gotify.write().await = Some(crate::models::RadarrSettings {
        url: base.into(),
        api_key: "test-token".into(),
    });
    preferences_file(&state).save(&settings()).await.unwrap();
    state
}

pub(super) fn settings() -> NotificationPreferences {
    NotificationPreferences {
        enabled: true,
        delivery_enabled: true,
        delivery_enabled_since: 100,
        sources: crate::gotify::preferences::NotificationSources {
            radarr: true,
            ..Default::default()
        },
        source_activation: crate::gotify::preferences::SourceActivation {
            radarr: 100,
            ..Default::default()
        },
        ..NotificationPreferences::default()
    }
}

pub(super) fn test_dir(suffix: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "arrmanager-gotify-{suffix}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ))
}

#[tokio::test]
async fn confirmed_delivery_acknowledges_once_even_after_restart() {
    let dir = test_dir("confirmed");
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let (base, task, posts) = fake_servers(false).await;
    let state = configured_state(&dir, &base).await;
    arr::scan(&state, &settings()).await.unwrap();
    assert_eq!(posts.load(Ordering::SeqCst), 0);
    arr::scan(&state, &settings()).await.unwrap();
    arr::scan(&state, &settings()).await.unwrap();
    assert_eq!(posts.load(Ordering::SeqCst), 1);
    let ledger = arr::read_ledger(&state).await.unwrap();
    assert_eq!(
        ledger.records["radarr:2"].outcome,
        DeliveryOutcome::Confirmed
    );
    let summary = delivery_status(State(state.clone())).await.unwrap().0;
    assert_eq!(summary["confirmed"], 1);
    assert_eq!(summary["pending"], 0);
    assert!(!summary.to_string().contains("test-token"));
    assert!(!summary.to_string().contains("Après"));
    assert_eq!(summary["sources"]["radarr"], true);
    let restarted = configured_state(&dir, &base).await;
    arr::scan(&restarted, &settings()).await.unwrap();
    assert_eq!(posts.load(Ordering::SeqCst), 1);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn ambiguous_delivery_is_persisted_and_never_retried() {
    let dir = test_dir("uncertain");
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let (base, task, posts) = fake_servers(true).await;
    let state = configured_state(&dir, &base).await;
    arr::scan(&state, &settings()).await.unwrap();
    arr::scan(&state, &settings()).await.unwrap();
    let ledger = arr::read_ledger(&state).await.unwrap();
    assert_eq!(
        ledger.records["radarr:2"].outcome,
        DeliveryOutcome::Uncertain
    );
    let summary = delivery_status(State(state.clone())).await.unwrap().0;
    assert_eq!(summary["uncertain"], 1);
    assert_eq!(summary["confirmed"], 0);
    assert_eq!(summary["pending"], 0);
    let restarted = configured_state(&dir, &base).await;
    arr::scan(&restarted, &settings()).await.unwrap();
    assert_eq!(posts.load(Ordering::SeqCst), 1);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn interrupted_send_is_reported_uncertain_without_retry() {
    let dir = test_dir("interrupted");
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let (base, task, posts) = fake_servers(false).await;
    let state = configured_state(&dir, &base).await;
    arr::scan(&state, &settings()).await.unwrap();

    let item = recent_media::RecentItem {
        id: "radarr:2".into(),
        title: "Après".into(),
        kind: "movie".into(),
        added_at: 2,
    };
    let mut ledger = DeliveryLedger::default();
    ledger.plan_limited(std::slice::from_ref(&item), 1);
    ledger.mark(&[item], DeliveryOutcome::Sending);
    JsonFile::new(
        state
            .gotify_file
            .with_file_name("gotify-arr-delivery-ledger.json"),
    )
    .save(&ledger)
    .await
    .unwrap();

    let restarted = configured_state(&dir, &base).await;
    let status = delivery_status(State(restarted.clone())).await.unwrap().0;
    assert_eq!(status["sending"], 0);
    assert_eq!(status["uncertain"], 1);
    assert_eq!(posts.load(Ordering::SeqCst), 0);
    arr::scan(&restarted, &settings()).await.unwrap();
    assert_eq!(posts.load(Ordering::SeqCst), 0);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn unsent_new_movie_and_upgrade_are_coalesced() {
    let dir = test_dir("upgrade-routing");
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let scans = Arc::new(AtomicUsize::new(0));
    let history_reads = Arc::new(AtomicUsize::new(0));
    let titles = Arc::new(tokio::sync::Mutex::new(Vec::<String>::new()));
    let app = Router::new()
        .route(
            "/api/v3/history",
            get({
                let scans = scans.clone();
                move || {
                    let scans = scans.clone();
                    async move {
                        let mut events = vec![json!({
                            "id": 1, "movieId": 1, "eventType": "movieFolderImported",
                            "date": "2026-12-02T15:00:00Z", "data": {"fileId":"12"}
                        })];
                        if scans.fetch_add(1, Ordering::SeqCst) > 0 {
                            events.push(json!({
                                "id": 2, "movieId": 2, "eventType": "movieFolderImported",
                                "date": "2026-12-02T15:01:00Z", "data": {"fileId":"12"}
                            }));
                            events.push(json!({
                                "id": 4, "movieId": 2, "eventType": "movieFolderImported",
                                "date": "2026-12-02T15:02:00Z", "data": {"fileId":"13"}
                            }));
                        }
                        Json(json!({"records": events}))
                    }
                }
            }),
        )
        .route(
            "/api/v3/history/movie",
            get({
                let history_reads = history_reads.clone();
                move || {
                    let history_reads = history_reads.clone();
                    async move {
                        history_reads.fetch_add(1, Ordering::SeqCst);
                        Json(json!([
                            {"id":2,"movieId":2,"eventType":"downloadFolderImported","data":{"fileId":"12"}},
                            {"id":3,"movieId":2,"eventType":"movieFileDeleted","data":{"reason":"Upgrade"}},
                            {"id":4,"movieId":2,"eventType":"downloadFolderImported","data":{"fileId":"13"}}
                        ]))
                    }
                }
            }),
        )
        .route(
            "/message",
            post({
                let titles = titles.clone();
                move |Json(body): Json<Value>| {
                    let titles = titles.clone();
                    async move {
                        if let Some(title) = body["title"].as_str() {
                            titles.lock().await.push(title.to_owned());
                        }
                        Json(json!({"id": 42}))
                    }
                }
            }),
        );
    let (base, task) = crate::router_tests::test_server(app).await;
    let state = configured_state(&dir, &base).await;
    let mut prefs = settings();
    prefs.notify_upgrades = true;
    preferences_file(&state).save(&prefs).await.unwrap();
    arr::scan(&state, &prefs).await.unwrap();
    arr::scan(&state, &prefs).await.unwrap();
    assert_eq!(*titles.lock().await, vec!["Vision · Nouveau film"]);
    assert_eq!(history_reads.load(Ordering::SeqCst), 1);
    let ledger = arr::read_ledger(&state).await.unwrap();
    for id in ["radarr:2", "radarr:4"] {
        assert_eq!(ledger.records[id].outcome, DeliveryOutcome::Confirmed);
    }
    arr::scan(&state, &prefs).await.unwrap();
    assert_eq!(titles.lock().await.len(), 1);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
