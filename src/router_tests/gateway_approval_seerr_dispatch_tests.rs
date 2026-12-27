use super::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[tokio::test]
async fn uncertain_seerr_dispatch_is_persisted_and_never_replayed() {
    check_dispatch(false).await;
}

#[tokio::test]
async fn successful_seerr_dispatch_is_persisted_and_never_replayed() {
    check_dispatch(true).await;
}

async fn check_dispatch(success: bool) {
    let dir = std::env::temp_dir().join(format!(
        "vision-seerr-dispatch-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let writes = Arc::new(AtomicUsize::new(0));
    let posted = writes.clone();
    let release = Arc::new(tokio::sync::Notify::new());
    let gate = release.clone();
    let (upstream, upstream_task) = test_server(
        Router::new()
            .route("/api/v1/auth/me", get(|| async { Json(json!({"id":7})) }))
            .route(
                "/api/v1/movie/42",
                get(|| async { Json(json!({"id":42,"mediaInfo":{"status":1,"requests":[]}})) }),
            )
            .route(
                "/api/v1/request",
                post(move || {
                    let posted = posted.clone();
                    let gate = gate.clone();
                    async move {
                        posted.fetch_add(1, Ordering::SeqCst);
                        gate.notified().await;
                        let receipt = if success {
                            json!({"id":99,"requestedBy":{"id":7},"media":{"tmdbId":42}})
                        } else {
                            json!({"id":99})
                        };
                        (StatusCode::CREATED, Json(receipt))
                    }
                }),
            )
            .route(
                "/api/v1/service/radarr",
                get(|| async {
                    Json(json!([{"id":1,"name":"Mock","is4k":false,"isDefault":true}]))
                }),
            )
            .route(
                "/api/v1/service/radarr/1",
                get(|| async {
                    Json(json!({"server":{"id":1},"rootFolders":[{"path":"/media/movies"}]}))
                }),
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
            "/api/settings/seerr",
            json!({"url":upstream,"api_key":"test"}),
        ),
        (
            "/api/settings/gateway",
            json!({"enabled":true,"mcp_enabled":true}),
        ),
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
        .json(&json!({"label":"Test","scopes":["propose","mcp"]}))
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
            &json!({"kind":"seerr_request","title":"Example","justification":"Review",
            "consequences":"Request only with confirmation",
            "target":{"mediaType":"movie","externalId":42,"source":"tmdb"}}),
        )
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = proposal["proposal"]["id"].as_str().unwrap();
    let path = format!("{base}/api/approvals/{id}/execute-seerr");
    let mut intent = json!({"mediaType":"movie","mediaId":42,"is4k":false,
        "serverId":1,"rootFolder":"/media/movies",
        "confirmation":{"accountId":7,"accepted":true}});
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
    intent["confirmation"]["accepted"] = json!(false);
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
    intent["confirmation"]["accepted"] = json!(true);
    let (first, second, ()) = tokio::join!(
        admin(client.post(&path)).json(&intent).send(),
        admin(client.post(&path)).json(&intent).send(),
        async {
            let check = async {
                while writes.load(Ordering::SeqCst) == 0 {
                    tokio::task::yield_now().await;
                }
                let inbox = admin(client.get(format!("{base}/api/approvals"))).send();
                assert!(inbox.await.unwrap().status().is_success());
            };
            let limit = std::time::Duration::from_secs(5);
            tokio::time::timeout(limit, check).await.unwrap();
            release.notify_one();
        }
    );
    let statuses = [first.unwrap().status(), second.unwrap().status()];
    let expected = if success {
        StatusCode::OK
    } else {
        StatusCode::BAD_GATEWAY
    };
    assert_eq!(statuses.iter().filter(|s| **s == expected).count(), 1);
    assert!(statuses.contains(&StatusCode::CONFLICT));
    assert_eq!(writes.load(Ordering::SeqCst), 1);
    let inbox: Value = admin(client.get(format!("{base}/api/approvals")))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let item = inbox["proposals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
        .unwrap();
    assert!(item["executionAttemptedAt"].as_u64().is_some());
    if success {
        assert_eq!(item["executionRequestId"], 99);
    } else {
        assert!(item["executionRequestId"].is_null());
    }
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
    let other: Value = admin(client.post(format!("{base}/api/settings/gateway/keys")))
        .json(&json!({"label":"Other","scopes":["propose","mcp"]}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let other_token = other["key"].as_str().unwrap();
    let duplicate: Value = client
        .post(format!("{base}/api/gateway/v1/actions/propose"))
        .bearer_auth(other_token)
        .json(
            &json!({"kind":"seerr_request","title":"Example","justification":"Review",
            "consequences":"Request only with confirmation",
            "target":{"mediaType":"movie","externalId":42,"source":"tmdb"}}),
        )
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let duplicate_id = duplicate["proposal"]["id"].as_str().unwrap();
    assert_ne!(id, duplicate_id);
    check_origin_isolation(&client, &base, token, other_token, id, duplicate_id).await;
    assert_eq!(
        admin(client.post(format!("{base}/api/approvals/{duplicate_id}/decision")))
            .json(&json!({"status":"approved"}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        admin(client.post(format!("{base}/api/approvals/{duplicate_id}/execute-seerr")))
            .json(&intent)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(writes.load(Ordering::SeqCst), 1);
    task.abort();
    upstream_task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

async fn check_origin_isolation(
    client: &reqwest::Client,
    base: &str,
    first: &str,
    second: &str,
    first_id: &str,
    second_id: &str,
) {
    for (token, own, foreign) in [(first, first_id, second_id), (second, second_id, first_id)] {
        for name in ["vision_proposal_status", "vision_proposal_list"] {
            let arguments = if name == "vision_proposal_status" {
                json!({"proposalId":foreign})
            } else {
                json!({})
            };
            let reply = client
                .post(format!("{base}/api/gateway/v1/tools/call"))
                .bearer_auth(token)
                .json(&json!({"name":name,"arguments":arguments}))
                .send()
                .await
                .unwrap();
            let status = reply.status();
            let response: Value = reply.json().await.unwrap();
            assert_eq!(status, StatusCode::OK, "REST tool {name}: {response}");
            let payload: Value = serde_json::from_str(
                response["content"][0]["text"]
                    .as_str()
                    .expect("REST tool text missing"),
            )
            .unwrap();
            if name == "vision_proposal_status" {
                assert_eq!(payload["proposalFound"], false);
            } else {
                assert_eq!(payload["total"], 1);
                assert_eq!(payload["proposals"][0]["proposalId"], own);
            }
            assert!(!payload.to_string().contains(foreign));
        }
    }
}

#[tokio::test]
async fn pending_capacity_is_isolated_per_assistant() {
    let dir = std::env::temp_dir().join(format!("vision-approval-capacity-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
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
    assert_eq!(
        admin(client.post(format!("{base}/api/settings/gateway")))
            .json(&json!({"enabled":true}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let mut keys = Vec::new();
    for label in ["First", "Second"] {
        let key: Value = admin(client.post(format!("{base}/api/settings/gateway/keys")))
            .json(&json!({"label":label,"scopes":["propose"]}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        keys.push(key["key"].as_str().unwrap().to_owned());
    }
    for (key, count) in [(&keys[0], 41), (&keys[1], 1)] {
        for index in 0..count {
            let response = client
                .post(format!("{base}/api/gateway/v1/actions/propose"))
                .bearer_auth(key)
                .json(
                    &json!({"kind":"film_add","title":format!("Fixture {index}"),
                    "justification":"Review","consequences":"Human review required",
                    "target":{"mediaType":"movie","externalId":index+1,"source":"tmdb"}}),
                )
                .send()
                .await
                .unwrap();
            let expected = if index == 40 {
                StatusCode::TOO_MANY_REQUESTS
            } else {
                StatusCode::OK
            };
            assert_eq!(response.status(), expected);
        }
    }
    let inbox: Value = admin(client.get(format!("{base}/api/approvals")))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(inbox["proposals"].as_array().unwrap().len(), 41);
    let id = inbox["proposals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["input"]["title"] == "Fixture 39")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    assert_eq!(
        admin(client.post(format!("{base}/api/approvals/{id}/decision")))
            .json(&json!({"status":"refused"}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let response = client
        .post(format!("{base}/api/gateway/v1/actions/propose"))
        .bearer_auth(&keys[0])
        .json(
            &json!({"kind":"film_add","title":"Replacement","justification":"Review",
            "consequences":"Human review required",
            "target":{"mediaType":"movie","externalId":42,"source":"tmdb"}}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
