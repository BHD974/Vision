//! Home Assistant starts with a bounded, explicit, read-only connectivity probe.
use crate::*;
use serde::Deserialize;

#[path = "home_assistant/settings.rs"]
mod settings;
pub(crate) use settings::{entities, execute, prepare, preview, save, status, HomeState};

#[path = "home_assistant/commands.rs"]
mod commands;

#[path = "home_assistant/entities.rs"]
mod catalogue;

const MAX_TOKEN_BYTES: usize = 4096;
const MAX_ORIGIN_BYTES: usize = 2048;
const MAX_PROBE_BYTES: usize = 4096;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProbeRequest {
    confirm: bool,
    url: String,
    token: String,
}

fn unavailable() -> ApiError {
    error(StatusCode::BAD_GATEWAY, "Home Assistant indisponible")
}

fn valid(input: &ProbeRequest, policy: NetworkPolicy) -> bool {
    input.confirm
        && input.url.len() <= MAX_ORIGIN_BYTES
        && policy.valid_url(&input.url)
        && !input.token.is_empty()
        && input.token.len() <= MAX_TOKEN_BYTES
        && input.token.bytes().all(|b| b.is_ascii_graphic())
}

/// Tests only the documented API root, without saving credentials or reading entities.
pub(crate) async fn test(
    State(c): State<Shared>,
    Json(input): Json<ProbeRequest>,
) -> Result<Json<Value>, ApiError> {
    probe(&input, c.network_policy).await.map(Json)
}

enum Read {
    Probe,
    Entities,
}

impl Read {
    fn path(&self) -> String {
        match self {
            Self::Probe => crate::service::Service::HomeAssistant.status_path(),
            Self::Entities => "/api/states".into(),
        }
    }

    fn max_bytes(&self) -> usize {
        match self {
            Self::Probe => MAX_PROBE_BYTES,
            Self::Entities => 2 * 1024 * 1024,
        }
    }
}

async fn read(input: &ProbeRequest, policy: NetworkPolicy, kind: Read) -> Result<Value, ApiError> {
    if !valid(input, policy) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Adresse, jeton ou confirmation Home Assistant invalide",
        ));
    }
    let client = safe_client_with_policy(&input.url, policy).await?;
    read_with_client(input, &client, kind).await
}

async fn read_with_client(
    input: &ProbeRequest,
    client: &reqwest::Client,
    kind: Read,
) -> Result<Value, ApiError> {
    let path = kind.path();
    let max_bytes = kind.max_bytes();
    let mut response = client
        .get(format!("{}{}", input.url.trim_end_matches('/'), path))
        .bearer_auth(&input.token)
        .send()
        .await
        .map_err(|_| unavailable())?;
    if response.status() != StatusCode::OK
        || response
            .content_length()
            .is_some_and(|size| size > max_bytes as u64)
    {
        return Err(unavailable());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
        if bytes.len().saturating_add(chunk.len()) > max_bytes {
            return Err(unavailable());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| unavailable())
}

async fn probe(input: &ProbeRequest, policy: NetworkPolicy) -> Result<Value, ApiError> {
    let body = read(input, policy, Read::Probe).await?;
    if body["message"] != "API running." {
        return Err(unavailable());
    }
    Ok(json!({
        "connected":true,"service":"homeAssistant","readOnly":true,
        "entityAccessVerified":false,"commandsEnabled":false
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Router};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    #[tokio::test]
    async fn probe_uses_fixed_read_only_path_and_never_returns_upstream_secrets() {
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = calls.clone();
        let fixture = Router::new().route(
            "/api/",
            get(move |headers: axum::http::HeaderMap| {
                let observed = observed.clone();
                async move {
                    assert_eq!(headers["authorization"], "Bearer synthetic-ha-token");
                    observed.fetch_add(1, Ordering::SeqCst);
                    Json(json!({"message":"API running.","private":"fixture-secret"}))
                }
            }),
        );
        let (url, upstream) = crate::router_tests::test_server(fixture).await;
        let mut input = ProbeRequest {
            confirm: false,
            url,
            token: "synthetic-ha-token".into(),
        };
        let policy = NetworkPolicy::LoopbackTest;
        assert!(probe(&input, policy).await.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        input.confirm = true;
        let result = probe(&input, policy).await.unwrap();
        assert_eq!(result["connected"], true);
        assert_eq!(result["commandsEnabled"], false);
        assert!(!result.to_string().contains("fixture-secret"));
        assert!(!result.to_string().contains("synthetic-ha-token"));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        input.url.push_str("api/states");
        assert!(probe(&input, policy).await.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        upstream.abort();
    }

    #[tokio::test]
    async fn probe_rejects_hostile_or_oversized_replies() {
        for body in [
            "not JSON".to_owned(),
            json!({"message":"unexpected"}).to_string(),
            "x".repeat(MAX_PROBE_BYTES + 1),
        ] {
            let fixture = Router::new().route(
                "/api/",
                get(move || {
                    let body = body.clone();
                    async move { body }
                }),
            );
            let (url, upstream) = crate::router_tests::test_server(fixture).await;
            let input = ProbeRequest {
                confirm: true,
                url,
                token: "synthetic-ha-token".into(),
            };
            assert!(probe(&input, NetworkPolicy::LoopbackTest).await.is_err());
            upstream.abort();
        }
    }
}

#[cfg(test)]
#[tokio::test]
async fn generic_arr_routes_do_not_probe_or_persist_home_assistant() {
    let c = crate::router_tests::test_state(std::path::Path::new("/unused-home-assistant-test"));
    let settings = RadarrSettings {
        url: "http://127.0.0.1:8123/".into(),
        api_key: "synthetic-ha-token".into(),
    };
    let service = crate::service::Service::HomeAssistant;
    assert!(
        crate::integration_settings::integration_response(&c, &settings, service)
            .await
            .is_err()
    );
    assert!(
        crate::integration_settings::persist_integration_settings(&c, &settings, service)
            .await
            .is_err()
    );
}
