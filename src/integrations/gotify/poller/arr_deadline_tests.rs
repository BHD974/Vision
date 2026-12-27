use super::*;
use axum::{routing::get, Json, Router};
use serde_json::json;
use tokio::time::{timeout, Instant};

#[tokio::test]
async fn a_stalled_file_does_not_consume_the_next_pass() {
    let app = Router::new()
        .route(
            "/api/v3/movie/1",
            get(|| async { std::future::pending::<Json<Value>>().await }),
        )
        .route(
            "/api/v3/movie/2",
            get(|| async { Json(json!({"id":2,"hasFile":true,"movieFileId":3})) }),
        )
        .route(
            "/api/v3/moviefile/3",
            get(|| async {
                Json(json!({"id":3,"movieId":2,"size":1,"mediaInfo":{"videoCodec":"AV1"}}))
            }),
        );
    let (base, task) = crate::router_tests::test_server(app).await;
    let state = crate::router_tests::test_state(&std::env::temp_dir());
    let settings = crate::models::RadarrSettings {
        url: base,
        api_key: "test-token".into(),
    };
    let client = ArrClient::new(&settings, state.network_policy)
        .await
        .unwrap();
    let mut queue = Queue::default();
    for id in 1..=2 {
        let entry = Pending {
            item: RecentItem {
                id: format!("radarr:{id}"),
                title: "Example".into(),
                kind: "movie".into(),
                added_at: id,
            },
            entity: (id, 0),
            series: None,
            timestamp: 100,
        };
        queue.entries.insert(id, entry);
    }
    let policy = serde_json::from_value(json!({
        "enabled":true,"codecs":["AV1"],"hours":1,"expiry":"warn"
    }))
    .unwrap();
    let mut ready = BTreeMap::from([(1, 1), (2, 2)]);
    let deadline = Instant::now() + Duration::from_secs(1);
    let pass = filter_until(&client, &mut queue, &mut ready, &policy, 200, deadline);
    let result = timeout(Duration::from_secs(2), pass).await.unwrap();
    assert_eq!(ready, BTreeMap::from([(2, 2)]));
    assert_eq!(queue.cursor, 2);
    assert!(!result[&2].warn);
    assert!(queue.entries.contains_key(&1));
    let mut ready = BTreeMap::from([(1, 1)]);
    let deadline = Instant::now() + Duration::from_millis(200);
    let pass = filter_until(&client, &mut queue, &mut ready, &policy, 3700, deadline);
    let result = timeout(Duration::from_secs(2), pass).await.unwrap();
    assert!(result[&1].warn);
    assert!(result[&1].file.is_none());

    // A stalled first wave must leave time for the final file in the same pass.
    for id in 2..=6 {
        let mut entry = queue.entries[&1].clone();
        entry.item.added_at = id;
        entry.item.id = format!("radarr:{id}");
        if id == 6 {
            entry.entity = (2, 0);
        }
        queue.entries.insert(id, entry);
    }
    queue.cursor = 0;
    let mut ready = (1..=6).map(|id| (id, id)).collect();
    let deadline = Instant::now() + Duration::from_secs(2);
    let pass = filter_until(&client, &mut queue, &mut ready, &policy, 200, deadline);
    let result = timeout(Duration::from_secs(3), pass).await.unwrap();
    task.abort();
    assert_eq!(ready, BTreeMap::from([(6, 6)]));
    assert!(!result[&6].warn);
}

#[tokio::test]
async fn a_full_slow_season_reaches_every_file_within_four_waves() {
    use axum::extract::Path;
    use std::sync::Arc;
    use tokio::sync::Barrier;

    let wave = Arc::new(Barrier::new(5));
    let app = Router::new()
        .route(
            "/api/v3/episode/:id",
            get(|Path(id): Path<u64>| async move {
                Json(json!({"id":id,"seriesId":1,"hasFile":true,"episodeFileId":id}))
            }),
        )
        .route(
            "/api/v3/episodefile/:id",
            get(move |Path(id): Path<u64>| {
                let wave = wave.clone();
                async move {
                    wave.wait().await;
                    Json(json!({"id":id,"seriesId":1,"size":1,"mediaInfo":{"videoCodec":"AV1"}}))
                }
            }),
        );
    let (base, task) = crate::router_tests::test_server(app).await;
    let state = crate::router_tests::test_state(&std::env::temp_dir());
    let settings = crate::models::RadarrSettings {
        url: base,
        api_key: "test-token".into(),
    };
    let client = ArrClient::new(&settings, state.network_policy)
        .await
        .unwrap();
    let mut queue = Queue::default();
    let mut ready = BTreeMap::new();
    for id in 1..=20 {
        let entry = Pending {
            item: RecentItem {
                id: format!("sonarr:{id}"),
                title: format!("Example\nSeason : 1\nEpisode : {id:02}"),
                kind: "episode".into(),
                added_at: id,
            },
            entity: (1, id),
            series: Some(1),
            timestamp: 100,
        };
        queue.entries.insert(id, entry);
        ready.insert(id, id);
    }
    let policy = serde_json::from_value(json!({
        "enabled":true,"codecs":["AV1"],"hours":1,"expiry":"wait","groupSeason":true
    }))
    .unwrap();
    let pass = filter(&client, &mut queue, &mut ready, &policy, 200);
    let updates = timeout(PASS_TIMEOUT, pass).await.unwrap();
    task.abort();
    assert_eq!(updates.len(), 20);
    assert_eq!(ready.len(), 20);
    for (id, update) in updates {
        assert_eq!(update.file.unwrap()["id"], id);
        assert!(!update.warn);
    }
}
