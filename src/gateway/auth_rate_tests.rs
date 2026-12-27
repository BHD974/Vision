//! Exercise both Gateway admission limits through authenticated HTTP requests.
use super::*;
use axum::{middleware, routing::get, routing::post, Router};
use std::sync::Arc;
use tokio::sync::Semaphore;

const KEY_ID: &str = "rate-fixture";
const REST: &str = "/api/gateway/v1/status";
const MCP: &str = "/api/gateway/v1/mcp";

async fn fixture(name: &str) -> (Shared, String, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("gateway-{name}-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let token = format!("agw_{}", "a".repeat(64));
    *c.gateway.settings.write().await = GatewaySettings {
        enabled: true,
        mcp_enabled: true,
        keys: vec![GatewayKey {
            id: KEY_ID.into(),
            label: "Fixture".into(),
            token_sha256: digest_token(&token),
            scopes: vec!["status".into(), "mcp".into()],
            created_at: 1,
            revoked: false,
        }],
    };
    (c, token, dir)
}

#[tokio::test]
async fn parallel_admission_reports_busy_without_claiming_a_known_window() {
    let (c, token, dir) = fixture("parallel-admission").await;
    let entered = Arc::new(Semaphore::new(0));
    let release = Arc::new(Semaphore::new(0));
    let app = Router::new()
        .route(
            REST,
            get({
                let entered = entered.clone();
                let release = release.clone();
                move || {
                    let entered = entered.clone();
                    let release = release.clone();
                    async move {
                        entered.add_permits(1);
                        release.acquire().await.unwrap().forget();
                        StatusCode::OK
                    }
                }
            }),
        )
        .route(MCP, post(|| async { StatusCode::OK }))
        .route_layer(middleware::from_fn_with_state(c.clone(), authorize));
    let (base, server) = crate::router_tests::test_server(app).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    // Sequential admissions below the rate budget must succeed.
    for _ in 0..5 {
        let reply = client
            .post(format!("{base}{MCP}"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), StatusCode::OK);
    }
    let mut held = Vec::new();
    for _ in 0..4 {
        let request = client.get(format!("{base}{REST}")).bearer_auth(&token);
        held.push(tokio::spawn(async move { request.send().await.unwrap() }));
    }
    tokio::time::timeout(std::time::Duration::from_secs(5), entered.acquire_many(4))
        .await
        .unwrap()
        .unwrap()
        .forget();
    let mut refusals = Vec::new();
    for request in [
        client.post(format!("{base}{MCP}")),
        client.get(format!("{base}{REST}")),
    ] {
        let reply = request.bearer_auth(&token).send().await.unwrap();
        assert_eq!(reply.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(reply.headers()[header::CACHE_CONTROL], "no-store");
        let body: serde_json::Value = reply.json().await.unwrap();
        refusals.push(body);
    }
    release.add_permits(4);
    for task in held {
        assert_eq!(task.await.unwrap().status(), StatusCode::OK);
    }
    let recovered = client
        .post(format!("{base}{MCP}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(recovered.status(), StatusCode::OK);
    for body in refusals {
        assert_eq!(body["code"], "gatewayBusy");
        assert_eq!(body["retryAfter"], serde_json::Value::Null);
    }
    server.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn fixed_window_rejections_expose_the_actual_remaining_seconds() {
    let (c, token, dir) = fixture("window-admission").await;
    let app = Router::new()
        .route(REST, get(|| async { StatusCode::OK }))
        .route(MCP, post(|| async { StatusCode::OK }))
        .route_layer(middleware::from_fn_with_state(c.clone(), authorize));
    let (base, server) = crate::router_tests::test_server(app).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    // Seed a real counter instead of sleeping for a minute or hammering CI.
    let start = crate::security::session::now().saturating_sub(20);
    c.gateway
        .rate
        .lock()
        .await
        .insert(KEY_ID.into(), (start, 59));
    let last = client
        .get(format!("{base}{REST}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(last.status(), StatusCode::OK);
    for request in [
        client.post(format!("{base}{MCP}")),
        client.get(format!("{base}{REST}")),
    ] {
        let before = crate::security::session::now();
        let reply = request.bearer_auth(&token).send().await.unwrap();
        let after = crate::security::session::now();
        assert_eq!(reply.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(reply.headers()[header::CACHE_CONTROL], "no-store");
        let retry = reply
            .headers()
            .get(header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok())
            .expect("fixed window must expose Retry-After");
        assert!(
            (60 - after.saturating_sub(start)..=60 - before.saturating_sub(start)).contains(&retry)
        );
        let body: serde_json::Value = reply.json().await.unwrap();
        assert_eq!(body["code"], "gatewayRateLimited");
        assert_eq!(body["retryAfter"], retry);
    }
    let expired = crate::security::session::now().saturating_sub(60);
    c.gateway
        .rate
        .lock()
        .await
        .insert(KEY_ID.into(), (expired, 60));
    let recovered = client
        .get(format!("{base}{REST}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(recovered.status(), StatusCode::OK);
    server.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn mandatory_throttle_guidance_matches_mcp_and_rest_with_native_disabled() {
    let (c, token, dir) = fixture("rate-guidance").await;
    c.gateway.settings.write().await.keys[0]
        .scopes
        .push("context".into());
    tokio::fs::write(
        dir.join("gateway-instructions.json"),
        serde_json::to_vec(&json!({
            "nativeEnabled":false,"customEnabled":false,"custom":""
        }))
        .unwrap(),
    )
    .await
    .unwrap();
    let (base, server) = crate::router_tests::test_server(crate::build_router(c)).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let post = |path: &str| client.post(format!("{base}{path}")).bearer_auth(&token);
    let response = post(MCP)
        .header(header::ACCEPT, "application/json, text/event-stream")
        .json(
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
                "protocolVersion":"2025-11-25","capabilities":{},
                "clientInfo":{"name":"Fixture","version":"1"}
            }}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let init: Value = response.json().await.unwrap();
    let response = post(MCP)
        .header(header::ACCEPT, "application/json, text/event-stream")
        .json(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"vision_get_instructions","arguments":{}}}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let rpc: Value = response.json().await.unwrap();
    let response = post("/api/gateway/v1/tools/call")
        .json(&json!({"name":"vision_get_instructions","arguments":{}}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let rest: Value = response.json().await.unwrap();
    let mcp_content: Value =
        serde_json::from_str(rpc["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let rest_content: Value =
        serde_json::from_str(rest["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(init["result"]["instructions"], mcp_content["instructions"]);
    assert_eq!(mcp_content["instructions"], rest_content["instructions"]);
    let guidance = rest_content["instructions"].as_str().unwrap();
    assert!(!guidance.contains("vision_search_media"));
    assert!(!guidance.contains("vision_operation_confirmation"));
    for rule in [
        "gatewayRateLimited",
        "Retry-After",
        "gatewayBusy",
        "provider throttling",
        "Never retry an uncertain dispatch",
    ] {
        assert!(guidance.contains(rule), "missing mandatory rule: {rule}");
    }
    server.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn downstream_throttle_is_not_relabelled_as_gateway_admission() {
    let (c, token, dir) = fixture("downstream-throttle").await;
    let app = Router::new()
        .route(
            REST,
            get(|| async {
                (
                    StatusCode::TOO_MANY_REQUESTS,
                    [(header::RETRY_AFTER, "120")],
                    Json(json!({"source":"provider","code":"rateLimited"})),
                )
            }),
        )
        .route_layer(middleware::from_fn_with_state(c.clone(), authorize));
    let (base, server) = crate::router_tests::test_server(app).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let response = client
        .get(format!("{base}{REST}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(response.headers()[header::RETRY_AFTER], "120");
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["source"], "provider");
    assert_eq!(body["code"], "rateLimited");
    server.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
