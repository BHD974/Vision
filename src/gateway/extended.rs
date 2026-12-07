use super::*;
use axum::extract::State;
use std::time::Duration;

const READ_TIMEOUT: Duration = Duration::from_secs(12);

/// Reports aggregate Plex/Quven sessions without viewer, device, media paths or user identifiers.
pub(crate) async fn playback(State(c): State<Shared>) -> Json<Value> {
    let (plex, quven) = tokio::join!(
        tokio::time::timeout(READ_TIMEOUT, crate::plex::active_sessions(State(c.clone()))),
        tokio::time::timeout(READ_TIMEOUT, crate::quven::sessions(State(c.clone()))),
    );
    let plex = match plex {
        Ok(Ok(Json(value))) => json!({
            "availability":if value.get("configured").and_then(Value::as_bool)==Some(false){"unconfigured"}else if value.get("sessions").and_then(Value::as_array).is_some(){"confirmed"}else{"partial"},
            "activeSessions":value.get("sessions").and_then(Value::as_array).map(Vec::len)
        }),
        _ => json!({"availability":"unavailable","activeSessions":null}),
    };
    let quven = match quven {
        Ok(Ok(Json(value))) => {
            let value = serde_json::to_value(value).unwrap_or(Value::Null);
            json!({"availability":if value.get("items").and_then(Value::as_array).is_some(){"confirmed"}else{"partial"},"activeSessions":value.get("items").and_then(Value::as_array).map(Vec::len)})
        }
        _ => json!({"availability":"unavailable","activeSessions":null}),
    };
    Json(json!({"plex":plex,"quven":quven,"viewerDetails":false}))
}

/// Reports selected logical storage totals only, never root paths or NAS disk details.
pub(crate) async fn storage(State(c): State<Shared>) -> Json<Value> {
    match tokio::time::timeout(READ_TIMEOUT, crate::radarr_catalog::radarr_movies(State(c))).await {
        Ok(Ok(Json(value))) => {
            let inventory = value.get("storage").unwrap_or(&Value::Null);
            Json(
                json!({"availability":if inventory.is_object(){"confirmed"}else{"partial"},"source":"radarr","logicalOnly":true,
                "fileCount":inventory.get("fileCount"),"knownBytes":inventory.get("knownBytes"),
                "completeBytes":inventory.get("completeBytes"),"duplicateCount":inventory.get("duplicateCount"),
                "codecs":inventory.get("codecs"),"resolutions":inventory.get("resolutions")}),
            )
        }
        _ => Json(json!({"availability":"unavailable","source":"radarr","logicalOnly":true})),
    }
}

/// Reuses Tdarr Free read endpoints without passing raw worker or server metadata to assistants.
pub(crate) async fn tdarr(State(c): State<Shared>) -> Json<Value> {
    let (nodes, resources) = tokio::join!(
        tokio::time::timeout(READ_TIMEOUT, crate::tdarr::nodes(State(c.clone()))),
        tokio::time::timeout(READ_TIMEOUT, crate::tdarr::resources(State(c.clone()))),
    );
    let nodes = match nodes {
        Ok(Ok(Json(value))) => {
            json!({"availability":"confirmed","registeredNodes":value.get("registeredNodes")})
        }
        _ => json!({"availability":"unavailable","registeredNodes":null}),
    };
    let resources = match resources {
        Ok(Ok(Json(value))) => {
            json!({"availability":"confirmed","cpuPercent":value.pointer("/os/cpuPerc"),
            "memoryUsedGB":value.pointer("/os/memUsedGB"),"memoryTotalGB":value.pointer("/os/memTotalGB")})
        }
        _ => json!({"availability":"unavailable"}),
    };
    Json(json!({"nodes":nodes,"resources":resources}))
}

/// Reuses Seerr's already sanitized request projection, omitting requester and identifiers.
pub(crate) async fn requests(State(c): State<Shared>) -> Json<Value> {
    match tokio::time::timeout(READ_TIMEOUT, crate::seerr::gateway_page_one(c)).await {
        Ok(Ok(value)) => {
            let items =
                value.get("results").and_then(Value::as_array).map(|items| {
                    items.iter().take(20).map(|item| json!({
                    "id":item.get("id"),"type":item.get("type"),"tmdbId":item.get("tmdbId"),
                    "status":item.get("status"),"is4k":item.get("is4k")
                })).collect::<Vec<_>>()
                });
            Json(json!({"availability":"confirmed","results":items,"page":1,
                "hasMore":value.get("hasMore"),"sampleLimit":20}))
        }
        _ => Json(json!({"availability":"unavailable","results":null})),
    }
}

/// Exposes only global quality groups, not per-library folder names or file paths.
pub(crate) async fn objectives(State(c): State<Shared>) -> Json<Value> {
    let (radarr, sonarr) = tokio::join!(
        crate::objectives::get_quality_objectives(State(c.clone())),
        crate::objectives::get_sonarr_objectives(State(c)),
    );
    let radarr = match radarr {
        Ok(Json(value)) => json!({"availability":"confirmed","groups":value.get("groups")}),
        _ => json!({"availability":"unavailable","groups":null}),
    };
    let sonarr = match sonarr {
        Ok(Json(value)) => json!({"availability":"confirmed","groups":value.get("groups")}),
        _ => json!({"availability":"unavailable","groups":null}),
    };
    Json(json!({"radarr":radarr,"sonarr":sonarr,"scope":"global"}))
}
