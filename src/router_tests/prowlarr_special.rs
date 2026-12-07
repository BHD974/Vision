use super::*;

async fn special_search_fixture(
    prowlarr: Router,
) -> (String, String, Vec<tokio::task::JoinHandle<()>>) {
    let sonarr = Router::new()
        .route("/api/v3/episode/20", get(|| async {
            Json(json!({"id":20,"seriesId":10,"seasonNumber":0,"episodeNumber":1,"title":"Special Episode"}))
        }))
        .route("/api/v3/series/10", get(|| async {
            Json(json!({"id":10,"title":"Example Series","alternateTitles":[]}))
        }));
    let (sonarr_url, sonarr_task) = test_server(sonarr).await;
    let (prowlarr_url, prowlarr_task) = test_server(prowlarr).await;
    let state = test_state(std::path::Path::new("/unused-test-config"));
    *state.sonarr.write().await = Some(RadarrSettings {
        url: sonarr_url,
        api_key: "mock-only".into(),
    });
    *state.prowlarr.write().await = Some(RadarrSettings {
        url: prowlarr_url,
        api_key: "mock-only".into(),
    });
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let cookie = cookie.split(';').next().unwrap().to_owned();
    let (base, task) = test_server(build_router(state)).await;
    (base, cookie, vec![task, sonarr_task, prowlarr_task])
}

#[tokio::test]
async fn prowlarr_special_search_keeps_valid_partial_results_without_grabbing() {
    use axum::extract::Query;
    use std::collections::HashMap;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc as StdArc,
    };

    let calls = StdArc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let prowlarr = Router::new().route("/api/v1/search",
        get(move |Query(params): Query<HashMap<String, String>>| {
            let seen = seen.clone();
            async move {
                seen.fetch_add(1, Ordering::SeqCst);
                if params.get("query").is_some_and(|query| query == "Special Episode") {
                    (StatusCode::OK, Json(json!([
                        {"title":"Example.Series.S00E01.Special.Episode","guid":"mock-guid","indexerId":7,"protocol":2}
                    ])))
                } else {
                    (StatusCode::BAD_GATEWAY, Json(json!({"error":"mock indexer failure"})))
                }
            }
        }),
    );
    let (base, cookie, tasks) = special_search_fixture(prowlarr).await;
    let response = reqwest::Client::new()
        .get(format!(
            "{base}/api/prowlarr/series/10/specials/20/releases"
        ))
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["count"], 1);
    assert_eq!(body["failedQueries"], 2);
    assert_eq!(body["readOnly"], true);
    assert_eq!(body["releases"][0]["grabAvailable"], false);
    assert_eq!(body["releases"][0]["matchStatus"], "unverified");
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    for task in tasks {
        task.abort();
    }
}

#[tokio::test]
async fn prowlarr_special_search_rejects_all_failed_upstream_queries() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc as StdArc,
    };
    let calls = StdArc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let prowlarr = Router::new().route(
        "/api/v1/search",
        get(move || {
            let seen = seen.clone();
            async move {
                seen.fetch_add(1, Ordering::SeqCst);
                StatusCode::BAD_GATEWAY
            }
        }),
    );
    let (base, cookie, tasks) = special_search_fixture(prowlarr).await;
    let response = reqwest::Client::new()
        .get(format!(
            "{base}/api/prowlarr/series/10/specials/20/releases"
        ))
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    for task in tasks {
        task.abort();
    }
}
