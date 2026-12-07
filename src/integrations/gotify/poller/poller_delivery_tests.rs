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
            "/library/recentlyAdded",
            get({
                let scans = scans.clone();
                move || {
                    let scans = scans.clone();
                    async move {
                        let mut items = vec![json!({
                            "ratingKey":"1","title":"Avant","type":"movie","addedAt":100
                        })];
                        if scans.fetch_add(1, Ordering::SeqCst) > 0 {
                            items.push(json!({
                                "ratingKey":"2","title":"Après","type":"movie","addedAt":101
                            }));
                        }
                        Json(json!({"MediaContainer":{"Metadata":items}}))
                    }
                }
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
                            || body["title"] != "Vision · Nouveau média Plex"
                            || !body["message"]
                                .as_str()
                                .is_some_and(|s| s.contains("Après"))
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

async fn configured_state(dir: &std::path::Path, base: &str) -> Shared {
    let state = crate::router_tests::test_state(dir);
    *state.plex.write().await = Some(crate::models::RadarrSettings {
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

fn settings() -> NotificationPreferences {
    NotificationPreferences {
        enabled: true,
        delivery_enabled: true,
        delivery_enabled_since: 100,
        ..NotificationPreferences::default()
    }
}

fn test_dir(suffix: &str) -> std::path::PathBuf {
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
async fn monitoring_only_does_not_mask_future_additions() {
    let dir = test_dir("monitoring-only");
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let (base, task, posts) = fake_servers(false).await;
    let state = configured_state(&dir, &base).await;
    let monitor = NotificationPreferences {
        enabled: true,
        delivery_enabled: false,
        ..settings()
    };
    scan_once(&state, &monitor).await.unwrap();
    scan_once(&state, &monitor).await.unwrap();
    assert!(delivery_file(&state)
        .load_or_default()
        .await
        .unwrap()
        .records
        .is_empty());
    assert_eq!(posts.load(Ordering::SeqCst), 0);

    scan_once(&state, &settings()).await.unwrap();
    let ledger = delivery_file(&state).load_or_default().await.unwrap();
    assert_eq!(ledger.records["2"].outcome, DeliveryOutcome::Confirmed);
    assert_eq!(posts.load(Ordering::SeqCst), 1);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn stale_scan_cannot_send_after_settings_revision_changes() {
    let dir = test_dir("settings-race");
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let (base, task, posts) = fake_servers(false).await;
    let state = configured_state(&dir, &base).await;
    let original = settings();
    scan_once(&state, &original).await.unwrap();

    let changed = NotificationPreferences {
        delivery_revision: original.delivery_revision + 1,
        ..original.clone()
    };
    preferences_file(&state).save(&changed).await.unwrap();
    scan_once(&state, &original).await.unwrap();

    let ledger = delivery_file(&state).load_or_default().await.unwrap();
    assert_eq!(ledger.records["2"].outcome, DeliveryOutcome::Failed);
    assert_eq!(posts.load(Ordering::SeqCst), 0);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn individual_notifications_are_sent_for_all_new_items_in_one_poll() {
    let dir = test_dir("ungrouped-multiple");
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let scans = Arc::new(AtomicUsize::new(0));
    let titles = Arc::new(tokio::sync::Mutex::new(Vec::<String>::new()));
    let app = Router::new()
        .route("/library/recentlyAdded", get({
            let scans = scans.clone();
            move || {
                let scans = scans.clone();
                async move {
                    let mut items = vec![json!({
                        "ratingKey":"1","title":"Avant","type":"movie","addedAt":100
                    })];
                    if scans.fetch_add(1, Ordering::SeqCst) > 0 {
                        items.push(json!({"ratingKey":"2","title":"Film ajouté","type":"movie","addedAt":101}));
                        items.push(json!({"ratingKey":"3","title":"Épisode ajouté","type":"episode","addedAt":102}));
                    }
                    Json(json!({"MediaContainer":{"Metadata":items}}))
                }
            }
        }))
        .route("/message", post({
            let titles = titles.clone();
            move |headers: HeaderMap, Json(body): Json<Value>| {
                let titles = titles.clone();
                async move {
                    if headers.get("x-gotify-key").and_then(|v| v.to_str().ok()) != Some("test-token") {
                        return (StatusCode::BAD_REQUEST, Json(json!({"id":0})));
                    }
                    if let Some(message) = body["message"].as_str() {
                        titles.lock().await.push(message.to_string());
                    }
                    (StatusCode::OK, Json(json!({"id":42})))
                }
            }
        }));
    let (base, server) = crate::router_tests::test_server(app).await;
    let state = configured_state(&dir, &base).await;
    let prefs = settings();
    assert!(!prefs.group_notifications);
    scan_once(&state, &prefs).await.unwrap();
    scan_once(&state, &prefs).await.unwrap();
    scan_once(&state, &prefs).await.unwrap();
    let sent = titles.lock().await;
    assert_eq!(sent.len(), 2);
    assert!(sent.iter().any(|message| message.contains("Film ajouté")));
    assert!(sent
        .iter()
        .any(|message| message.contains("Épisode ajouté")));
    assert!(sent
        .iter()
        .all(|message| !message.contains("Film ajouté") || !message.contains("Épisode ajouté")));
    drop(sent);
    let ledger = delivery_file(&state).load_or_default().await.unwrap();
    assert_eq!(ledger.records["2"].outcome, DeliveryOutcome::Confirmed);
    assert_eq!(ledger.records["3"].outcome, DeliveryOutcome::Confirmed);
    server.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
