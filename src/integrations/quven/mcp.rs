//! Quven's remote MCP is a separate, profile-scoped, explicitly enabled provider.
//! Vision only initializes the session and discovers tools; it never invokes them.
use crate::{
    error,
    models::Shared,
    security::{crypto::encrypt_typed, network::safe_client_with_policy},
    ApiError,
};
use axum::{
    extract::State,
    http::{header, HeaderValue, StatusCode},
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;

const MAX_REPLY: usize = 512 * 1024;
const MAX_TOOLS: usize = 64;
const PROTOCOL: &str = "2025-03-26";
const READ_TOOLS: [&str; 5] = [
    "search_titles",
    "get_title",
    "recently_watched",
    "continue_watching",
    "get_watchlist",
];

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct McpSettings {
    api_key: String,
    #[serde(default)]
    pub(crate) url: String,
    pub(crate) enabled: bool,
    #[serde(default)]
    pub(crate) tools: Vec<String>,
}

impl McpSettings {
    fn validate(&self) -> Result<(), ApiError> {
        let key = self.api_key.as_bytes();
        if !(12..=256).contains(&key.len())
            || !self.api_key.starts_with("qva_")
            || !key
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(*byte, b'_' | b'-'))
        {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "Clé d'assistant Quven invalide",
            ));
        }
        if self.url.is_empty() || self.url.len() > 2048 {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "Adresse MCP Quven requise ou trop longue",
            ));
        }
        let parsed = url::Url::parse(&self.url)
            .map_err(|_| error(StatusCode::BAD_REQUEST, "Adresse MCP Quven invalide"))?;
        if !matches!(parsed.scheme(), "http" | "https")
            || parsed.host_str().is_none()
            || parsed.path() != "/mcp"
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
        {
            return Err(error(StatusCode::BAD_REQUEST, "Adresse MCP Quven invalide"));
        }
        Ok(())
    }

    fn origin(&self) -> Result<String, ApiError> {
        let mut origin = url::Url::parse(&self.url)
            .map_err(|_| error(StatusCode::BAD_REQUEST, "Adresse MCP Quven invalide"))?;
        origin.set_path("/");
        Ok(origin.to_string())
    }
}

fn mcp_error(status: StatusCode) -> ApiError {
    let message = match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => "Clé d'assistant Quven refusée",
        StatusCode::TOO_MANY_REQUESTS => "Limite MCP Quven atteinte",
        StatusCode::NOT_FOUND => "MCP Quven non disponible sur ce serveur",
        _ => "Réponse MCP Quven refusée",
    };
    error(StatusCode::BAD_GATEWAY, message)
}

fn parse_reply(content_type: &str, data: &[u8], id: i64) -> Result<Value, ApiError> {
    let invalid = || error(StatusCode::BAD_GATEWAY, "Réponse MCP Quven invalide");
    let payload: Value = if content_type.starts_with("text/event-stream") {
        let text = std::str::from_utf8(data).map_err(|_| invalid())?;
        text.lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .filter_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
            .find(|message| message.get("id").and_then(Value::as_i64) == Some(id))
            .ok_or_else(invalid)?
    } else if content_type.starts_with("application/json") {
        serde_json::from_slice(data).map_err(|_| invalid())?
    } else {
        return Err(invalid());
    };
    if payload["jsonrpc"] != "2.0"
        || payload["id"] != id
        || !payload["result"].is_object()
        || payload.get("error").is_some()
    {
        return Err(invalid());
    }
    Ok(payload["result"].clone())
}

#[path = "mcp/sse.rs"]
mod sse;
use sse::{has_sse_message, sensitive_session};

async fn exchange(
    client: &reqwest::Client,
    url: &str,
    key: &HeaderValue,
    session: Option<&str>,
    version: Option<&str>,
    input: Value,
) -> Result<(Value, Option<String>), ApiError> {
    let id = input.get("id").and_then(Value::as_i64);
    let mut request = client
        .post(url)
        .header(header::AUTHORIZATION, key.clone())
        .header(header::ACCEPT, "application/json, text/event-stream")
        .json(&input);
    if let Some(session) = session {
        request = request.header("Mcp-Session-Id", sensitive_session(session)?);
    }
    if let Some(version) = version {
        request = request.header("MCP-Protocol-Version", version);
    }
    let mut response = request
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "MCP Quven inaccessible"))?;
    if !response.status().is_success() {
        return Err(mcp_error(response.status()));
    }
    let session = response
        .headers()
        .get("mcp-session-id")
        .and_then(|header| header.to_str().ok())
        .filter(|value| {
            !value.is_empty()
                && value.len() <= 128
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        })
        .map(str::to_owned);
    if id.is_none() {
        return Ok((json!({}), session));
    }
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|header| header.to_str().ok())
        .unwrap_or("")
        .to_owned();
    if response
        .content_length()
        .is_some_and(|size| size > MAX_REPLY as u64)
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Réponse MCP Quven trop volumineuse",
        ));
    }
    let mut buffer = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Lecture MCP Quven interrompue"))?
    {
        if buffer.len().saturating_add(chunk.len()) > MAX_REPLY {
            return Err(error(
                StatusCode::BAD_GATEWAY,
                "Réponse MCP Quven trop volumineuse",
            ));
        }
        buffer.extend_from_slice(&chunk);
        if content_type.starts_with("text/event-stream")
            && has_sse_message(&buffer, id.unwrap_or_default())
        {
            return Ok((
                parse_reply(&content_type, &buffer, id.unwrap_or_default())?,
                session,
            ));
        }
    }
    Ok((
        parse_reply(&content_type, &buffer, id.unwrap_or_default())?,
        session,
    ))
}

fn project_tools(payload: &Value) -> Result<Value, ApiError> {
    let tools = payload
        .get("tools")
        .and_then(Value::as_array)
        .filter(|tools| tools.len() <= MAX_TOOLS)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Catalogue MCP Quven invalide"))?;
    if payload.get("nextCursor").is_some() {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Catalogue MCP Quven incomplet",
        ));
    }
    let mut discovered = Vec::new();
    let mut blocked = 0usize;
    for item in tools {
        let Some(name) = item.get("name").and_then(Value::as_str) else {
            return Err(error(StatusCode::BAD_GATEWAY, "Outil MCP Quven invalide"));
        };
        if READ_TOOLS.contains(&name) {
            if !discovered.contains(&name) {
                discovered.push(name);
            }
        } else {
            blocked += 1;
        }
    }
    Ok(json!({
        "connected": true,
        "readOnly": true,
        "tools": discovered,
        "blockedTools": blocked,
        "executionAllowed": false,
        "discoveryOnly": true
    }))
}

async fn probe(state: &Shared, settings: &McpSettings) -> Result<Value, ApiError> {
    settings.validate()?;
    let client = safe_client_with_policy(&settings.origin()?, state.network_policy).await?;
    let mut bearer = HeaderValue::from_str(&format!("Bearer {}", settings.api_key))
        .map_err(|_| error(StatusCode::BAD_REQUEST, "Clé MCP Quven invalide"))?;
    bearer.set_sensitive(true);
    let (initialized, session) = exchange(
        &client,
        &settings.url,
        &bearer,
        None,
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": PROTOCOL,
                "capabilities": {},
                "clientInfo": {"name": "Vision", "version": env!("CARGO_PKG_VERSION")}
            }
        }),
    )
    .await?;
    let version = initialized
        .get("protocolVersion")
        .and_then(Value::as_str)
        .filter(|value| matches!(*value, "2025-03-26" | "2025-06-18" | "2025-11-25"))
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Version MCP Quven incompatible"))?;
    if !initialized
        .get("capabilities")
        .is_some_and(Value::is_object)
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Initialisation MCP Quven invalide",
        ));
    }
    exchange(
        &client,
        &settings.url,
        &bearer,
        session.as_deref(),
        Some(version),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )
    .await?;
    let (listed, _) = exchange(
        &client,
        &settings.url,
        &bearer,
        session.as_deref(),
        Some(version),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}),
    )
    .await?;
    project_tools(&listed)
}

/// Quven MCP is distinct from the integration REST key and disabled by default.
pub(crate) async fn status(State(c): State<Shared>) -> Json<Value> {
    let saved = c.quven_mcp.read().await;
    Json(json!({
        "configured": saved.is_some(),
        "enabled": saved.as_ref().is_some_and(|settings| settings.enabled && !settings.url.is_empty()),
        "migrationRequired": saved.as_ref().is_some_and(|settings| settings.url.is_empty()),
        "url": saved.as_ref().filter(|settings| !settings.url.is_empty()).map(|settings| settings.url.as_str()),
        "tools": saved.as_ref().filter(|settings| settings.enabled && !settings.url.is_empty()).map(|settings| &settings.tools),
        "readOnly": true,
        "executionAllowed": false
    }))
}

/// Performs an explicitly requested, bounded, read-only MCP tool discovery.
pub(crate) async fn test(
    State(c): State<Shared>,
    Json(settings): Json<McpSettings>,
) -> Result<Json<Value>, ApiError> {
    Ok(Json(probe(&c, &settings).await?))
}

async fn persist(c: &Shared, settings: McpSettings) -> Result<(), ApiError> {
    let secret = c.access_token.as_deref().ok_or_else(|| {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Clé de chiffrement absente",
        )
    })?;
    let bytes = encrypt_typed(&settings, secret, b"quven-mcp-settings").map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Chiffrement MCP impossible",
        )
    })?;
    if let Some(parent) = c.quven_mcp_file.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Volume de configuration indisponible",
            )
        })?;
    }
    crate::storage::json_file::JsonFile::<()>::new(c.quven_mcp_file.clone())
        .save_bytes(&bytes)
        .await
        .map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Enregistrement MCP impossible",
            )
        })?;
    *c.quven_mcp.write().await = Some(settings);
    Ok(())
}

/// Persists the separately encrypted assistant key after successful discovery.
pub(crate) async fn save(
    State(c): State<Shared>,
    Json(settings): Json<McpSettings>,
) -> Result<Json<Value>, ApiError> {
    let revision = c.quven_mcp_revision.fetch_add(1, Ordering::SeqCst) + 1;
    let discovered = probe(&c, &settings).await?;
    let mut settings = settings;
    settings.tools = discovered["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    let _guard = c.quven_mcp_write_lock.lock().await;
    if c.quven_mcp_revision.load(Ordering::SeqCst) != revision {
        return Err(error(
            StatusCode::CONFLICT,
            "Configuration MCP modifiée entre-temps",
        ));
    }
    persist(&c, settings).await?;
    Ok(Json(json!({"saved":true,"discovery":discovered})))
}

/// Disables MCP without touching Quven's REST integration or requiring a key replay.
pub(crate) async fn disable(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    c.quven_mcp_revision.fetch_add(1, Ordering::SeqCst);
    let _guard = c.quven_mcp_write_lock.lock().await;
    let previous = c.quven_mcp.read().await.clone();
    if let Some(mut settings) = previous {
        settings.enabled = false;
        settings.tools.clear();
        persist(&c, settings).await?;
    }
    Ok(Json(json!({"enabled":false})))
}

#[cfg(test)]
#[path = "mcp/tests.rs"]
mod tests;
