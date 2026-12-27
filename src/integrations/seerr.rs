#[path = "seerr/search_read.rs"]
mod search_read;
pub(crate) use search_read::search_detailed;
#[path = "seerr/discovery.rs"]
mod discovery;
pub(crate) use discovery::personal::recommend;
pub(crate) use discovery::{discovery_trending, gateway_trends};
#[path = "seerr/account.rs"]
mod account;
#[path = "seerr/recent.rs"]
mod recent;
pub(crate) use recent::recently_added;
#[path = "seerr/destinations.rs"]
mod destinations;
#[path = "seerr/intent.rs"]
mod intent;
use crate::{
    arr_client::{ArrClient, ReadErrors},
    error,
    integration_settings::{integration_settings_status, persist_integration_settings},
    models::{RadarrSettings, Shared},
    service::Service,
    ApiError,
};
pub(crate) use account::{account, read_account};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
pub(crate) use destinations::{list_destinations, read_destinations};
pub(crate) use intent::{
    create_inner, create_request, diagnostic_guards, read_media_options, require_confirmation,
    validate_intent, DelegatedSelection, RequestIntent,
};
use serde::Deserialize;
use serde_json::{json, Value};

const ERRORS: ReadErrors = ReadErrors {
    transport: "Seerr inaccessible",
    status: "Seerr a refusé la connexion",
    json: "Réponse Seerr invalide",
};

/// Returns Seerr configuration metadata without its API key.
pub(crate) async fn status(State(config): State<Shared>) -> Json<Value> {
    integration_settings_status(&config, Service::Seerr).await
}

async fn verify(config: &Shared, settings: &RadarrSettings) -> Result<(), ApiError> {
    if settings.url.len() > 2048
        || !config.network_policy.valid_url(&settings.url)
        || settings.api_key.trim().is_empty()
        || settings.api_key.len() > 512
    {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Adresse ou clé Seerr invalide",
        ));
    }
    let client = ArrClient::new(settings, config.network_policy).await?;
    let account: Value = client
        .get_json(&Service::Seerr.status_path(), ERRORS)
        .await?;
    if account
        .get("id")
        .and_then(Value::as_i64)
        .is_none_or(|id| id <= 0)
    {
        return Err(error(StatusCode::BAD_GATEWAY, "Compte Seerr non identifié"));
    }
    Ok(())
}

/// Checks Seerr credentials against the authenticated account endpoint.
pub(crate) async fn test(
    State(config): State<Shared>,
    Json(settings): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    verify(&config, &settings).await?;
    Ok(Json(json!({"connected": true, "service": "seerr"})))
}

/// Persists encrypted Seerr credentials after successful authentication.
pub(crate) async fn save(
    State(config): State<Shared>,
    Json(settings): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    verify(&config, &settings).await?;
    let _request_guard = config.seerr_request_lock.lock().await;
    let mut stored = config.seerr.write().await;
    persist_integration_settings(&config, &settings, Service::Seerr).await?;
    *stored = Some(settings);
    Ok(Json(json!({"saved": true})))
}

const MAX_QUERY_BYTES: usize = 200;
/// Upper page bound shared by the UI and the gateway.
pub(crate) const MAX_PAGE: u32 = 500;

#[derive(Deserialize)]
pub(crate) struct SearchQuery {
    query: String,
    page: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchResponse {
    page: u32,
    total_pages: u32,
    results: Vec<Value>,
}

fn project_result(item: &Value) -> Option<Value> {
    let id = item.get("id")?.as_u64().filter(|id| *id > 0)?;
    let kind = item.get("mediaType")?.as_str()?;
    let (title_key, date_key, original) = match kind {
        "movie" => ("title", "releaseDate", "originalTitle"),
        "tv" => ("name", "firstAirDate", "originalName"),
        _ => return None,
    };
    let title = item
        .get(title_key)?
        .as_str()
        .filter(|s| !s.trim().is_empty())?;
    let poster = item
        .get("posterPath")
        .and_then(Value::as_str)
        .filter(|path| {
            path.starts_with('/')
                && path.len() <= 200
                && path[1..]
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
        });
    let info = item.get("mediaInfo");
    Some(json!({
        "id": id,
        "mediaType": kind,
        "title": title,
        "originalTitle": item.get(original).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty() && s.len() <= 512),
        "date": item.get(date_key).and_then(Value::as_str),
        "overview": item.get("overview").and_then(Value::as_str),
        "posterPath": poster,
        "status": info.and_then(|v| v.get("status")).and_then(Value::as_u64),
        "status4k": info.and_then(|v| v.get("status4k")).and_then(Value::as_u64)
    }))
}

/// Searches Seerr for movies and series without modifying upstream state.
pub(crate) async fn search(
    State(config): State<Shared>,
    Query(params): Query<SearchQuery>,
) -> Result<Json<Value>, ApiError> {
    search_detailed(config, params).await.map_err(|(_, e)| e)
}

/// Reads details for a single movie or series using a validated TMDb identity.
pub(crate) async fn details(
    State(config): State<Shared>,
    Path((kind, id)): Path<(String, u64)>,
) -> Result<Json<Value>, ApiError> {
    if !matches!(kind.as_str(), "movie" | "tv") || id == 0 {
        return Err(error(StatusCode::BAD_REQUEST, "Identité Seerr invalide"));
    }
    let settings = config
        .seerr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Seerr non configuré"))?;
    let client = ArrClient::new(&settings, config.network_policy).await?;
    let path = format!("/api/v1/{kind}/{id}");
    let mut item: Value = client.get_json(&path, ERRORS).await?;
    if item.get("id").and_then(Value::as_u64) != Some(id) {
        return Err(error(StatusCode::BAD_GATEWAY, "Identité Seerr incohérente"));
    }
    let object = item
        .as_object_mut()
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Réponse Seerr invalide"))?;
    object.insert("mediaType".into(), json!(kind));
    let mut result = project_result(&item)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Média Seerr invalide"))?;
    result["seasons"] = project_seasons(&item);
    Ok(Json(result))
}

fn project_seasons(item: &Value) -> Value {
    let seasons: Vec<_> = item
        .get("seasons")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|season| {
            let number = season.get("seasonNumber")?.as_u64()?;
            Some(json!({
                "seasonNumber": number,
                "name": season.get("name").and_then(Value::as_str),
                "episodeCount": season.get("episodeCount").and_then(Value::as_u64)
            }))
        })
        .collect();
    json!(seasons)
}

#[derive(Deserialize)]
pub(crate) struct RequestQuery {
    page: Option<u32>,
}

#[derive(Deserialize)]
struct RequestList {
    #[serde(rename = "pageInfo")]
    page_info: Option<Value>,
    results: Vec<Value>,
}

#[path = "seerr/season_coverage.rs"]
mod coverage;

fn project_request(item: &Value) -> Option<Value> {
    let id = item.get("id")?.as_u64().filter(|id| *id > 0)?;
    let kind = item.get("type")?.as_str()?;
    if !matches!(kind, "movie" | "tv") {
        return None;
    }
    let media = item.get("media")?;
    let tmdb_id = media.get("tmdbId")?.as_u64().filter(|id| *id > 0)?;
    let seasons: Vec<_> = item
        .get("seasons")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|season| {
            Some(json!({
                "seasonNumber": season.get("seasonNumber")?.as_u64()?,
                "status": season.get("status").and_then(Value::as_u64)
            }))
        })
        .collect();
    Some(json!({
        "id": id,
        "mediaType": kind,
        "tmdbId": tmdb_id,
        "mediaStatus": media.get("status").and_then(Value::as_u64),
        "mediaStatus4k": media.get("status4k").and_then(Value::as_u64),
        "status": item.get("status").and_then(Value::as_u64),
        "is4k": item.get("is4k").and_then(Value::as_bool),
        "createdAt": item.get("createdAt").and_then(Value::as_str),
        "seasonCoverageKnown":kind == "tv" && coverage::season_coverage(item, &seasons),
        "seasons": seasons
    }))
}

const REQUEST_PAGE_SIZE: u64 = 20;

/// Lists existing Seerr requests without exposing requester account information.
/// Reuses the sanitized first-page Seerr request reader for Gateway context.
pub(crate) async fn gateway_page_one(c: Shared) -> Result<Value, ApiError> {
    gateway_page(c, 1).await
}

/// Returns one sanitized page without account metadata.
pub(crate) async fn gateway_page(c: Shared, page: u32) -> Result<Value, ApiError> {
    let query = RequestQuery { page: Some(page) };
    let Json(value) = requests(State(c), Query(query)).await?;
    Ok(value)
}

pub(crate) async fn requests(
    State(config): State<Shared>,
    Query(params): Query<RequestQuery>,
) -> Result<Json<Value>, ApiError> {
    let page = params.page.unwrap_or(1);
    if !(1..=MAX_PAGE).contains(&page) {
        return Err(error(StatusCode::BAD_REQUEST, "Page Seerr invalide"));
    }
    let settings = config
        .seerr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Seerr non configuré"))?;
    let client = ArrClient::new(&settings, config.network_policy).await?;
    let response: RequestList = client
        .get_json_with_query(
            "/api/v1/request",
            &[
                ("take", REQUEST_PAGE_SIZE),
                ("skip", u64::from(page - 1) * REQUEST_PAGE_SIZE),
            ],
            ERRORS,
        )
        .await?;
    let info = response.page_info.as_ref();
    let total = info.and_then(|v| v["results"].as_u64());
    let pages = info
        .and_then(|v| v["pages"].as_u64())
        .or_else(|| total.map(|n| n.div_ceil(REQUEST_PAGE_SIZE)));
    let has_more = pages.map_or(response.results.len() as u64 == REQUEST_PAGE_SIZE, |n| {
        u64::from(page) < n
    });
    let results: Vec<_> = response
        .results
        .iter()
        .filter_map(project_request)
        .collect();
    Ok(Json(json!({
        "page": page,
        "hasMore": has_more, "total":total, "totalPages":pages,
        "results": results
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Router};

    #[test]
    fn request_projection_requires_identity_and_hides_requester() {
        let request = project_request(&json!({
            "id": 7, "type": "tv", "media": {"tmdbId": 42},
            "status": 1, "is4k": false,
            "requestedBy": {"email": "private"},
            "seasons": [{"seasonNumber": 2, "status": 1}]
        }))
        .unwrap();
        assert_eq!(request["tmdbId"], 42);
        assert_eq!(request["seasons"][0]["seasonNumber"], 2);
        assert!(request.get("requestedBy").is_none());
        assert!(project_request(&json!({"id": 7, "type": "tv"})).is_none());
    }

    #[test]
    fn season_projection_preserves_specials_and_omits_private_data() {
        let seasons = project_seasons(&json!({"seasons": [
            {"seasonNumber": 0, "episodeCount": 2, "private": "hidden"},
            {"seasonNumber": 1, "episodeCount": 8},
            {"seasonNumber": -1}
        ]}));
        assert_eq!(seasons[0]["seasonNumber"], 0);
        assert_eq!(seasons[1]["episodeCount"], 8);
        assert!(seasons[0].get("private").is_none());
        assert_eq!(seasons.as_array().unwrap().len(), 2);
    }

    #[test]
    fn search_projection_excludes_people_and_private_fields() {
        assert!(project_result(&json!({"id": 1, "mediaType": "person"})).is_none());
        let item = project_result(&json!({
            "id": 42, "mediaType": "movie", "title": "Example",
            "posterPath": "//evil.example/a.jpg",
            "mediaInfo": {"status": 5, "requests": [{"secret": "private"}]}
        }))
        .unwrap();
        assert_eq!(item["status"], 5);
        assert!(item["posterPath"].is_null());
        assert!(item.get("mediaInfo").is_none());
    }

    #[tokio::test]
    async fn connection_requires_authenticated_identity() {
        let app = Router::new().route(
            "/api/v1/auth/me",
            get(|headers: axum::http::HeaderMap| async move {
                if headers
                    .get("X-Api-Key")
                    .is_some_and(|value| value == "valid-key")
                {
                    Json(json!({"id": 42}))
                } else {
                    Json(json!({"message": "not authenticated"}))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let config = crate::router_tests::test_state(std::path::Path::new("/unused-test-config"));
        let settings = RadarrSettings {
            url: format!("http://{addr}"),
            api_key: "valid-key".into(),
        };
        verify(&config, &settings).await.unwrap();
        assert!(verify(
            &config,
            &RadarrSettings {
                api_key: "invalid-key".into(),
                ..settings
            }
        )
        .await
        .is_err());
        task.abort();
    }
}
