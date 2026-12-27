use super::remote::{bounded_json, SettingsFile};
use crate::{error, safe_client_with_policy, ApiError, Shared};
use axum::{
    extract::State,
    http::{HeaderValue, StatusCode},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const SETTINGS: SettingsFile = SettingsFile {
    filename: "transmission.enc",
    purpose: b"transmission-settings",
};
const SESSION: &str = "x-transmission-session-id";
const LEGACY_FIELDS: &[&str] = &[
    "hashString",
    "name",
    "status",
    "error",
    "percentDone",
    "sizeWhenDone",
    "rateDownload",
    "rateUpload",
    "uploadRatio",
];
const FIELDS: &[&str] = &[
    "hash_string",
    "name",
    "status",
    "error",
    "percent_done",
    "size_when_done",
    "rate_download",
    "rate_upload",
    "upload_ratio",
];

#[derive(Deserialize, Serialize)]
struct Settings {
    url: String,
    username: String,
    password: String,
}

#[derive(Deserialize)]
struct RpcTorrent {
    #[serde(alias = "hashString")]
    hash_string: String,
    name: String,
    status: u8,
    error: u8,
    #[serde(alias = "percentDone")]
    percent_done: f64,
    #[serde(alias = "sizeWhenDone")]
    size_when_done: u64,
    #[serde(alias = "rateDownload")]
    rate_download: u64,
    #[serde(alias = "rateUpload")]
    rate_upload: u64,
    #[serde(alias = "uploadRatio")]
    upload_ratio: f64,
}

#[derive(Deserialize)]
struct ResultList {
    torrents: Vec<RpcTorrent>,
}

#[derive(Serialize)]
pub(crate) struct Torrent {
    pub(super) hash: Option<String>,
    name: String,
    state: &'static str,
    progress: f64,
    size: u64,
    dlspeed: u64,
    upspeed: u64,
    ratio: f64,
}

impl From<RpcTorrent> for Torrent {
    fn from(item: RpcTorrent) -> Self {
        let state = match (item.error, item.status) {
            (1, _) => "warning",
            (2.., _) => "error",
            (_, 0) => "paused",
            (_, 1 | 3 | 5) => "queued",
            (_, 2) => "processing",
            (_, 4) => "downloading",
            (_, 6) => "uploading",
            _ => "unknown",
        };
        let hash = (matches!(item.hash_string.len(), 40 | 64)
            && item
                .hash_string
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit()))
        .then(|| item.hash_string.to_ascii_lowercase());
        Self {
            hash,
            name: item.name,
            state,
            progress: item.percent_done,
            size: item.size_when_done,
            dlspeed: item.rate_download,
            upspeed: item.rate_upload,
            ratio: item.upload_ratio,
        }
    }
}

pub(crate) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/settings/transmission", get(status).post(save))
        .route("/api/settings/transmission/test", post(test))
}

fn unavailable() -> ApiError {
    error(
        StatusCode::BAD_GATEWAY,
        "Transmission inaccessible ou réponse RPC invalide",
    )
}

async fn read(config: &Shared, settings: &Settings) -> Result<Vec<Torrent>, ApiError> {
    let url = settings.url.trim();
    if url.len() > 2048
        || settings.username.len() > 256
        || settings.password.len() > 1024
        || settings.username.is_empty() != settings.password.is_empty()
    {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Adresse ou identifiants Transmission invalides",
        ));
    }
    let client = safe_client_with_policy(url, config.network_policy).await?;
    let endpoint = format!("{}/transmission/rpc", url.trim_end_matches('/'));
    let modern = json!({"jsonrpc":"2.0","id":1,"method":"torrent_get","params":{"fields":FIELDS}});
    let legacy = json!({"method":"torrent-get","arguments":{"fields":LEGACY_FIELDS}});
    let mut session = None;
    let response: Value = rpc(&client, &endpoint, settings, &mut session, &modern).await?;
    let data = if response["result"].is_object() {
        response
    } else if matches!(response["error"]["code"].as_i64(), Some(-32600 | -32601))
        || response["result"].is_string()
    {
        rpc(&client, &endpoint, settings, &mut session, &legacy).await?
    } else {
        return Err(unavailable());
    };
    let payload = if data["result"] == "success" {
        data["arguments"].clone()
    } else {
        data["result"].clone()
    };
    let list: ResultList = serde_json::from_value(payload).map_err(|_| unavailable())?;
    Ok(list.torrents.into_iter().map(Torrent::from).collect())
}

async fn rpc(
    client: &reqwest::Client,
    endpoint: &str,
    settings: &Settings,
    session: &mut Option<HeaderValue>,
    body: &Value,
) -> Result<Value, ApiError> {
    for _ in 0..2 {
        let mut request = client.post(endpoint).json(body);
        if !settings.username.is_empty() {
            request = request.basic_auth(&settings.username, Some(&settings.password));
        }
        if let Some(session) = session.as_ref() {
            request = request.header(SESSION, session.clone());
        }
        let response = request.send().await.map_err(|_| unavailable())?;
        if response.status() == StatusCode::CONFLICT {
            let mut value = response
                .headers()
                .get(SESSION)
                .cloned()
                .ok_or_else(unavailable)?;
            value.set_sensitive(true);
            *session = Some(value);
            continue;
        }
        let response = response.error_for_status().map_err(|_| unavailable())?;
        return bounded_json(response, "Réponse Transmission invalide").await;
    }
    Err(unavailable())
}

pub(crate) async fn read_summaries(config: &Shared) -> Result<Option<Vec<Torrent>>, ApiError> {
    let Some(settings) = SETTINGS.load(config).await? else {
        return Ok(None);
    };
    read(config, &settings).await.map(Some)
}

async fn status(State(config): State<Shared>) -> Result<Json<Value>, ApiError> {
    let settings = SETTINGS.load::<Settings>(&config).await?;
    Ok(Json(json!({
        "configured":settings.is_some(),
        "url":settings.as_ref().map(|settings| &settings.url),
    })))
}

async fn test(
    State(config): State<Shared>,
    Json(settings): Json<Settings>,
) -> Result<Json<Value>, ApiError> {
    let items = read(&config, &settings).await?;
    Ok(Json(json!({"ok":true,"count":items.len()})))
}

async fn save(
    State(config): State<Shared>,
    Json(mut settings): Json<Settings>,
) -> Result<Json<Value>, ApiError> {
    settings.url = settings.url.trim().to_owned();
    read(&config, &settings).await?;
    SETTINGS.save(&config, &settings).await?;
    Ok(Json(json!({"saved":true})))
}
