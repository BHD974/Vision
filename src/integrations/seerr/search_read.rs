use super::*;

#[derive(Clone, Copy, serde::Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum SearchFailure {
    InvalidArguments,
    NotConfigured,
    ClientUnavailable,
    Timeout,
    Transport,
    Unauthorized,
    Forbidden,
    RateLimited,
    QueryRejected,
    EndpointNotFound,
    ProviderUnavailable,
    UnexpectedRedirect,
    UpstreamRejected,
    InvalidResponse,
}

fn rejection(status: StatusCode) -> SearchFailure {
    match status {
        StatusCode::UNAUTHORIZED => SearchFailure::Unauthorized,
        StatusCode::FORBIDDEN => SearchFailure::Forbidden,
        StatusCode::TOO_MANY_REQUESTS => SearchFailure::RateLimited,
        StatusCode::REQUEST_TIMEOUT | StatusCode::GATEWAY_TIMEOUT => SearchFailure::Timeout,
        StatusCode::NOT_FOUND => SearchFailure::EndpointNotFound,
        StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => SearchFailure::QueryRejected,
        code if code.is_server_error() => SearchFailure::ProviderUnavailable,
        code if code.is_redirection() => SearchFailure::UnexpectedRedirect,
        _ => SearchFailure::UpstreamRejected,
    }
}

fn rejected_field(body: &Value) -> &'static str {
    let Some([detail]) = body["errors"].as_array().map(Vec::as_slice) else {
        return "unknown";
    };
    match detail["path"].as_str() {
        Some("/query/query" | ".query.query") => "query",
        Some("/query/page" | ".query.page") => "page",
        Some("/query/language" | ".query.language") => "language",
        _ => "unknown",
    }
}

// Seerr's raw query validator rejects form-style '+' and unescaped '*'.
fn search_path(query: &str, page: u32) -> String {
    let encoded = url::form_urlencoded::byte_serialize(query.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
        .replace('*', "%2A");
    format!("/api/v1/search?query={encoded}&page={page}")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchPage {
    #[serde(flatten)]
    data: SearchResponse,
    total_results: Option<Value>,
}

fn project_page(response: SearchPage, page: u32) -> Result<Value, SearchFailure> {
    let data = response.data;
    let out_of_range = page > data.total_pages.max(1);
    if data.page != page || ((out_of_range || data.total_pages == 0) && !data.results.is_empty()) {
        return Err(SearchFailure::InvalidResponse);
    }
    // Count is provider-wide, before media type, identity and title filtering.
    let total = response
        .total_results
        .as_ref()
        .and_then(Value::as_u64)
        .filter(|&n| {
            n >= data.results.len() as u64
                && if n == 0 {
                    data.total_pages <= 1
                } else {
                    data.total_pages > 0 && n >= u64::from(data.total_pages)
                }
        });
    let results: Vec<_> = data.results.iter().filter_map(project_result).collect();
    Ok(json!({
        "page": data.page,
        "totalPages": data.total_pages,
        "totalResults": total,
        "pageOutOfRange": out_of_range,
        "results": results
    }))
}

/// Shares the bounded search reader while keeping upstream error bodies private.
pub(crate) async fn search_detailed(
    config: Shared,
    params: SearchQuery,
) -> Result<Json<Value>, (SearchFailure, ApiError)> {
    let query = params.query.trim();
    let page = params.page.unwrap_or(1);
    if query.is_empty() || query.len() > MAX_QUERY_BYTES || !(1..=MAX_PAGE).contains(&page) {
        return Err((
            SearchFailure::InvalidArguments,
            error(StatusCode::BAD_REQUEST, "Recherche Seerr invalide"),
        ));
    }
    let Some(settings) = config.seerr.read().await.clone() else {
        return Err((
            SearchFailure::NotConfigured,
            error(StatusCode::SERVICE_UNAVAILABLE, "Seerr non configuré"),
        ));
    };
    let client = ArrClient::new(&settings, config.network_policy)
        .await
        .map_err(|e| (SearchFailure::ClientUnavailable, e))?;
    let raw = client
        .get(&search_path(query, page))
        .send()
        .await
        .map_err(|e| {
            let reason = if e.is_timeout() {
                SearchFailure::Timeout
            } else {
                SearchFailure::Transport
            };
            (reason, error(StatusCode::BAD_GATEWAY, ERRORS.transport))
        })?;
    if !raw.status().is_success() {
        let status = raw.status();
        let reason = rejection(status);
        if reason == SearchFailure::QueryRejected {
            let read = ArrClient::parse_json_response::<Value>(raw, ERRORS);
            let field = tokio::time::timeout(std::time::Duration::from_secs(2), read)
                .await
                .ok()
                .and_then(Result::ok)
                .as_ref()
                .map(rejected_field)
                .unwrap_or("unknown");
            let hint = match field {
                "page" => "Vérifiez la pagination Seerr.",
                "query" => "Vérifiez la validation du champ query dans Seerr.",
                "language" => "Vérifiez la langue configurée dans Seerr.",
                _ => "Vérifiez les journaux Seerr et proxy pour la route de recherche.",
            };
            let diagnostic = json!({"upstreamStatus":status.as_u16(),"page":page,
                "field":field,"nextCheck":hint,"causeVerified":false,
                "queryEncoding":"percentEncoded","queryBytes":query.len(),
                "containsWhitespace":query.chars().any(char::is_whitespace)});
            let body = json!({"error":hint,"reason":reason,"diagnostic":diagnostic});
            return Err((reason, (StatusCode::BAD_GATEWAY, Json(body))));
        }
        return Err((reason, error(StatusCode::BAD_GATEWAY, ERRORS.status)));
    }
    let response: SearchPage = ArrClient::parse_json_response(raw, ERRORS)
        .await
        .map_err(|e| (SearchFailure::InvalidResponse, e))?;
    project_page(response, page).map(Json).map_err(|reason| {
        (
            reason,
            error(StatusCode::BAD_GATEWAY, "Page Seerr incohérente"),
        )
    })
}

#[cfg(test)]
#[test]
fn distinguishes_search_failures_without_raw_responses() {
    assert_eq!(rejection(StatusCode::FORBIDDEN), SearchFailure::Forbidden);
    assert_eq!(
        rejection(StatusCode::TOO_MANY_REQUESTS),
        SearchFailure::RateLimited
    );
    let missing = rejection(StatusCode::NOT_FOUND);
    assert_eq!(missing, SearchFailure::EndpointNotFound);
    let rejected = rejection(StatusCode::BAD_REQUEST);
    assert_eq!(rejected, SearchFailure::QueryRejected);
    let unavailable = rejection(StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(unavailable, SearchFailure::ProviderUnavailable);
    let timed_out = rejection(StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(timed_out, SearchFailure::Timeout);
}

#[cfg(test)]
mod upstream_tests {
    use super::*;
    use axum::{routing::get, Router};

    #[test]
    fn seerr_search_encodes_reserved_characters_without_double_encoding() {
        assert_eq!(
            search_path("A B+C*D: E's (F) & 100%", 2),
            "/api/v1/search?query=A%20B%2BC%2AD%3A%20E%27s%20%28F%29%20%26%20100%25&page=2"
        );
    }

    #[test]
    fn search_page_preserves_only_consistent_provider_totals() {
        let project =
            |value, page| project_page(serde_json::from_value(value).unwrap(), page).unwrap();
        let row = json!({"id":8,"mediaType":"movie","title":"Example"});
        for (total, expected) in [
            (json!(42), json!(42)),
            (json!(null), Value::Null),
            (json!("42"), Value::Null),
            (json!(0), Value::Null),
            (json!(1), Value::Null),
        ] {
            let result = project(
                json!({"page":2,"totalPages":3,"totalResults":total,"results":[row]}),
                2,
            );
            assert_eq!(result["totalResults"], expected);
            assert_eq!(result["pageOutOfRange"], false);
        }
        let legacy = project(json!({"page":1,"totalPages":3,"results":[]}), 1);
        assert!(legacy["totalResults"].is_null());
        let empty = project(
            json!({"page":1,"totalPages":0,"totalResults":0,"results":[]}),
            1,
        );
        assert_eq!(empty["totalResults"], 0);
        assert_eq!(empty["pageOutOfRange"], false);
        let beyond = project(json!({"page":4,"totalPages":3,"results":[]}), 4);
        assert_eq!(beyond["pageOutOfRange"], true);
        let conflict = json!({"page":4,"totalPages":3,"results":[row]});
        assert_eq!(
            project_page(serde_json::from_value(conflict).unwrap(), 4),
            Err(SearchFailure::InvalidResponse)
        );
    }

    #[tokio::test]
    async fn search_preserves_query_and_page_and_classifies_provider_refusal() {
        let app = Router::new().route(
            "/api/v1/search",
            get(
                |uri: axum::http::Uri,
                 Query(params): Query<std::collections::HashMap<String, String>>| async move {
                    let page = params.get("page").unwrap();
                    assert_eq!(
                        uri.query().unwrap(),
                        format!(
                            "query=%C3%89t%C3%A9%20%26%20hiver%20%2B%20cin%C3%A9ma%3F&page={page}"
                        )
                    );
                    assert_eq!(
                        params.get("query").map(String::as_str),
                        Some("Été & hiver + cinéma?")
                    );
                    match params.get("page").map(String::as_str) {
                        Some("2") => (
                            StatusCode::OK,
                            Json(json!({"page":2,"totalPages":3,"results":[]})),
                        ),
                        Some("3") => (
                            StatusCode::BAD_REQUEST,
                            Json(json!({"message":"private upstream diagnostic"})),
                        ),
                        Some("5") => (
                            StatusCode::UNPROCESSABLE_ENTITY,
                            Json(json!({"errors":[{"path":"/query/page","message":"secret"}]})),
                        ),
                        Some("4") => (
                            StatusCode::OK,
                            Json(json!({"page":1,"totalPages":5,"results":[]})),
                        ),
                        _ => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({}))),
                    }
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let config = crate::router_tests::test_state(std::path::Path::new("/unused-test-config"));
        *config.seerr.write().await = Some(RadarrSettings {
            url: format!("http://{addr}"),
            api_key: "test-key".into(),
        });
        let params = |page| SearchQuery {
            query: "Été & hiver + cinéma?".into(),
            page: Some(page),
        };
        let success = search_detailed(config.clone(), params(2)).await;
        assert!(matches!(success, Ok(Json(value)) if value["page"] == 2));
        let rejected = search_detailed(config.clone(), params(3)).await;
        assert!(matches!(rejected, Err((SearchFailure::QueryRejected, _))));
        for (page, status, field) in [(3, 400, "unknown"), (5, 422, "page")] {
            let (_, (_, Json(body))) = search_detailed(config.clone(), params(page))
                .await
                .unwrap_err();
            assert_eq!(body["diagnostic"]["upstreamStatus"], status);
            assert_eq!(body["diagnostic"]["field"], field);
            assert_eq!(body["diagnostic"]["page"], page);
            assert_eq!(body["diagnostic"]["queryEncoding"], "percentEncoded");
            assert_eq!(body["diagnostic"]["containsWhitespace"], true);
            for private in ["secret", "private", "cinéma", "test-key"] {
                assert!(!body.to_string().contains(private));
            }
        }
        let mismatched = search_detailed(config, params(4)).await;
        assert!(matches!(
            mismatched,
            Err((SearchFailure::InvalidResponse, _))
        ));
        task.abort();
    }
}
