use super::*;

#[tokio::test]
async fn lidarr_artist_writes_require_session_origin_and_confirmation() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let session = cookie_header(&state, 1, true, false).unwrap();
    let session = session.split(';').next().unwrap();
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    let path = format!("{base}/api/lidarr/artists");
    let body = serde_json::json!({
        "foreignArtistId": "12345678-1234-1234-1234-123456789abc",
        "artistName": "Example",
        "qualityProfileId": 1,
        "metadataProfileId": 2,
        "rootFolderId": 3
    });
    let anonymous = client
        .post(&path)
        .header(header::ORIGIN, &base)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

    let without_origin = client
        .post(&path)
        .header(header::COOKIE, session)
        .header(header::ORIGIN, "https://untrusted.example")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(without_origin.status(), StatusCode::FORBIDDEN);

    let unconfirmed = client
        .post(&path)
        .header(header::COOKIE, session)
        .header(header::ORIGIN, &base)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(unconfirmed.status(), StatusCode::BAD_REQUEST);

    let confirmed = client
        .post(&path)
        .header(header::COOKIE, session)
        .header(header::ORIGIN, &base)
        .json(&serde_json::json!({
            "foreignArtistId": "12345678-1234-1234-1234-123456789abc",
            "artistName": "Example",
            "qualityProfileId": 1,
            "metadataProfileId": 2,
            "rootFolderId": 3,
            "confirmed": true
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(confirmed.status(), StatusCode::SERVICE_UNAVAILABLE);
    task.abort();
}

#[tokio::test]
async fn lidarr_preview_is_read_only_and_confirmed_addition_uses_safe_payload() {
    use axum::{extract::Query, routing::get, Json};
    use std::collections::HashMap;

    let mbid = "12345678-1234-1234-1234-123456789abc";
    let posts = Arc::new(tokio::sync::Mutex::new(Vec::<Value>::new()));
    let recorded = posts.clone();
    let upstream = Router::new()
        .route(
            "/api/v1/artist",
            get(|| async { Json(serde_json::json!([])) }).post(move |Json(body): Json<Value>| {
                let recorded = recorded.clone();
                async move {
                    recorded.lock().await.push(body);
                    (
                        StatusCode::CREATED,
                        Json(serde_json::json!({
                            "id": 17,
                            "artistName": "Example",
                            "foreignArtistId": "12345678-1234-1234-1234-123456789abc"
                        })),
                    )
                }
            }),
        )
        .route(
            "/api/v1/artist/lookup",
            get(
                move |Query(query): Query<HashMap<String, String>>| async move {
                    assert_eq!(
                        query.get("term").map(String::as_str),
                        Some("lidarr:12345678-1234-1234-1234-123456789abc")
                    );
                    Json(serde_json::json!([{
                        "artistName": "Example",
                        "foreignArtistId": "12345678-1234-1234-1234-123456789abc"
                    }]))
                },
            ),
        )
        .route(
            "/api/v1/qualityprofile",
            get(|| async { Json(serde_json::json!([{"id": 1, "name": "Lossless"}])) }),
        )
        .route(
            "/api/v1/metadataprofile",
            get(|| async { Json(serde_json::json!([{"id": 2, "name": "Albums"}])) }),
        )
        .route(
            "/api/v1/rootfolder",
            get(|| async { Json(serde_json::json!([{"id": 3, "path": "/music"}])) }),
        );
    let (upstream_base, upstream_task) = test_server(upstream).await;
    let state = test_state(std::path::Path::new("/unused-test-config"));
    *state.lidarr.write().await = Some(RadarrSettings {
        url: upstream_base,
        api_key: "test-upstream-secret".into(),
    });
    let session = cookie_header(&state, 1, true, false).unwrap();
    let session = session.split(';').next().unwrap();
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    let intent = serde_json::json!({
        "artistName": "Example",
        "foreignArtistId": mbid,
        "qualityProfileId": 1,
        "metadataProfileId": 2,
        "rootFolderId": 3
    });
    let preview = client
        .post(format!("{base}/api/lidarr/artists/validate"))
        .header(header::COOKIE, session)
        .header(header::ORIGIN, &base)
        .json(&intent)
        .send()
        .await
        .unwrap();
    assert_eq!(preview.status(), StatusCode::OK);
    let response: Value = preview.json().await.unwrap();
    assert_eq!(response["confirmationRequired"], true);
    assert_eq!(response["rootFolderPath"], "/music");
    assert!(posts.lock().await.is_empty());

    let mut confirmed = intent;
    confirmed["confirmed"] = serde_json::json!(true);
    let created = client
        .post(format!("{base}/api/lidarr/artists"))
        .header(header::COOKIE, session)
        .header(header::ORIGIN, &base)
        .json(&confirmed)
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let result: Value = created.json().await.unwrap();
    assert_eq!(result["foreignArtistId"], mbid);
    let recorded = posts.lock().await;
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0]["rootFolderPath"], "/music");
    assert_eq!(recorded[0]["addOptions"]["searchForMissingAlbums"], false);
    assert_eq!(recorded[0]["addOptions"]["monitor"], "all");
    assert_eq!(recorded[0]["qualityProfileId"], 1);
    assert_eq!(recorded[0]["metadataProfileId"], 2);
    assert!(recorded[0].get("apiKey").is_none());
    drop(recorded);
    task.abort();
    upstream_task.abort();
}
