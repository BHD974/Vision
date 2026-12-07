use super::*;

#[path = "quven/cache.rs"]
pub(crate) mod cache;
#[path = "quven/client.rs"]
mod client;
#[path = "quven/improvable.rs"]
pub(crate) mod improvable;
#[path = "quven/inventory.rs"]
pub(crate) mod inventory;
#[path = "quven/mcp.rs"]
pub(crate) mod mcp;
#[path = "quven/models.rs"]
mod models;

use client::QuvenClient;
use models::{HistoryPage, LibraryList, ServerInfo, SessionList, Statistics};

const HISTORY_PAGE_SIZE: u64 = 50;
const MAX_HISTORY_OFFSET: u64 = 10_000_000;

async fn connected(c: &Shared) -> Result<QuvenClient, ApiError> {
    let settings = c
        .quven
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Quven non configuré"))?;
    QuvenClient::new(&settings, c.network_policy).await
}

async fn probe(s: &RadarrSettings, policy: NetworkPolicy) -> Result<ServerInfo, ApiError> {
    let server: ServerInfo = QuvenClient::new(s, policy)
        .await?
        .read(&Service::Quven.status_path())
        .await?;
    if server.api_version != 1 || server.server_id.is_empty() || server.server_id.len() > 128 {
        return Err(error(StatusCode::BAD_GATEWAY, "API Quven v1 non reconnue"));
    }
    Ok(server)
}

/// Returns Quven configuration status without exposing its integration key.
pub(crate) async fn status(State(c): State<Shared>) -> Json<Value> {
    crate::integration_settings::integration_settings_status(&c, Service::Quven).await
}

/// Tests a supplied Quven integration key without storing it.
pub(crate) async fn test(
    State(c): State<Shared>,
    Json(settings): Json<RadarrSettings>,
) -> Result<Json<ServerInfo>, ApiError> {
    Ok(Json(probe(&settings, c.network_policy).await?))
}

/// Saves Quven credentials encrypted after a successful read-only probe.
pub(crate) async fn save(
    State(c): State<Shared>,
    Json(settings): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    probe(&settings, c.network_policy).await?;
    let secret = c.access_token.as_deref().ok_or_else(|| {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Code administrateur absent",
        )
    })?;
    let encrypted = encrypt(&settings, secret)
        .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "Chiffrement impossible"))?;
    let mut guard = c.quven.write().await;
    if let Some(parent) = c.quven_file.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Volume /config indisponible",
            )
        })?;
    }
    crate::storage::json_file::JsonFile::<()>::new(c.quven_file.clone())
        .save_bytes(&encrypted)
        .await
        .map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Enregistrement Quven impossible",
            )
        })?;
    c.quven_cache.clear().await;
    *guard = Some(settings);
    Ok(Json(json!({"saved": true})))
}

/// Reads Quven server metadata.
pub(crate) async fn server(State(c): State<Shared>) -> Result<Json<ServerInfo>, ApiError> {
    let data: ServerInfo = connected(&c)
        .await?
        .read_cached("/api/integration/v1/server", &c.quven_cache)
        .await?;
    if data.api_version != 1 {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Version API Quven incompatible",
        ));
    }
    Ok(Json(data))
}

/// Reads Quven library summaries without media paths.
pub(crate) async fn libraries(State(c): State<Shared>) -> Result<Json<LibraryList>, ApiError> {
    Ok(Json(
        connected(&c)
            .await?
            .read_cached("/api/integration/v1/libraries", &c.quven_cache)
            .await?,
    ))
}

/// Reads Quven global catalogue counters.
pub(crate) async fn statistics(State(c): State<Shared>) -> Result<Json<Statistics>, ApiError> {
    Ok(Json(
        connected(&c)
            .await?
            .read_cached("/api/integration/v1/statistics", &c.quven_cache)
            .await?,
    ))
}

/// Reads Quven playback sessions and Quven-authorized optional viewer/device metadata.
pub(crate) async fn sessions(State(c): State<Shared>) -> Result<Json<SessionList>, ApiError> {
    Ok(Json(
        connected(&c)
            .await?
            .read_cached("/api/integration/v1/sessions", &c.quven_cache)
            .await?,
    ))
}

/// Reads the latest Quven playback history in bounded pages.
pub(crate) async fn history(
    State(c): State<Shared>,
    Path(offset): Path<u64>,
) -> Result<Json<HistoryPage>, ApiError> {
    if offset > MAX_HISTORY_OFFSET || offset % HISTORY_PAGE_SIZE != 0 {
        return Err(error(StatusCode::BAD_REQUEST, "Pagination Quven invalide"));
    }
    let path = format!("/api/integration/v1/history?limit={HISTORY_PAGE_SIZE}&offset={offset}");
    let result: HistoryPage = connected(&c)
        .await?
        .read_cached(&path, &c.quven_cache)
        .await?;
    if result.limit != HISTORY_PAGE_SIZE
        || result.offset != offset
        || result.items.len() > HISTORY_PAGE_SIZE as usize
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Pagination Quven incohérente",
        ));
    }
    Ok(Json(result))
}
