use super::*;

#[tokio::test]
async fn radarr_read_only_search_reports_movie_id_field_coverage() {
    let mock = Router::new()
        .route("/api/v3/movie/7", get(|| async { Json(json!({"id":7})) }))
        .route(
            "/api/v3/release",
            get(|| async {
                Json(json!([
                    {"guid":"matching","indexerId":1,"movieId":7,"title":"A"},
                    {"guid":"missing","indexerId":2,"title":"B"},
                    {"guid":"other","indexerId":3,"movieId":8,"title":"C"},
                    {"guid":"invalid","indexerId":4,"movieId":"bad","title":"D"}
                ]))
            }),
        );
    let (upstream, upstream_task) = test_server(mock).await;
    let state = test_state(std::path::Path::new("/unused-test-config"));
    *state.settings.write().await = Some(RadarrSettings {
        url: upstream,
        api_key: "mock-only".into(),
    });
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let (base, task) = test_server(build_router(state)).await;
    let result = reqwest::Client::new()
        .get(format!("{base}/api/radarr/movies/7/releases"))
        .header(header::COOKIE, cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(result.status(), StatusCode::OK);
    let body: Value = result.json().await.unwrap();
    assert_eq!(body["readOnly"], true);
    assert_eq!(body["total"], 4);
    assert_eq!(
        body["movieIdCoverage"],
        json!({"matching":1,"missing":1,"mismatched":1,"invalid":1})
    );
    assert!(body.get("apiKey").is_none());
    task.abort();
    upstream_task.abort();
}

#[tokio::test]
async fn radarr_grab_submits_only_fresh_mock_release() {
    let fresh = json!({"guid":"fresh","indexerId":1,"movieId":1,"title":"Fresh"});
    let release = fresh.clone();
    let submitted = Arc::new(tokio::sync::Mutex::new(Vec::<Value>::new()));
    let received = submitted.clone();
    let mock = Router::new()
        .route("/api/v3/movie/1", get(|| async { Json(json!({"id":1})) }))
        .route(
            "/api/v3/release",
            get(move || async move { Json(json!([release])) }).post(
                move |Json(body): Json<Value>| async move {
                    received.lock().await.push(body);
                    StatusCode::OK
                },
            ),
        );
    let (upstream, upstream_task) = test_server(mock).await;
    let state = test_state(std::path::Path::new("/unused-test-config"));
    *state.settings.write().await = Some(RadarrSettings {
        url: upstream,
        api_key: "mock-only".into(),
    });
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    for (guid, confirm, expected) in [
        ("fresh", false, StatusCode::BAD_REQUEST),
        ("stale", true, StatusCode::CONFLICT),
        ("fresh", true, StatusCode::OK),
    ] {
        let response = client
            .post(format!("{base}/api/radarr/movies/1/grab"))
            .header(header::ORIGIN, &base)
            .header(header::COOKIE, cookie)
            .json(&json!({"guid":guid,"indexer_id":1,"confirm":confirm,"title":"Fake"}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), expected);
    }
    assert_eq!(*submitted.lock().await, vec![fresh]);
    task.abort();
    upstream_task.abort();
}

#[tokio::test]
async fn sonarr_grab_characterizes_fresh_release_and_rejections() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let releases = Arc::new(tokio::sync::RwLock::new(Vec::<Value>::new()));
    let snapshots = releases.clone();
    let submitted = Arc::new(tokio::sync::Mutex::new(Vec::<Value>::new()));
    let received = submitted.clone();
    let searches = Arc::new(AtomicUsize::new(0));
    let searches_seen = searches.clone();
    let mock = Router::new()
        .route(
            "/api/v3/episode/20",
            get(|| async { Json(json!({"id":20,"seriesId":10,"seasonNumber":0})) }),
        )
        .route(
            "/api/v3/release",
            get(move || {
                let snapshots = snapshots.clone();
                let searches_seen = searches_seen.clone();
                async move {
                    searches_seen.fetch_add(1, Ordering::SeqCst);
                    Json(Value::Array(snapshots.read().await.clone()))
                }
            })
            .post(move |Json(body): Json<Value>| {
                let received = received.clone();
                async move {
                    received.lock().await.push(body);
                    StatusCode::OK
                }
            }),
        );
    let (upstream, upstream_task) = test_server(mock).await;
    let state = test_state(std::path::Path::new("/unused-test-config"));
    *state.sonarr.write().await = Some(RadarrSettings {
        url: upstream,
        api_key: "mock-only".into(),
    });
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    let fresh = json!({
        "guid":"fresh","indexerId":1,"seriesId":10,
        "episodeIds":[20],"title":"Fresh","seeders":12,"protocol":"torrent"
    });
    let cases = [
        (vec![], "fresh", StatusCode::CONFLICT),
        (
            vec![fresh.clone(), fresh.clone()],
            "fresh",
            StatusCode::CONFLICT,
        ),
        (
            vec![
                json!({"guid":"fresh","indexerId":1,"seriesId":10,"episodeIds":[20],
                     "title":"Zero","seeders":0,"protocol":"torrent"}),
            ],
            "fresh",
            StatusCode::CONFLICT,
        ),
        (
            vec![
                json!({"guid":"fresh","indexerId":1,"seriesId":11,"episodeIds":[20],
                     "title":"Wrong series"}),
            ],
            "fresh",
            StatusCode::CONFLICT,
        ),
        (
            vec![
                json!({"guid":"fresh","indexerId":1,"seriesId":10,"episodeIds":[21],
                     "title":"Wrong episode"}),
            ],
            "fresh",
            StatusCode::CONFLICT,
        ),
        (
            vec![json!({"guid":"fresh","indexerId":1,"title":"Unassociated special"})],
            "fresh",
            StatusCode::CONFLICT,
        ),
        (vec![fresh.clone()], "stale", StatusCode::CONFLICT),
        (vec![fresh.clone()], "fresh", StatusCode::OK),
    ];
    for (catalog, guid, expected) in cases {
        *releases.write().await = catalog;
        let response = client
            .post(format!("{base}/api/sonarr/series/10/episodes/20/grab"))
            .header(header::ORIGIN, &base)
            .header(header::COOKIE, cookie)
            .json(&json!({
                "guid":guid,"indexer_id":1,"confirm":true,
                "selection":{"title":"Fresh","indexer":null,"counterpart":false}
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), expected);
    }
    assert_eq!(searches.load(Ordering::SeqCst), 8);
    assert_eq!(*submitted.lock().await, vec![fresh]);
    task.abort();
    upstream_task.abort();
}

#[tokio::test]
async fn sonarr_season_search_waits_for_slow_indexers_and_remains_read_only() {
    use axum::extract::Query;
    use std::collections::HashMap;
    use std::time::Duration;

    let mock = Router::new()
        .route(
            "/api/v3/series/10",
            get(|| async {
                Json(json!({"id":10,"seasons":[{"seasonNumber":0},{"seasonNumber":1}]}))
            }),
        )
        .route(
            "/api/v3/release",
            get(|Query(params): Query<HashMap<String, String>>| async move {
                assert_eq!(params.get("seriesId").map(String::as_str), Some("10"));
                assert_eq!(params.get("seasonNumber").map(String::as_str), Some("1"));
                tokio::time::sleep(Duration::from_secs(13)).await;
                Json(json!([
                    {"title":"Series.S01.MULTI.1080p","guid":"season-pack"},
                    {"title":"Series.S02.MULTI.1080p","guid":"wrong-season"}
                ]))
            }),
        );
    let (upstream, upstream_task) = test_server(mock).await;
    let state = test_state(std::path::Path::new("/unused-test-config"));
    *state.sonarr.write().await = Some(RadarrSettings {
        url: upstream,
        api_key: "mock-only".into(),
    });
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let (base, task) = test_server(build_router(state)).await;
    let response = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .unwrap()
        .get(format!("{base}/api/sonarr/series/10/seasons/1/releases"))
        .header(header::COOKIE, cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["total"], 2);
    assert_eq!(body["count"], 1);
    assert_eq!(body["releases"][0]["grabAvailable"], false);
    assert_eq!(body["readOnly"], true);
    task.abort();
    upstream_task.abort();
}
