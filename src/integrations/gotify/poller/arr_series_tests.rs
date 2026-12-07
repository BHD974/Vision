use super::super::arr;
use super::arr_delivery_tests::{configured_state, settings, test_dir};
use super::*;
use axum::{
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

async fn exercise_series_type(
    series_id: u64,
    response_id: u64,
    series_type: &str,
    expected_title: Option<&str>,
    fail_first_lookup: bool,
) {
    let dir = test_dir("sonarr-type");
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let scans = Arc::new(AtomicUsize::new(0));
    let titles = Arc::new(tokio::sync::Mutex::new(Vec::<String>::new()));
    let type_value = series_type.to_owned();
    let lookups = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route(
            "/api/v3/history",
            get({
                let scans = scans.clone();
                move |axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>| {
                    let scans = scans.clone();
                    async move {
                        if let Some(episode) = query.get("episodeId") {
                            assert_eq!(episode, "11");
                            return Json(json!({"records":[
                                {"id":2,"seriesId":series_id,"episodeId":11,"eventType":"downloadFolderImported","data":{"fileId":"12"}}
                            ]}));
                        }
                        let mut events = vec![json!({
                            "id": 1, "seriesId": series_id, "episodeId": 10,
                            "downloadId": "first", "eventType": "downloadFolderImported",
                            "date": "2026-12-02T15:00:00Z", "data": {"fileId":"12"}
                        })];
                        if scans.fetch_add(1, Ordering::SeqCst) > 0 {
                            events.push(json!({
                                "id": 2, "seriesId": series_id, "episodeId": 11,
                                "downloadId": "second", "sourceTitle": "Episode 11",
                                "eventType": "downloadFolderImported",
                                "date": "2026-12-02T15:01:00Z", "data": {"fileId":"12"}
                            }));
                        }
                        events
                            .sort_by_key(|event| std::cmp::Reverse(event["id"].as_u64().unwrap()));
                        Json(json!({"records": events}))
                    }
                }
            }),
        )
        .route(
            "/api/v3/series/:id",
            get({
                let type_value = type_value.clone();
                let lookups = lookups.clone();
                move || {
                    let type_value = type_value.clone();
                    let lookups = lookups.clone();
                    async move {
                        let status =
                            if lookups.fetch_add(1, Ordering::SeqCst) == 0 && fail_first_lookup {
                                axum::http::StatusCode::SERVICE_UNAVAILABLE
                            } else {
                                axum::http::StatusCode::OK
                            };
                        (
                            status,
                            Json(json!({"id": response_id, "seriesType": type_value})),
                        )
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
    *state.sonarr.write().await = Some(crate::models::RadarrSettings {
        url: base,
        api_key: "test-sonarr".into(),
    });
    let mut prefs = settings();
    prefs.sources.radarr = false;
    prefs.sources.sonarr = true;
    prefs.source_activation.radarr = 0;
    prefs.source_activation.sonarr = 100;
    preferences_file(&state).save(&prefs).await.unwrap();
    arr::scan(&state, &prefs).await.unwrap();
    let baseline = arr::read_baselines(&state, &prefs).await.unwrap();
    assert!(baseline.sonarr);
    assert_eq!(baseline.cursors["sonarr"], 1);
    let mut reactivated = prefs.clone();
    reactivated.source_activation.sonarr += 1;
    let stale = arr::read_baselines(&state, &reactivated).await.unwrap();
    assert!(!stale.sonarr);
    assert!(stale.cursors["sonarr"].is_null());
    assert!(titles.lock().await.is_empty());
    arr::scan(&state, &prefs).await.unwrap();
    if fail_first_lookup {
        assert!(titles.lock().await.is_empty());
    }
    arr::scan(&state, &prefs).await.unwrap();
    arr::scan(&state, &prefs).await.unwrap();
    let actual = titles.lock().await.clone();
    match expected_title {
        Some(title) => assert_eq!(actual, vec![title.to_owned()]),
        None => assert!(actual.is_empty()),
    }
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn sonarr_anime_import_emits_anime_notification_only() {
    exercise_series_type(7, 7, "anime", Some("Vision · Nouvel épisode anime"), false).await;
}

#[tokio::test]
async fn sonarr_standard_import_emits_standard_notification_only() {
    exercise_series_type(7, 7, "standard", Some("Vision · Nouvel épisode"), false).await;
}

#[tokio::test]
async fn sonarr_unknown_type_is_silent() {
    exercise_series_type(7, 7, "unknown", None, false).await;
}

#[tokio::test]
async fn sonarr_mismatched_series_identifier_is_silent() {
    exercise_series_type(7, 8, "anime", None, false).await;
}

#[tokio::test]
async fn sonarr_daily_import_emits_standard_notification() {
    exercise_series_type(7, 7, "daily", Some("Vision · Nouvel épisode"), false).await;
}

#[tokio::test]
async fn sonarr_recovers_after_temporary_series_lookup_failure() {
    exercise_series_type(7, 7, "anime", Some("Vision · Nouvel épisode anime"), true).await;
}
