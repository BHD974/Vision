//! Exercise both assistant transports against a synthetic read-only catalog.
use super::*;
use crate::gateway::test_tools::{configure, invoke, key, MCP, REST};
use axum::{http::StatusCode, routing::get, Router};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

const TOOL: &str = "vision_media_doctor";

async fn movies() -> Json<Value> {
    let rows: Vec<_> = (1..=550)
        .map(|id| {
            json!({"id":id,"title":"Fixture","hasFile":true,"path":"/private/root",
                "movieFile":{"size":0,"quality":{"quality":{"name":"WEB-1080p"}},
                    "relativePath":"private/file","mediaInfo":{"videoCodec":"AV1",
                        "resolution":"1920x800","videoBitDepth":10,"audioCodec":"AC3",
                        "audioLanguages":"private-note","subtitles":"private-note"}}})
        })
        .collect();
    Json(Value::Array(rows))
}

#[tokio::test]
async fn doctor_respects_gateway_scope_limits_and_does_not_discover_storage() {
    let roots = Arc::new(AtomicUsize::new(0));
    let calls = roots.clone();
    let upstream = Router::new().route("/api/v3/movie", get(movies)).route(
        "/api/v3/rootfolder",
        get(move || async move {
            calls.fetch_add(1, Ordering::SeqCst);
            Json(json!([{"path":"/private/root"}]))
        }),
    );
    let (url, provider) = crate::router_tests::test_server(upstream).await;
    let dir = std::env::temp_dir().join(format!("doctor-test-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    *c.settings.write().await = Some(crate::models::RadarrSettings {
        url,
        api_key: "private-token".into(),
    });
    let token = format!("agw_{}", "a".repeat(64));
    let other = format!("agw_{}", "b".repeat(64));
    let keys = vec![
        key("doctor", &token, "intelligence"),
        key("library", &other, "libraries"),
    ];
    configure(&c, keys).await;
    let (base, task) = crate::router_tests::test_server(crate::build_router(c.clone())).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let url = format!("{base}/api/radarr/movies");
    let guest = client.get(&url).bearer_auth(&token).send().await.unwrap();
    assert_eq!(guest.status(), StatusCode::UNAUTHORIZED);
    for path in [MCP, REST] {
        let call = |secret, args| invoke(&client, &base, path, secret, TOOL, args);
        for (secret, args, expected) in [
            (&other, json!({}), StatusCode::FORBIDDEN),
            (&token, json!({"grab":true}), StatusCode::BAD_REQUEST),
        ] {
            let (status, denied) = call(secret, args).await;
            if path == MCP {
                assert_eq!(denied["error"]["code"], -32602);
            } else {
                assert_eq!(status, expected);
            }
            assert!(!denied.to_string().contains("Fixture"));
        }
        let (status, data) = call(&token, json!({})).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(data["readOnly"], true);
        assert_eq!(data["metadataOnly"], true);
        assert_eq!(data["truncatedByGateway"], true);
        assert_eq!(data["findingsBeforeGatewayLimit"], 500);
        let report = &data["report"];
        assert_eq!(report["totalFindings"], 550);
        assert_eq!(report["findings"].as_array().unwrap().len(), 50);
        assert_eq!(report["technicalCoverage"]["inspected"], 550);
        assert_eq!(report["findings"][0]["technical"]["bitDepth"], 10);
        assert_eq!(roots.load(Ordering::SeqCst), 0);
        assert!(!data.to_string().contains("private"));
    }
    *c.settings.write().await = None;
    for path in [MCP, REST] {
        let (_, data) = invoke(&client, &base, path, &token, TOOL, json!({})).await;
        assert_eq!(data["availability"], "unavailable");
        assert!(data.get("report").is_none());
    }
    task.abort();
    provider.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
