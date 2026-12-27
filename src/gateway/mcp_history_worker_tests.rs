use super::*;

#[tokio::test]
async fn background_pass_enriches_only_the_selected_account_and_reuses_the_cache() {
    use axum::{routing::get, Json, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let dir = std::env::temp_dir().join(format!("personal-pass-{}", std::process::id()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let pages = Arc::new(AtomicUsize::new(0));
    let calls = pages.clone();
    let app = Router::new()
        .route(
            "/status/sessions/history/all",
            get(move || async move {
                calls.fetch_add(1, Ordering::SeqCst);
                let rows = json!([
                    {"ratingKey":4,"type":"episode","accountID":7,"title":"Episode",
                        "historyKey":1,"viewedAt":100},
                    {"ratingKey":5,"type":"episode","accountID":8,"title":"Private",
                        "historyKey":2,"viewedAt":100}
                ]);
                Json(json!({"MediaContainer":{"totalSize":2,"Metadata":rows}}))
            }),
        )
        .route(
            "/library/metadata/4",
            get(|| async {
                let row = json!({"ratingKey":4,"type":"episode","grandparentRatingKey":9});
                Json(json!({"MediaContainer":{"Metadata":[row]}}))
            }),
        )
        .route(
            "/library/metadata/9",
            get(|| async {
                let row = json!({"ratingKey":9,"type":"show","Genre":[{"tag":"Drama"}]});
                Json(json!({"MediaContainer":{"Metadata":[row]}}))
            }),
        );
    let (url, provider) = crate::router_tests::test_server(app).await;
    let settings = crate::models::RadarrSettings {
        url,
        api_key: "fixture".into(),
    };
    let c = crate::router_tests::test_state(&dir);
    *c.plex.write().await = Some(settings.clone());
    let identity = serde_json::from_value(json!({"plexAccountId":7})).unwrap();
    let _ = crate::gateway::personal_identity::save(State(c.clone()), Json(identity))
        .await
        .unwrap();
    collect_pass(&c, 1).await;
    let restarted = crate::router_tests::test_state(&dir);
    *restarted.plex.write().await = Some(settings);
    collect_pass(&restarted, 1).await;
    assert_eq!(pages.load(Ordering::SeqCst), 2);
    provider.abort();
    for genre in ["Drame", "Drama"] {
        let args = parse(json!({"source":"plex","group":true,"genre":genre})).unwrap();
        let data = read_history(restarted.clone(), args).await;
        assert_eq!(data["personalEventsConsidered"], 1);
        assert_eq!(data["matchedResults"], 1);
        assert_eq!(data["items"][0]["kind"], "series");
        assert_eq!(data["items"][0]["playEvents"], 1);
        assert!(!data.to_string().contains("Private"));
    }
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn stale_personal_profile_stops_before_provider_access() {
    use axum::{routing::get, Json, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let dir = std::env::temp_dir().join(format!("personal-stale-pass-{}", std::process::id()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let identity = serde_json::from_value(json!({"plexAccountId":7})).unwrap();
    let _ = crate::gateway::personal_identity::save(State(c.clone()), Json(identity))
        .await
        .unwrap();
    let profile = IdentitySnapshot::capture(&c).await.unwrap();
    let pages = Arc::new(AtomicUsize::new(0));
    let calls = pages.clone();
    let app = Router::new().route(
        "/status/sessions/history/all",
        get(move || async move {
            calls.fetch_add(1, Ordering::SeqCst);
            Json(json!({"MediaContainer":{"totalSize":0,"Metadata":[]}}))
        }),
    );
    let (url, provider) = crate::router_tests::test_server(app).await;
    *c.plex.write().await = Some(crate::models::RadarrSettings {
        url,
        api_key: "fixture".into(),
    });
    let other = serde_json::from_value(json!({"plexAccountId":8})).unwrap();
    let _ = crate::gateway::personal_identity::save(State(c.clone()), Json(other))
        .await
        .unwrap();
    let args = parse(json!({"source":"plex","pages":4,"resume":true})).unwrap();
    let data = scan::read(&c, &args, &profile).await;
    assert_eq!(data["reason"], "identityChanged");
    assert_eq!(pages.load(Ordering::SeqCst), 0);
    assert!(!dir.join("personal-plex-index.json").exists());
    provider.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn wrong_provider_offset_keeps_the_last_committed_resume_position() {
    use axum::{extract::RawQuery, routing::get, Json, Router};

    let dir = std::env::temp_dir().join(format!("personal-offset-{}", std::process::id()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let identity = serde_json::from_value(json!({"plexAccountId":7})).unwrap();
    let _ = crate::gateway::personal_identity::save(State(c.clone()), Json(identity))
        .await
        .unwrap();
    let app = Router::new().route(
        "/status/sessions/history/all",
        get(|RawQuery(query): RawQuery| async move {
            let query = query.unwrap_or_default();
            let first = query.contains("X-Plex-Container-Start=0&");
            let count = if first { 50 } else { 1 };
            let rows: Vec<_> = (0..count)
                .map(|id| json!({"ratingKey":id + 1,"type":"movie","accountID":7}))
                .collect();
            Json(json!({"MediaContainer":{
                "offset":0,"size":count,"totalSize":51,"Metadata":rows
            }}))
        }),
    );
    let (url, provider) = crate::router_tests::test_server(app).await;
    *c.plex.write().await = Some(crate::models::RadarrSettings {
        url,
        api_key: "fixture".into(),
    });
    let args = parse(json!({"source":"plex","pages":2})).unwrap();
    let data = read_history(c.clone(), args).await;
    assert_eq!(data["pagesRead"], 1);
    assert_eq!(data["nextPage"], 1);
    assert_eq!(data["indexSaved"], true);
    assert_eq!(data["interrupted"], true);
    let args = parse(json!({"source":"plex","resume":true})).unwrap();
    let data = read_history(c, args).await;
    assert_eq!(data["pagesRead"], 0);
    assert_eq!(data["nextPage"], 1);
    assert_eq!(data["indexSaved"], false);
    assert_eq!(data["interrupted"], true);
    provider.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
