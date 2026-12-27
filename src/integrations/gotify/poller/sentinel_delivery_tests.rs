use super::*;
use axum::{
    routing::{get, post},
    Router,
};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[tokio::test]
async fn sentinel_delivery_is_opt_in_and_deduplicated_after_restart() {
    for receipt in [42, 0] {
        let dir = super::arr_delivery_tests::test_dir(&format!("sentinel-{receipt}"));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let probes = Arc::new(AtomicUsize::new(0));
        let posts = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route(
                "/api/v3/system/status",
                get({
                    let probes = probes.clone();
                    move || {
                        let probes = probes.clone();
                        async move {
                            probes.fetch_add(1, Ordering::SeqCst);
                            Json(json!({
                                "appName":"Sonarr","version":"4.0.9.1000",
                                "appData":"private-path","branch":"private-branch"
                            }))
                        }
                    }
                }),
            )
            .route(
                "/message",
                post({
                    let posts = posts.clone();
                    move |Json(body): Json<Value>| {
                        let posts = posts.clone();
                        async move {
                            let text = body.to_string();
                            assert!(text.contains("Sentinel"));
                            assert!(text.contains("Sonarr"));
                            assert!(text.contains("4.0.9.1000") || text.contains("HTTP"));
                            assert!(!text.contains("private"));
                            posts.fetch_add(1, Ordering::SeqCst);
                            Json(json!({"id":receipt}))
                        }
                    }
                }),
            );
        let (url, task) = crate::router_tests::test_server(app).await;
        let prefs = NotificationPreferences {
            enabled: true,
            delivery_enabled: true,
            ..Default::default()
        };
        let configure = |state: Shared| {
            let url = url.clone();
            async move {
                *state.sonarr.write().await = Some(crate::models::RadarrSettings {
                    url: url.clone(),
                    api_key: "private-arr-key".into(),
                });
                *state.gotify.write().await = Some(crate::models::RadarrSettings {
                    url,
                    api_key: "private-gotify-key".into(),
                });
                state
            }
        };
        let state = configure(crate::router_tests::test_state(&dir)).await;
        preferences_file(&state).save(&prefs).await.unwrap();
        arr::scan(&state, &prefs).await.unwrap();
        assert_eq!(probes.load(Ordering::SeqCst), 0);
        assert_eq!(posts.load(Ordering::SeqCst), 0);

        let opted_in = NotificationPreferences {
            sentinel_alerts: true,
            delivery_enabled: false,
            ..prefs.clone()
        };
        preferences_file(&state).save(&opted_in).await.unwrap();
        arr::scan(&state, &opted_in).await.unwrap();
        assert_eq!(probes.load(Ordering::SeqCst), 0);
        assert_eq!(posts.load(Ordering::SeqCst), 0);

        let active = NotificationPreferences {
            delivery_enabled: true,
            ..opted_in
        };
        preferences_file(&state).save(&active).await.unwrap();
        let _ = arr::scan(&state, &active).await;
        // One version incident and one transport incident, each deduplicated.
        assert_eq!(posts.load(Ordering::SeqCst), 2);
        let _ = arr::scan(&state, &active).await;
        let restarted = configure(crate::router_tests::test_state(&dir)).await;
        let _ = arr::scan(&restarted, &active).await;
        assert_eq!(posts.load(Ordering::SeqCst), 2);
        task.abort();
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}

#[tokio::test]
async fn sentinel_unknown_is_not_recovery_and_diagnostics_are_read_only() {
    use axum::http::StatusCode;

    let dir = super::arr_delivery_tests::test_dir("sentinel-recovery");
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let mode = Arc::new(AtomicUsize::new(0));
    let posts = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route(
            "/api/v3/system/status",
            get({
                let mode = mode.clone();
                move || {
                    let mode = mode.clone();
                    async move {
                        match mode.load(Ordering::SeqCst) {
                            0 => (
                                StatusCode::OK,
                                Json(json!({"appName":"Sonarr","version":"4.0.9.1000"})),
                            ),
                            1 => (
                                StatusCode::OK,
                                Json(json!({"appName":"Radarr","version":"4.0.9.1000"})),
                            ),
                            2 => (
                                StatusCode::OK,
                                Json(json!({"appName":"Sonarr","version":"4.0.20.3014"})),
                            ),
                            _ => (StatusCode::SERVICE_UNAVAILABLE, Json(json!({}))),
                        }
                    }
                }
            }),
        )
        .route(
            "/message",
            post({
                let posts = posts.clone();
                move || {
                    let posts = posts.clone();
                    async move {
                        posts.fetch_add(1, Ordering::SeqCst);
                        Json(json!({"id":42}))
                    }
                }
            }),
        );
    let (url, task) = crate::router_tests::test_server(app).await;
    let state = super::arr_delivery_tests::configured_state(&dir, &url).await;
    *state.sonarr.write().await = state.settings.write().await.take();
    let prefs = NotificationPreferences {
        enabled: true,
        delivery_enabled: true,
        sentinel_alerts: true,
        ..Default::default()
    };
    preferences_file(&state).save(&prefs).await.unwrap();

    for (next, count) in [
        (0, 2),
        (1, 2),
        (0, 2),
        (2, 2),
        (0, 3),
        (3, 4),
        (1, 4),
        (3, 4),
        (2, 4),
        (3, 5),
    ] {
        mode.store(next, Ordering::SeqCst);
        sentinel::scan(&state, &prefs).await.unwrap();
        assert_eq!(posts.load(Ordering::SeqCst), count);
    }
    let path = dir.join("gotify-sentinel-incidents.json");
    let before = tokio::fs::read(&path).await.unwrap();
    let report = delivery_status(State(state.clone())).await.unwrap().0;
    assert_eq!(report["sentinel"]["available"], true);
    assert_eq!(report["sentinel"]["enabled"], true);
    assert_eq!(report["sentinel"]["serverAccepted"], 2);
    assert_eq!(report["sentinel"]["uncertain"], 0);
    assert_eq!(report["sentinel"]["readOnly"], true);
    assert_eq!(report["sentinel"]["deviceDeliveryVerified"], false);
    assert_eq!(report["confirmed"], 0);
    assert_eq!(tokio::fs::read(&path).await.unwrap(), before);
    assert_eq!(posts.load(Ordering::SeqCst), 5);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn sentinel_interrupted_and_corrupt_journal_never_trigger_retry() {
    let dir = super::arr_delivery_tests::test_dir("sentinel-journal");
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let posts = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route(
            "/api/v3/system/status",
            get(|| async { Json(json!({"appName":"Sonarr","version":"4.0.9.1000"})) }),
        )
        .route(
            "/message",
            post({
                let posts = posts.clone();
                move || {
                    let posts = posts.clone();
                    async move {
                        posts.fetch_add(1, Ordering::SeqCst);
                        Json(json!({"id":42}))
                    }
                }
            }),
        );
    let (url, task) = crate::router_tests::test_server(app).await;
    let state = super::arr_delivery_tests::configured_state(&dir, &url).await;
    *state.sonarr.write().await = state.settings.write().await.take();
    let prefs = NotificationPreferences {
        enabled: true,
        delivery_enabled: true,
        sentinel_alerts: true,
        ..Default::default()
    };
    preferences_file(&state).save(&prefs).await.unwrap();
    let path = dir.join("gotify-sentinel-incidents.json");
    let journal = json!({"Sonarr:version":{
        "signature":"4.0.9.1000:4.0.20.3014:GHSA-h393-v5hm-6h8f, GHSA-h5qx-5hjf-7c9r",
        "outcome":"sending"
    }});
    let original = serde_json::to_vec(&journal).unwrap();
    tokio::fs::write(&path, &original).await.unwrap();
    let report = delivery_status(State(state.clone())).await.unwrap().0;
    assert_eq!(report["sentinel"]["uncertain"], 1);
    assert!(!report.to_string().contains("GHSA-"));
    assert!(!report.to_string().contains("Sonarr:version"));
    assert_eq!(report["sentinel"]["serverAccepted"], 0);
    assert_eq!(tokio::fs::read(&path).await.unwrap(), original);
    sentinel::scan(&state, &prefs).await.unwrap();
    // The interrupted version receipt stays uncertain; only the new transport alert is sent.
    assert_eq!(posts.load(Ordering::SeqCst), 1);
    let persisted: Value = serde_json::from_slice(&tokio::fs::read(&path).await.unwrap()).unwrap();
    assert_eq!(persisted["Sonarr:version"]["outcome"], "uncertain");
    assert_eq!(persisted["Sonarr:transport"]["outcome"], "confirmed");

    tokio::fs::write(&path, b"{corrupt").await.unwrap();
    assert!(sentinel::scan(&state, &prefs).await.is_err());
    let report = delivery_status(State(state.clone())).await.unwrap().0;
    assert_eq!(report["sentinel"]["available"], false);
    assert!(report["sentinel"]["failed"].is_null());
    assert!(report["sentinel"]["pending"].is_null());
    assert!(report["sentinel"]["serverAccepted"].is_null());
    assert!(report["sentinel"]["uncertain"].is_null());
    assert_eq!(tokio::fs::read(&path).await.unwrap(), b"{corrupt");
    assert_eq!(posts.load(Ordering::SeqCst), 1);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn nas_capacity_alerts_use_local_fresh_evidence_and_deduplicate() {
    use crate::downloads::unraid;
    use sha2::{Digest, Sha256};

    let dir = super::arr_delivery_tests::test_dir("nas-capacity-alerts");
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let posts = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route(
        "/message",
        post({
            let posts = posts.clone();
            move |Json(body): Json<Value>| {
                let posts = posts.clone();
                async move {
                    assert!(body.to_string().contains("Unraid"));
                    assert!(body.to_string().contains("25"));
                    assert!(!body.to_string().contains("fixture-key"));
                    posts.fetch_add(1, Ordering::SeqCst);
                    Json(json!({"id":42}))
                }
            }
        }),
    );
    let (url, task) = crate::router_tests::test_server(app).await;
    let configure = |state: Shared| {
        let url = url.clone();
        async move {
            *state.gotify.write().await = Some(crate::models::RadarrSettings {
                url,
                api_key: "fixture-gotify".into(),
            });
            state
        }
    };
    let state = configure(crate::router_tests::test_state(&dir)).await;
    let connection: unraid::Connection =
        serde_json::from_value(json!({"url":"http://127.0.0.1:1","apiKey":"fixture-key"})).unwrap();
    unraid::SETTINGS.save(&state, &connection).await.unwrap();
    let bytes = tokio::fs::read(dir.join(unraid::SETTINGS.filename))
        .await
        .unwrap();
    let binding = crate::security::crypto::lower_hex(&Sha256::digest(bytes));
    let now = crate::now();
    let path = dir.join("nas-monitoring.json");
    let write = |free: &str, observed: u64, enabled: bool| {
        let report = json!({"revision":1,"intervalSeconds":300,
            "alerts":{"enabled":enabled,"thresholdPercent":25},
            "dsm":{"binding":null,"nextDue":0,"lastAttempt":null,"report":null},
            "unraid":{"binding":binding,"nextDue":observed+300,"lastAttempt":observed,
                "report":{"state":"measured","observedAt":observed,
                    "data":{"array":{"capacity":{"kilobytes":{"total":"100","free":free}}}}}}});
        std::fs::write(&path, serde_json::to_vec(&report).unwrap()).unwrap();
    };
    write("20", now, true);
    let prefs = NotificationPreferences {
        enabled: true,
        delivery_enabled: true,
        ..Default::default()
    };
    preferences_file(&state).save(&prefs).await.unwrap();
    sentinel::scan(&state, &prefs).await.unwrap();
    assert_eq!(posts.load(Ordering::SeqCst), 0);
    let active = NotificationPreferences {
        sentinel_alerts: true,
        ..prefs
    };
    preferences_file(&state).save(&active).await.unwrap();
    write("20", now, false);
    sentinel::scan(&state, &active).await.unwrap();
    assert_eq!(posts.load(Ordering::SeqCst), 0);
    write("20", now, true);
    sentinel::scan(&state, &active).await.unwrap();
    assert_eq!(posts.load(Ordering::SeqCst), 1);
    let restarted = configure(crate::router_tests::test_state(&dir)).await;
    sentinel::scan(&restarted, &active).await.unwrap();
    write("50", now.saturating_sub(1000), true);
    sentinel::scan(&restarted, &active).await.unwrap();
    write("20", now, true);
    sentinel::scan(&restarted, &active).await.unwrap();
    assert_eq!(posts.load(Ordering::SeqCst), 1);
    write("50", now, true);
    sentinel::scan(&restarted, &active).await.unwrap();
    write("20", now, true);
    sentinel::scan(&restarted, &active).await.unwrap();
    assert_eq!(posts.load(Ordering::SeqCst), 2);
    unraid::SETTINGS
        .save(&restarted, &connection)
        .await
        .unwrap();
    sentinel::scan(&restarted, &active).await.unwrap();
    assert_eq!(posts.load(Ordering::SeqCst), 2);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
