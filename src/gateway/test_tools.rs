//! Shared synthetic Gateway credentials and real transport calls.
use super::{digest_token, GatewayKey};
use axum::http::{header, StatusCode};
use serde_json::{json, Value};

/// Stateless MCP endpoint.
pub(crate) const MCP: &str = "/api/gateway/v1/mcp";
/// REST tool endpoint.
pub(crate) const REST: &str = "/api/gateway/v1/tools/call";

/// Creates a test key with one resource scope.
pub(crate) fn key(id: &str, token: &str, scope: &str) -> GatewayKey {
    GatewayKey {
        id: id.into(),
        label: id.into(),
        token_sha256: digest_token(token),
        scopes: vec!["mcp".into(), scope.into()],
        created_at: 1,
        revoked: false,
    }
}

/// Runs the same tool on either transport and decodes the JSON content.
pub(crate) async fn invoke(
    client: &reqwest::Client,
    base: &str,
    path: &str,
    token: &str,
    tool: &str,
    args: Value,
) -> (StatusCode, Value) {
    let params = json!({"name":tool,"arguments":args});
    let body = if path == MCP {
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":params})
    } else {
        params
    };
    let reply = client
        .post(format!("{base}{path}"))
        .bearer_auth(token)
        .header(header::ACCEPT, "application/json, text/event-stream")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(reply.headers()[header::CACHE_CONTROL], "no-store");
    let status = reply.status();
    let data: Value = reply.json().await.unwrap();
    let result = data.get("result").unwrap_or(&data);
    if let Some(text) = result["content"][0]["text"].as_str() {
        return (status, serde_json::from_str(text).unwrap());
    }
    (status, data)
}

/// Replaces all test credentials, including any previously allowed keys.
pub(crate) async fn configure(c: &crate::Shared, keys: Vec<GatewayKey>) {
    *c.gateway.settings.write().await = super::GatewaySettings {
        enabled: true,
        mcp_enabled: true,
        keys,
    };
}
