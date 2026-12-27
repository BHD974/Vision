use super::*;

#[tokio::test]
async fn arr_dispatch_requires_fresh_approval_and_never_replays() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let dir = std::env::temp_dir().join(format!(
        "vision-dispatch-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let writes = std::sync::Arc::new(AtomicUsize::new(0));
    let counter = writes.clone();
    let reads = std::sync::Arc::new(AtomicUsize::new(0));
    let read_counter = reads.clone();
    let (upstream, upstream_task) = test_server(
        Router::new()
            .route(
                "/api/v3/movie",
                get(move || {
                    let read_counter = read_counter.clone();
                    async move {
                        read_counter.fetch_add(1, Ordering::SeqCst);
                        Json(json!([]))
                    }
                })
                .post(move || {
                    let counter = counter.clone();
                    async move {
                        counter.fetch_add(1, Ordering::SeqCst);
                        Json(json!({"id":7,"tmdbId":42}))
                    }
                }),
            )
            .route(
                "/api/v3/movie/lookup",
                get(|| async { Json(json!([{"id":0,"tmdbId":42,"title":"Example"}])) }),
            )
            .route(
                "/api/v3/rootfolder",
                get(|| async { Json(json!([{"id":1,"path":"/media/movies"}])) }),
            )
            .route(
                "/api/v3/qualityprofile",
                get(|| async { Json(json!([{"id":1,"name":"HD"}])) }),
            )
            .route(
                "/api/v3/system/status",
                get(|| async { Json(json!({"version":"5.0"})) }),
            ),
    )
    .await;
    let state = test_state(&dir);
    let cookie = cookie_header(&state, 1, false, false).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    let admin = |request: reqwest::RequestBuilder| {
        request
            .header(header::COOKIE, cookie)
            .header(header::ORIGIN, &base)
    };
    for (path, body) in [
        (
            "/api/settings/radarr",
            json!({"url":upstream,"api_key":"test"}),
        ),
        ("/api/settings/gateway", json!({"enabled":true})),
    ] {
        assert_eq!(
            admin(client.post(format!("{base}{path}")))
                .json(&body)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );
    }
    let key: Value = admin(client.post(format!("{base}/api/settings/gateway/keys")))
        .json(&json!({"label":"Test","scopes":["propose"]}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let token = key["key"].as_str().unwrap();
    let proposal: Value = client
        .post(format!("{base}/api/gateway/v1/actions/propose"))
        .bearer_auth(token)
        .json(
            &json!({"kind":"film_add","title":"Example","justification":"Review",
            "consequences":"Add only after confirmation",
            "target":{"mediaType":"movie","externalId":42,"source":"tmdb"}}),
        )
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = proposal["proposal"]["id"].as_str().unwrap();
    let path = format!("{base}/api/approvals/{id}/execute-arr");
    let mut intent = json!({"rootFolderId":1,"qualityProfileId":1,"externalId":42,
        "verifiedTitle":"Example","rootName":"/media/movies","profileName":"HD","confirmed":true});
    assert_eq!(
        admin(client.post(&path))
            .json(&intent)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        admin(client.post(format!("{base}/api/approvals/{id}/decision")))
            .json(&json!({"status":"approved"}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    intent["confirmed"] = json!(false);
    assert_eq!(
        admin(client.post(&path))
            .json(&intent)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(writes.load(Ordering::SeqCst), 0);
    intent["confirmed"] = json!(true);
    let inbox = dir.join("human-approvals.json");
    let original = tokio::fs::read(&inbox).await.unwrap();
    let mut expired: Value = serde_json::from_slice(&original).unwrap();
    expired[0]["expiresAt"] = json!(0);
    tokio::fs::write(&inbox, serde_json::to_vec(&expired).unwrap())
        .await
        .unwrap();
    assert_eq!(
        admin(client.post(&path))
            .json(&intent)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(writes.load(Ordering::SeqCst), 0);
    tokio::fs::write(&inbox, original).await.unwrap();
    let (first, second) = tokio::join!(
        admin(client.post(&path)).json(&intent).send(),
        admin(client.post(&path)).json(&intent).send()
    );
    let result = assert_single_decision(first.unwrap(), second.unwrap()).await;
    assert_eq!(result["execution"]["state"], "submitted");
    assert_eq!(writes.load(Ordering::SeqCst), 1);
    assert_eq!(
        admin(client.post(&path))
            .json(&intent)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(writes.load(Ordering::SeqCst), 1);
    let another: Value = client
        .post(format!("{base}/api/gateway/v1/actions/propose"))
        .bearer_auth(token)
        .json(
            &json!({"kind":"film_add","title":"Another example","justification":"Review",
            "consequences":"Add only after confirmation",
            "target":{"mediaType":"movie","externalId":43,"source":"tmdb"}}),
        )
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let another_id = another["proposal"]["id"].as_str().unwrap();
    assert_eq!(
        admin(client.post(format!("{base}/api/approvals/{another_id}/decision")))
            .json(&json!({"status":"approved"}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let key_id = key["id"].as_str().unwrap();
    assert_eq!(
        admin(client.delete(format!("{base}/api/settings/gateway/keys/{key_id}")))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        client
            .post(format!("{base}/api/gateway/v1/actions/propose"))
            .bearer_auth(token)
            .json(&json!({}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let before = reads.load(Ordering::SeqCst);
    intent["externalId"] = json!(43);
    intent["verifiedTitle"] = json!("Another example");
    assert_eq!(
        admin(client.post(format!("{base}/api/approvals/{another_id}/execute-arr")))
            .json(&intent)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(writes.load(Ordering::SeqCst), 1);
    assert_eq!(reads.load(Ordering::SeqCst), before);
    task.abort();
    upstream_task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[path = "gateway_approval_seerr_dispatch_tests.rs"]
mod seerr_tests;
