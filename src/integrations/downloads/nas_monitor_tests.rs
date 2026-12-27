use super::*;
use axum::routing::post;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[tokio::test]
async fn monitoring_is_opt_in_durable_and_bound_to_saved_connection() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let provider = Router::new().route(
        "/graphql",
        post(move || async move {
            counter.fetch_add(1, Ordering::SeqCst);
            Json(json!({"data":{"array":{"capacity":{"kilobytes":{"total":"100","free":"20"}}}}}))
        }),
    );
    let (url, task) = crate::router_tests::test_server(provider).await;
    let dir = std::env::temp_dir().join(format!("nas-monitor-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let connection: unraid::Connection =
        serde_json::from_value(json!({"url":url,"apiKey":"fixture-key"})).unwrap();
    unraid::SETTINGS.save(&c, &connection).await.unwrap();
    pass(&c, Source::Unraid, 1000).await.unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let input = Input {
        dsm: false,
        unraid: true,
        truenas: false,
        interval_seconds: 300,
        alerts: None,
    };
    assert!(save(
        State(c.clone()),
        Json(Input {
            interval_seconds: 299,
            ..input
        })
    )
    .await
    .is_err());
    let _ = save(State(c.clone()), Json(input)).await.unwrap();
    pass(&c, Source::Unraid, 1000).await.unwrap();
    pass(&c, Source::Unraid, 1001).await.unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let restarted = crate::router_tests::test_state(&dir);
    let report = status(State(restarted.clone())).await.unwrap().0;
    assert_eq!(report["unraid"]["report"]["state"], "measured");
    assert_eq!(report["unraid"]["nextDue"], 1300);
    assert_eq!(report["alerts"]["enabled"], false);
    assert_eq!(report["alerts"]["thresholdPercent"], 10);
    for threshold_percent in [0, 100] {
        assert!(save(
            State(restarted.clone()),
            Json(Input {
                alerts: Some(AlertPolicy {
                    enabled: true,
                    threshold_percent,
                }),
                ..input
            })
        )
        .await
        .is_err());
    }
    for enabled in [true, false] {
        let changed = save(
            State(restarted.clone()),
            Json(Input {
                alerts: Some(AlertPolicy {
                    enabled,
                    threshold_percent: 25,
                }),
                ..input
            }),
        )
        .await
        .unwrap()
        .0;
        assert_eq!(changed["alerts"]["enabled"], enabled);
        assert_eq!(changed["alerts"]["thresholdPercent"], 25);
        assert_eq!(changed["unraid"]["nextDue"], 1300);
        assert_eq!(changed["unraid"]["report"]["state"], "measured");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
    assert!(!report.to_string().contains("fixture-key"));
    assert!(!report.to_string().contains(&url));
    // Changing another source or the interval cannot start an extra provider read.
    let saved = json!({"url":"https://nas","username":"fixture","apiKey":"test"});
    truenas::SETTINGS.save(&restarted, &saved).await.unwrap();
    for (truenas, interval_seconds) in [(true, 300), (true, 600), (false, 300)] {
        let edit = Input {
            truenas,
            interval_seconds,
            ..input
        };
        let view = save(State(restarted.clone()), Json(edit)).await.unwrap().0;
        assert_eq!(view["unraid"]["nextDue"], 1000 + interval_seconds);
        assert_eq!(view["unraid"]["report"], report["unraid"]["report"]);
        pass(&restarted, Source::Unraid, 1299).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
    pass(&restarted, Source::Unraid, 1299).await.unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    unraid::SETTINGS
        .save(&restarted, &connection)
        .await
        .unwrap();
    pass(&restarted, Source::Unraid, 1300).await.unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let report = status(State(restarted.clone())).await.unwrap().0;
    assert_eq!(report["unraid"]["state"], "connectionChanged");
    assert!(report["unraid"]["report"].is_null());
    let _ = save(State(restarted.clone()), Json(input)).await.unwrap();
    pass(&restarted, Source::Unraid, 1300).await.unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let _ = save(
        State(restarted.clone()),
        Json(Input {
            unraid: false,
            ..input
        }),
    )
    .await
    .unwrap();
    pass(&restarted, Source::Unraid, 1600).await.unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn revoked_schedule_cannot_dispatch_a_reserved_read() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let provider = Router::new().route(
        "/graphql",
        post(move || async move {
            counter.fetch_add(1, Ordering::SeqCst);
            Json(json!({"data":{"array":{"capacity":{"kilobytes":{"total":"100","free":"20"}}}}}))
        }),
    );
    let (url, task) = crate::router_tests::test_server(provider).await;
    let dir = std::env::temp_dir().join(format!("nas-revoke-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let connection: unraid::Connection =
        serde_json::from_value(json!({"url":url,"apiKey":"fixture-key"})).unwrap();
    unraid::SETTINGS.save(&c, &connection).await.unwrap();
    let input = Input {
        dsm: false,
        unraid: true,
        truenas: false,
        interval_seconds: 300,
        alerts: None,
    };
    let _ = save(State(c.clone()), Json(input)).await.unwrap();
    let (revision, binding) = claim(&c, Source::Unraid, 1000).await.unwrap().unwrap();
    let _ = save(
        State(c.clone()),
        Json(Input {
            unraid: false,
            ..input
        }),
    )
    .await
    .unwrap();
    let result = unraid::scheduled_capacity(c.clone(), revision, binding.clone())
        .await
        .unwrap()
        .0;
    assert_eq!(result["state"], "changed");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let _ = save(State(c.clone()), Json(input)).await.unwrap();
    let result = unraid::scheduled_capacity(c.clone(), revision, binding)
        .await
        .unwrap()
        .0;
    assert_eq!(result["state"], "changed");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    pass(&c, Source::Unraid, 1000).await.unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn truenas_legacy_plan_is_off_and_rotation_invalidates_reserved_read() {
    let dir = std::env::temp_dir().join(format!("nas-rotation-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let mut legacy = serde_json::to_value(Plan::default()).unwrap();
    legacy.as_object_mut().unwrap().remove("truenas");
    let plan: Plan = serde_json::from_value(legacy).unwrap();
    assert!(plan.truenas.binding.is_none());
    let mut settings = json!({"url":"https://nas","username":"fixture","apiKey":"test"});
    truenas::SETTINGS.save(&c, &settings).await.unwrap();
    let input = Input {
        dsm: false,
        unraid: false,
        truenas: true,
        interval_seconds: 300,
        alerts: None,
    };
    let _ = save(State(c.clone()), Json(input)).await.unwrap();
    let (revision, binding) = claim(&c, Source::Truenas, 1000).await.unwrap().unwrap();
    settings["apiKey"] = json!("rotated");
    truenas::SETTINGS.save(&c, &settings).await.unwrap();
    let result = truenas::scheduled_capacity(c.clone(), revision, binding)
        .await
        .unwrap()
        .0;
    assert_eq!(result["state"], "changed");
    assert!(claim(&c, Source::Truenas, 1400).await.unwrap().is_none());
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
