use crate::{
    arr_client::{ArrClient, ReadErrors},
    error,
    models::RadarrSettings,
    security::network::NetworkPolicy,
    ApiError,
};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[path = "tdarr/resources.rs"]
mod resources;
pub(crate) use resources::{readiness, resources};
#[path = "tdarr/diagnostics.rs"]
mod diagnostics;
pub(crate) use diagnostics::diagnostics;

#[path = "tdarr/cache.rs"]
pub(crate) mod cache;

const STATUS_PATH: &str = "/api/v2/status";
const NODES_PATH: &str = "/api/v2/get-nodes";
const ERRORS: ReadErrors = ReadErrors {
    transport: "Tdarr inaccessible",
    status: "Tdarr a refusé la connexion",
    json: "Réponse Tdarr invalide",
};

/// Public server metadata; unknown upstream fields are discarded.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ServerInfo {
    pub(crate) version: String,
    pub(crate) os: Option<String>,
    pub(crate) server_engine: Option<String>,
}

/// Read-only Tdarr client with fixed upstream paths.
pub(crate) struct TdarrClient<'a> {
    client: ArrClient<'a>,
}

impl<'a> TdarrClient<'a> {
    /// Validates settings and pins the upstream address.
    pub(crate) async fn new(
        settings: &'a RadarrSettings,
        policy: NetworkPolicy,
    ) -> Result<Self, ApiError> {
        if settings.url.len() > 2048
            || !policy.valid_url(&settings.url)
            || settings.api_key.trim().is_empty()
            || settings.api_key.len() > 512
        {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "Adresse ou clé Tdarr invalide",
            ));
        }
        Ok(Self {
            client: ArrClient::new(settings, policy).await?,
        })
    }

    /// Reads fixed scalar metrics; no browser-controlled upstream queries.
    async fn statistics(&self) -> Result<Vec<MetricResult>, ApiError> {
        let queries: Vec<Value> = METRICS.iter().map(|metric| {
            let range = metric_range(metric);
            serde_json::json!({"id": metric, "metrics": [metric], "range": range, "bucket": "none", "groupBy": "none"})
        }).collect();
        let response = self
            .client
            .post("/api/v2/stats/query")
            .json(&serde_json::json!({"data": {"queries": queries}}))
            .send()
            .await
            .map_err(|_| error(StatusCode::BAD_GATEWAY, ERRORS.transport))?;
        if !response.status().is_success() {
            return Err(error(StatusCode::BAD_GATEWAY, ERRORS.status));
        }
        let batch: MetricBatch = ArrClient::parse_json_response(response, ERRORS).await?;
        normalize_metrics(batch)
    }

    /// Counts registered nodes without exposing raw node metadata.
    pub(crate) async fn node_count(&self) -> Result<usize, ApiError> {
        let nodes: BTreeMap<String, Value> = self.client.get_json(NODES_PATH, ERRORS).await?;
        Ok(nodes.len())
    }

    /// Reads server metadata and checks access to the protected node endpoint.
    pub(crate) async fn probe(&self) -> Result<ServerInfo, ApiError> {
        let server: ServerInfo = self.client.get_json(STATUS_PATH, ERRORS).await?;
        if server.version.trim().is_empty() || server.version.len() > 128 {
            return Err(error(StatusCode::BAD_GATEWAY, "Version Tdarr invalide"));
        }
        self.node_count().await?;
        Ok(server)
    }
}

const METRICS: &[&str] = &[
    "totals.files",
    "totals.transcodes",
    "totals.healthChecks",
    "totals.spaceSaved",
    "live.staged",
];

fn metric_range(_metric: &str) -> &'static str {
    "all"
}

#[derive(Deserialize)]
struct MetricBatch {
    results: Vec<UpstreamMetric>,
}

#[derive(Deserialize)]
struct UpstreamMetric {
    id: String,
    status: MetricStatus,
    values: Option<BTreeMap<String, Option<f64>>>,
    units: Option<BTreeMap<String, String>>,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum MetricStatus {
    Ok,
    ProRequired,
    Invalid,
    Error,
}

#[derive(Clone, Serialize)]
pub(crate) struct MetricResult {
    id: String,
    range: &'static str,
    status: MetricStatus,
    value: Option<f64>,
    unit: Option<String>,
}

fn normalize_metrics(batch: MetricBatch) -> Result<Vec<MetricResult>, ApiError> {
    if batch.results.len() != METRICS.len() {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Statistiques Tdarr incohérentes",
        ));
    }
    METRICS
        .iter()
        .map(|id| {
            let mut matches = batch.results.iter().filter(|item| item.id == *id);
            let item = matches
                .next()
                .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Métrique Tdarr absente"))?;
            if matches.next().is_some() {
                return Err(error(StatusCode::BAD_GATEWAY, "Métrique Tdarr dupliquée"));
            }
            let (value, unit) = if item.status == MetricStatus::Ok {
                (
                    item.values
                        .as_ref()
                        .and_then(|v| v.get(*id))
                        .copied()
                        .flatten()
                        .filter(|value| value.is_finite() && *value >= 0.0),
                    item.units
                        .as_ref()
                        .and_then(|u| u.get(*id))
                        .filter(|u| u.len() <= 32)
                        .cloned(),
                )
            } else {
                (None, None)
            };
            Ok(MetricResult {
                id: (*id).to_owned(),
                range: metric_range(id),
                status: item.status,
                value,
                unit,
            })
        })
        .collect()
}

use crate::{integration_settings, service::Service, Shared};
use axum::{extract::State, Json};

/// Returns settings metadata without the API key.
pub(crate) async fn status(State(c): State<Shared>) -> Json<Value> {
    integration_settings::integration_settings_status(&c, Service::Tdarr).await
}

/// Tests settings without persisting them.
pub(crate) async fn test(
    State(c): State<Shared>,
    Json(settings): Json<RadarrSettings>,
) -> Result<Json<ServerInfo>, ApiError> {
    Ok(Json(
        TdarrClient::new(&settings, c.network_policy)
            .await?
            .probe()
            .await?,
    ))
}

/// Saves settings after a successful read-only probe.
pub(crate) async fn save(
    State(c): State<Shared>,
    Json(settings): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    TdarrClient::new(&settings, c.network_policy)
        .await?
        .probe()
        .await?;
    let mut stored = c.tdarr.write().await;
    integration_settings::persist_integration_settings(&c, &settings, Service::Tdarr).await?;
    *stored = Some(settings);
    c.tdarr_cache.clear().await;
    Ok(Json(serde_json::json!({"saved": true})))
}

/// Reads metadata from the configured server.
pub(crate) async fn server(State(c): State<Shared>) -> Result<Json<ServerInfo>, ApiError> {
    let settings = c
        .tdarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Tdarr non configuré"))?;
    Ok(Json(
        TdarrClient::new(&settings, c.network_policy)
            .await?
            .probe()
            .await?,
    ))
}

/// Returns the number of registered nodes, not an inferred online count.
pub(crate) async fn nodes(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let settings = c
        .tdarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Tdarr non configuré"))?;
    let count = TdarrClient::new(&settings, c.network_policy)
        .await?
        .node_count()
        .await?;
    Ok(Json(serde_json::json!({"registeredNodes": count})))
}

/// Reads native statistics, retaining per-metric license status.
pub(crate) async fn statistics(
    State(c): State<Shared>,
) -> Result<Json<Vec<MetricResult>>, ApiError> {
    let settings = c
        .tdarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Tdarr non configuré"))?;
    c.tdarr_cache
        .read(&settings, c.network_policy)
        .await
        .map(Json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_metadata_does_not_forward_unknown_fields() {
        let server: ServerInfo = serde_json::from_value(serde_json::json!({
            "version": "3.10.00",
            "serverEngine": "rust",
            "apiKey": "secret"
        }))
        .unwrap();
        let result = serde_json::to_value(server).unwrap();
        assert_eq!(result["version"], "3.10.00");
        assert!(result.get("apiKey").is_none());
    }

    #[tokio::test]
    async fn probe_requires_node_access_and_sends_key() {
        use axum::{http::HeaderMap, routing::get, Router};
        let app = Router::new()
            .route(
                STATUS_PATH,
                get(|| async { Json(serde_json::json!({"version":"3.10.00"})) }),
            )
            .route(
                NODES_PATH,
                get(|headers: HeaderMap| async move {
                    if headers.get("x-api-key").and_then(|v| v.to_str().ok()) == Some("test-only") {
                        Ok(Json(serde_json::json!({"node1": {"secret": "hidden"}})))
                    } else {
                        Err(StatusCode::UNAUTHORIZED)
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let mut settings = RadarrSettings {
            url: format!("http://{address}"),
            api_key: "test-only".into(),
        };
        let client = TdarrClient::new(&settings, NetworkPolicy::LoopbackTest)
            .await
            .unwrap();
        assert_eq!(client.probe().await.unwrap().version, "3.10.00");
        assert_eq!(client.node_count().await.unwrap(), 1);
        settings.api_key = "wrong".into();
        let client = TdarrClient::new(&settings, NetworkPolicy::LoopbackTest)
            .await
            .unwrap();
        assert!(client.probe().await.is_err());
        task.abort();
    }

    #[test]
    fn free_metrics_are_the_only_requested_metrics() {
        assert_eq!(
            METRICS,
            &[
                "totals.files",
                "totals.transcodes",
                "totals.healthChecks",
                "totals.spaceSaved",
                "live.staged",
            ]
        );
        assert!(METRICS.iter().all(|metric| metric_range(metric) == "all"));
    }

    #[test]
    fn unavailable_free_metrics_never_become_zero() {
        let results = METRICS
            .iter()
            .map(
                |id| serde_json::json!({"id": id, "status": "pro_required", "values": {(*id): 42}}),
            )
            .collect::<Vec<_>>();
        let batch = serde_json::from_value(serde_json::json!({"results": results})).unwrap();
        let normalized = normalize_metrics(batch).unwrap();
        assert!(normalized.iter().all(|item| item.value.is_none()));
    }

    #[test]
    fn negative_metrics_are_not_reported_as_observations() {
        let results = METRICS
            .iter()
            .map(|id| serde_json::json!({"id": id, "status": "ok", "values": {(*id): -1}}))
            .collect::<Vec<_>>();
        let batch = serde_json::from_value(serde_json::json!({"results": results})).unwrap();
        assert!(normalize_metrics(batch)
            .unwrap()
            .iter()
            .all(|item| item.value.is_none()));
    }

    #[test]
    fn missing_version_is_rejected() {
        assert!(serde_json::from_value::<ServerInfo>(serde_json::json!({})).is_err());
    }
}
