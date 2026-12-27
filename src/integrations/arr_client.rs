use crate::{
    error, models::RadarrSettings, safe_client_with_policy, security::network::NetworkPolicy,
    ApiError,
};
use axum::http::StatusCode;
use serde::de::DeserializeOwned;

const MAX_ARR_JSON_BYTES: usize = 32 * 1024 * 1024;

/// Collects distinct text and structured title aliases without provider metadata.
pub(crate) fn alternate_titles(row: &serde_json::Value) -> Vec<&str> {
    const MAX_ALIASES: usize = 50;
    let mut seen = std::collections::HashSet::new();
    row["alternateTitles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().or_else(|| v["title"].as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
        .filter(|s| seen.insert(*s))
        .take(MAX_ALIASES)
        .collect()
}

/// French error messages preserved by callers of read-only ARR requests.
pub(crate) struct ReadErrors {
    pub(crate) transport: &'static str,
    pub(crate) status: &'static str,
    pub(crate) json: &'static str,
}

/// HTTP client pinned to the address approved by the network policy.
pub(crate) struct ArrClient<'a> {
    client: reqwest::Client,
    settings: &'a RadarrSettings,
    key: axum::http::HeaderValue,
}

impl<'a> ArrClient<'a> {
    /// Validates and pins the configured ARR service before sending credentials.
    pub(crate) async fn new(
        settings: &'a RadarrSettings,
        policy: NetworkPolicy,
    ) -> Result<Self, ApiError> {
        let client = safe_client_with_policy(&settings.url, policy).await?;
        let mut key = axum::http::HeaderValue::from_str(&settings.api_key)
            .map_err(|_| error(StatusCode::BAD_REQUEST, "Clé API ARR invalide"))?;
        key.set_sensitive(true);
        Ok(Self {
            client,
            settings,
            key,
        })
    }

    /// Builds an authenticated GET request for the pinned service.
    pub(crate) fn get(&self, path: &str) -> reqwest::RequestBuilder {
        self.client
            .get(format!(
                "{}{}",
                self.settings.url.trim_end_matches('/'),
                path
            ))
            .header("X-Api-Key", self.key.clone())
    }

    /// Builds an authenticated POST request; callers must validate manual actions.
    pub(crate) fn post(&self, path: &str) -> reqwest::RequestBuilder {
        self.client
            .post(format!(
                "{}{}",
                self.settings.url.trim_end_matches('/'),
                path
            ))
            .header("X-Api-Key", self.key.clone())
    }

    /// Checks an upstream endpoint while preserving the caller-specific errors.
    pub(crate) async fn check_status(
        &self,
        path: &str,
        transport: &'static str,
        rejected: &'static str,
    ) -> Result<reqwest::Response, ApiError> {
        let response = self
            .get(path)
            .send()
            .await
            .map_err(|_| error(StatusCode::BAD_GATEWAY, transport))?;
        if response.status().is_success() {
            Ok(response)
        } else {
            Err(error(StatusCode::BAD_GATEWAY, rejected))
        }
    }

    /// Retrieves typed JSON with string-valued query parameters and caller-specific errors.
    pub(crate) async fn get_json_with_text_query<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
        messages: ReadErrors,
    ) -> Result<T, ApiError> {
        self.read_json(
            self.get(path).query(query),
            messages,
            StatusCode::BAD_GATEWAY,
        )
        .await
    }

    /// Retrieves typed JSON with query parameters and caller-specific errors.
    pub(crate) async fn get_json_with_query<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, u64)],
        messages: ReadErrors,
    ) -> Result<T, ApiError> {
        self.send_json(path, query, messages, StatusCode::BAD_GATEWAY)
            .await
    }

    /// Reads JSON while allowing an existing caller-specific rejection code.
    pub(crate) async fn get_json_with_status<T: DeserializeOwned>(
        &self,
        path: &str,
        messages: ReadErrors,
        rejected_status: StatusCode,
    ) -> Result<T, ApiError> {
        self.send_json(path, &[], messages, rejected_status).await
    }

    async fn send_json<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, u64)],
        messages: ReadErrors,
        rejected_status: StatusCode,
    ) -> Result<T, ApiError> {
        self.read_json(self.get(path).query(query), messages, rejected_status)
            .await
    }

    async fn read_json<T: DeserializeOwned>(
        &self,
        request: reqwest::RequestBuilder,
        messages: ReadErrors,
        rejected_status: StatusCode,
    ) -> Result<T, ApiError> {
        let response = request
            .send()
            .await
            .map_err(|_| error(StatusCode::BAD_GATEWAY, messages.transport))?;
        if !response.status().is_success() {
            return Err(error(rejected_status, messages.status));
        }
        Self::parse_json_response(response, messages).await
    }

    /// Parses a successful ARR response without buffering unlimited data.
    pub(crate) async fn parse_json_response<T: DeserializeOwned>(
        response: reqwest::Response,
        messages: ReadErrors,
    ) -> Result<T, ApiError> {
        let bytes = crate::http::bounded_body(
            response,
            MAX_ARR_JSON_BYTES,
            || error(StatusCode::BAD_GATEWAY, "Réponse ARR trop volumineuse"),
            || error(StatusCode::BAD_GATEWAY, messages.transport),
        )
        .await?;
        serde_json::from_slice(&bytes).map_err(|_| error(StatusCode::BAD_GATEWAY, messages.json))
    }

    /// Retrieves typed JSON and preserves the caller's existing French errors.
    pub(crate) async fn get_json<T: DeserializeOwned>(
        &self,
        path: &str,
        messages: ReadErrors,
    ) -> Result<T, ApiError> {
        self.send_json(path, &[], messages, StatusCode::BAD_GATEWAY)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Json, Router};
    use serde_json::{json, Value};

    const ERRORS: ReadErrors = ReadErrors {
        transport: "Transport mock indisponible",
        status: "Statut mock invalide",
        json: "JSON mock invalide",
    };

    #[tokio::test]
    async fn typed_reads_use_pinned_mock_and_fail_closed_on_invalid_data() {
        let app = Router::new()
            .route("/api/v3/series", get(|| async { Json(json!({"id": 42})) }))
            .route(
                "/api/v3/fail",
                get(|| async { StatusCode::SERVICE_UNAVAILABLE }),
            )
            .route("/api/v3/invalid", get(|| async { "not json" }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let settings = RadarrSettings {
            url: format!("http://{address}"),
            api_key: "test-only".into(),
        };
        let client = ArrClient::new(&settings, NetworkPolicy::LoopbackTest)
            .await
            .unwrap();
        let item: Value = client.get_json("/api/v3/series", ERRORS).await.unwrap();
        assert_eq!(item["id"], 42);
        assert!(client
            .get_json::<Value>("/api/v3/fail", ERRORS)
            .await
            .is_err());
        assert!(client
            .get_json::<Value>("/api/v3/invalid", ERRORS)
            .await
            .is_err());
        task.abort();
    }

    #[tokio::test]
    async fn oversized_arr_response_is_rejected_without_json_deserialization() {
        let app = Router::new().route(
            "/api/v3/oversized",
            get(|| async { vec![b' '; MAX_ARR_JSON_BYTES + 1] }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let settings = RadarrSettings {
            url: format!("http://{address}"),
            api_key: "test-only".into(),
        };
        let client = ArrClient::new(&settings, NetworkPolicy::LoopbackTest)
            .await
            .unwrap();
        use axum::response::IntoResponse;
        let result = client
            .get_json::<Value>("/api/v3/oversized", ERRORS)
            .await
            .unwrap_err()
            .into_response();
        assert_eq!(result.status(), StatusCode::BAD_GATEWAY);
        task.abort();
    }

    #[tokio::test]
    async fn parsing_existing_search_response_rejects_oversized_body() {
        let app = Router::new().route(
            "/api/v1/search",
            get(|| async { vec![b' '; MAX_ARR_JSON_BYTES + 1] }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let settings = RadarrSettings {
            url: format!("http://{address}"),
            api_key: "test-only".into(),
        };
        let client = ArrClient::new(&settings, NetworkPolicy::LoopbackTest)
            .await
            .unwrap();
        let response = client.get("/api/v1/search").send().await.unwrap();
        let result = ArrClient::parse_json_response::<Value>(response, ERRORS).await;
        use axum::response::IntoResponse;
        assert_eq!(
            result.unwrap_err().into_response().status(),
            StatusCode::BAD_GATEWAY
        );
        task.abort();
    }

    #[tokio::test]
    async fn missing_upstream_item_retains_caller_http_status() {
        let app = Router::new().route("/api/v3/movie/42", get(|| async { StatusCode::NOT_FOUND }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let settings = RadarrSettings {
            url: format!("http://{address}"),
            api_key: "test-only".into(),
        };
        let client = ArrClient::new(&settings, NetworkPolicy::LoopbackTest)
            .await
            .unwrap();
        let err = client
            .get_json_with_status::<Value>("/api/v3/movie/42", ERRORS, StatusCode::NOT_FOUND)
            .await;
        use axum::response::IntoResponse;
        assert_eq!(
            err.unwrap_err().into_response().status(),
            StatusCode::NOT_FOUND
        );
        task.abort();
    }

    #[tokio::test]
    async fn query_reads_preserve_numeric_filters() {
        use axum::extract::Query;
        let app = Router::new().route(
            "/api/v3/episode",
            get(
                |Query(params): Query<std::collections::HashMap<String, String>>| async move {
                    Json(json!({"seriesId": params.get("seriesId")}))
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let settings = RadarrSettings {
            url: format!("http://{address}"),
            api_key: "test-only".into(),
        };
        let client = ArrClient::new(&settings, NetworkPolicy::LoopbackTest)
            .await
            .unwrap();
        let data: Value = client
            .get_json_with_query("/api/v3/episode", &[("seriesId", 42)], ERRORS)
            .await
            .unwrap();
        assert_eq!(data["seriesId"], "42");
        task.abort();
    }
}
