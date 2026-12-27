use super::*;

#[tokio::test]
async fn registered_administrator_advisory_sends_only_static_public_prompt() {
    use axum::{routing::post, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = std::sync::Arc::new(AtomicUsize::new(0));
    let fixture_calls = calls.clone();
    let fixture = Router::new().route(
        "/api/chat",
        post(move |Json(body): Json<Value>| {
            let calls = fixture_calls.clone();
            async move {
                assert_eq!(
                    body["messages"],
                    json!([{"role":"user","content":Task::Advisory(Topic::Av1Compatibility).prompt()}])
                );
                assert_eq!(body["options"]["num_predict"], 512);
                assert!(body.get("tools").is_none());
                calls.fetch_add(1, Ordering::SeqCst);
                if body["model"] == "example:large" {
                    return (StatusCode::TOO_MANY_REQUESTS, Json(json!({})));
                }
                (
                    StatusCode::OK,
                    Json(json!({"model":"example:small","done":true,"done_reason":"stop",
                        "message":{"role":"assistant","content":"AV1 support varies by device."},
                        "eval_count":9})),
                )
            }
        }),
    );
    let (origin, upstream) = crate::router_tests::test_server(fixture).await;
    let dir = std::env::temp_dir().join(format!(
        "vision-advisory-admin-{}-{}",
        std::process::id(),
        crate::security::session::now()
    ));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let registry: Registry = serde_json::from_value(json!({"models":[
        {"id":"local","origin":origin,"model":"example:small",
         "advisoryTopics":["av1Compatibility"]},
        {"id":"second","origin":origin,"model":"example:large",
         "advisoryTopics":["av1Compatibility"]}
    ]}))
    .unwrap();
    *c.gateway.agents.registry.write().await = registry.validated(c.network_policy).unwrap();
    let payload = format!("1.{}", crate::security::session::now() + 3600);
    let signature =
        crate::security::session::sign(c.access_token.as_deref().unwrap(), &payload).unwrap();
    let cookie = format!("arr_session={payload}.{signature}");
    let revision = c
        .gateway
        .agents
        .status(c.access_token.as_deref().unwrap())
        .await
        .unwrap()["revision"]
        .clone();
    let (base, task) = crate::router_tests::test_server(crate::app::build_router(c)).await;
    let client = reqwest::Client::new();
    let url = format!("{base}/api/settings/gateway/agents/advisory");
    let body = json!({"confirm":true,"revision":revision,"requestId":"00000000000000000000000000000001","topic":"av1Compatibility"});
    assert_eq!(
        client
            .post(&url)
            .header("origin", &base)
            .json(&body)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let mut stale = body.clone();
    stale["revision"] = json!("stale");
    for (path, body) in [
        (url.clone(), stale),
        (
            format!("{base}/api/settings/gateway/agents/probe"),
            json!({"confirm":true,"revision":"stale","modelId":"local"}),
        ),
    ] {
        let refused = client
            .post(path)
            .header("origin", &base)
            .header("cookie", &cookie)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(refused.status(), StatusCode::CONFLICT);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let response = client
        .post(&url)
        .header("origin", &base)
        .header("cookie", &cookie)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let value: Value = response.json().await.unwrap();
    assert_eq!(value["advice"], "AV1 support varies by device.");
    assert_eq!(value["privateContextSent"], false);
    assert_eq!(value["executionAllowed"], false);
    assert_eq!(value["fallbackAllowed"], false);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let duplicate = client
        .post(&url)
        .header("origin", &base)
        .header("cookie", &cookie)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let invalid = client
        .post(&url)
        .header("origin", &base)
        .header("cookie", &cookie)
        .json(&json!({"confirm":true,"revision":revision,"requestId":"00000000000000000000000000000002","topic":"av1Compatibility",
            "modelIds":["local","missing"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(invalid.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let response = client
        .post(&url)
        .header("origin", &base)
        .header("cookie", &cookie)
        .json(&json!({"confirm":true,"revision":revision,"requestId":"00000000000000000000000000000002","topic":"av1Compatibility",
            "modelIds":["local","second"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let value: Value = response.json().await.unwrap();
    assert_eq!(value["completed"], 1);
    assert_eq!(value["results"][0]["modelId"], "local");
    assert_eq!(value["results"][1]["availability"], "unavailable");
    assert_eq!(value["textAgreement"], "insufficientEvidence");
    assert_eq!(value["providerRepliesShared"], false);
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    task.abort();
    upstream.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
