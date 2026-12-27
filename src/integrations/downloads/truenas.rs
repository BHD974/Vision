//! TrueNAS 25.10 read-only capacity over authenticated JSON-RPC.
use super::{remote::SettingsFile, unraid::StoredConsent};
use crate::{error, security::network::private_destination, ApiError, Shared};
use axum::{extract::State, http::StatusCode, Json};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite};
use tokio_tungstenite::{
    client_async_tls_with_config,
    tungstenite::{protocol::WebSocketConfig, Message},
    Connector, WebSocketStream,
};

const MAX_MESSAGE: usize = 256 * 1024;
const MAX_CERT: u64 = 64 * 1024;
const MAX_POOLS: usize = 128;
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;
const DEADLINE: Duration = Duration::from_secs(15);
const CA_PATH: &str = "/run/secrets/truenas-ca.der";

/// Encrypted, purpose-separated settings for the independent pool reader.
pub(crate) const SETTINGS: SettingsFile = SettingsFile {
    filename: "sentinel-truenas.enc",
    purpose: b"sentinel-truenas-settings",
};

/// Administrator-supplied origin and API identity, never returned as a unit.
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Connection {
    url: String,
    username: String,
    api_key: String,
}

fn valid(input: &Connection) -> bool {
    input.url.starts_with("https://")
        && input.url.len() <= 2048
        && !input.username.is_empty()
        && input.username.len() <= 256
        && !input.username.chars().any(char::is_control)
        && !input.api_key.is_empty()
        && input.api_key.len() <= 1024
        && !input
            .api_key
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
}

async fn connector() -> Option<Connector> {
    let file = tokio::fs::File::open(CA_PATH).await.ok()?;
    let mut der = Vec::new();
    file.take(MAX_CERT + 1).read_to_end(&mut der).await.ok()?;
    if der.len() as u64 > MAX_CERT {
        return None;
    }
    let mut roots = rustls::RootCertStore::empty();
    roots.add(der.into()).ok()?;
    let provider = rustls::crypto::ring::default_provider();
    let config = rustls::ClientConfig::builder_with_provider(provider.into())
        .with_safe_default_protocol_versions()
        .ok()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Some(Connector::Rustls(config.into()))
}

fn project(result: &Value) -> Option<Value> {
    let pools = result.as_array()?;
    if pools.is_empty() || pools.len() > MAX_POOLS {
        return None;
    }
    let mut rows = Vec::new();
    for pool in pools {
        let size = pool["size"].as_u64()?;
        let free = pool["free"].as_u64()?;
        if size == 0 || size > MAX_SAFE_INTEGER || free > size {
            return None;
        }
        rows.push(json!({"size":size,"free":free}));
    }
    Some(json!({"state":"measured","observedAt":crate::now(),"data":rows}))
}

async fn rpc<S: AsyncRead + AsyncWrite + Unpin>(
    ws: &mut WebSocketStream<S>,
    id: u64,
    method: &str,
    params: Value,
) -> Option<Value> {
    let request = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
    ws.send(Message::text(request.to_string())).await.ok()?;
    for _ in 0..8 {
        match ws.next().await?.ok()? {
            Message::Text(text) => {
                let mut reply: Value = serde_json::from_str(&text).ok()?;
                if reply["jsonrpc"] != "2.0"
                    || reply["id"].as_u64() != Some(id)
                    || reply.get("error").is_some()
                {
                    return None;
                }
                return Some(reply.get_mut("result")?.take());
            }
            Message::Ping(_) | Message::Pong(_) => continue,
            Message::Binary(_) | Message::Close(_) | Message::Frame(_) => return None,
        }
    }
    None
}

async fn exchange<S: AsyncRead + AsyncWrite + Unpin>(
    ws: &mut WebSocketStream<S>,
    input: &Connection,
) -> Option<Value> {
    let credentials = json!([{"mechanism":"API_KEY_PLAIN","username":input.username,
        "api_key":input.api_key,"login_options":{"user_info":false}}]);
    let auth = rpc(ws, 1, "auth.login_ex", credentials).await?;
    if auth["response_type"] != "SUCCESS" {
        return Some(json!({"state":"denied"}));
    }
    let params = json!([[],{"select":["size","free"],"limit":MAX_POOLS+1}]);
    let result = rpc(ws, 2, "pool.query", params).await?;
    project(&result)
}

async fn read(input: &Connection, address: std::net::SocketAddr) -> Option<Value> {
    let mut url = url::Url::parse(&input.url).ok()?;
    url.set_scheme("wss").ok()?;
    url.set_path("/api/current");
    let tls = connector().await?;
    let socket = tokio::net::TcpStream::connect(address).await.ok()?;
    let config = WebSocketConfig::default()
        .max_frame_size(Some(MAX_MESSAGE))
        .max_message_size(Some(MAX_MESSAGE));
    let (mut ws, _) = client_async_tls_with_config(url.as_str(), socket, Some(config), Some(tls))
        .await
        .ok()?;
    let result = exchange(&mut ws, input).await;
    let _ = ws.close(None).await;
    result
}

async fn measure(c: &Shared, input: &Connection) -> Result<Json<Value>, ApiError> {
    if !valid(input) {
        return Err(error(StatusCode::BAD_REQUEST, "Connexion TrueNAS invalide"));
    }
    let (_, address) = private_destination(&input.url, c.network_policy).await?;
    let result = tokio::time::timeout(DEADLINE, read(input, address)).await;
    Ok(Json(
        result
            .ok()
            .flatten()
            .unwrap_or_else(|| json!({"state":"unavailable"})),
    ))
}

fn admit(c: &Shared) -> Result<tokio::sync::OwnedSemaphorePermit, ApiError> {
    c.truenas_save_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| {
            error(
                StatusCode::CONFLICT,
                "Lecture ou enregistrement TrueNAS déjà en cours",
            )
        })
}

/// Returns only non-secret saved connection metadata.
pub(crate) async fn status(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let saved = SETTINGS.load::<Connection>(&c).await?;
    Ok(Json(json!({
        "configured":saved.is_some(),"url":saved.as_ref().map(|s| &s.url),
        "readOnly":true,"connectionVerified":false
    })))
}

/// Tests the supplied credentials using the existing fixed capacity query.
pub(crate) async fn test(
    State(c): State<Shared>,
    Json(input): Json<Connection>,
) -> Result<Json<Value>, ApiError> {
    let _permit = admit(&c)?;
    measure(&c, &input).await
}

/// Saves credentials only after a measured, redacted response.
pub(crate) async fn save(
    State(c): State<Shared>,
    Json(mut input): Json<Connection>,
) -> Result<Json<Value>, ApiError> {
    let permit = admit(&c)?;
    tokio::spawn(async move {
        // Keep admission until an accepted settings write has settled.
        let _permit = permit;
        input.url = input.url.trim().to_owned();
        let mut report = measure(&c, &input).await?.0;
        let verified = report["state"] == "measured";
        if verified {
            SETTINGS.save(&c, &input).await?;
        }
        report["saved"] = json!(verified);
        Ok(Json(report))
    })
    .await
    .map_err(|_| error(StatusCode::BAD_GATEWAY, "Enregistrement TrueNAS interrompu"))?
}

/// Reads the encrypted connection only after explicit one-shot consent.
pub(crate) async fn configured_capacity(
    State(c): State<Shared>,
    Json(input): Json<StoredConsent>,
) -> Result<Json<Value>, ApiError> {
    if !input.consent {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Accord de lecture TrueNAS requis",
        ));
    }
    read_stored(&c, None).await
}

/// Reads only the encrypted connection approved in this plan revision.
pub(crate) async fn scheduled_capacity(
    c: Shared,
    revision: u64,
    binding: String,
) -> Result<Json<Value>, ApiError> {
    read_stored(&c, Some((revision, &binding))).await
}

async fn read_stored(c: &Shared, expected: Option<(u64, &str)>) -> Result<Json<Value>, ApiError> {
    let _permit = admit(c)?;
    let Some(settings) = SETTINGS.load::<Connection>(c).await? else {
        return Ok(Json(json!({"state":"notConfigured"})));
    };
    if let Some((revision, expected)) = expected {
        if !super::nas_monitor::admitted(c, &SETTINGS, revision, expected).await? {
            return Ok(Json(json!({"state":"changed"})));
        }
    }
    let report = measure(c, &settings).await?;
    if SETTINGS.load::<Connection>(c).await?.as_ref() != Some(&settings) {
        return Ok(Json(json!({"state":"changed"})));
    }
    Ok(report)
}

#[cfg(test)]
#[path = "truenas_tests.rs"]
mod tests;
