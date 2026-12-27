use crate::{
    error, safe_client_with_policy,
    security::{crypto, network::NetworkPolicy},
    storage::json_file::JsonFile,
    ApiError, Shared,
};
use axum::{
    extract::State,
    http::{header, HeaderValue, StatusCode},
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const SETTINGS_PURPOSE: &[u8] = b"qbittorrent-settings";
const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;

#[derive(Deserialize, Serialize)]
pub(crate) struct ConnectionInput {
    url: String,
    username: String,
    password: String,
}

pub(crate) async fn test_connection(
    State(config): State<Shared>,
    Json(input): Json<ConnectionInput>,
) -> Result<Json<Value>, ApiError> {
    let items = read_torrents(&input, config.network_policy).await?;
    Ok(Json(json!({"ok":true,"count":items.len()})))
}

async fn read_torrents(
    input: &ConnectionInput,
    policy: NetworkPolicy,
) -> Result<Vec<Torrent>, ApiError> {
    let url = input.url.trim();
    if url.len() > 2048
        || !policy.valid_url(url)
        || input.username.trim().is_empty()
        || input.username.len() > 256
        || input.password.is_empty()
        || input.password.len() > 1024
    {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Adresse ou identifiants qBittorrent invalides",
        ));
    }
    let base = url.trim_end_matches('/');
    let client = safe_client_with_policy(url, policy).await?;
    let response = client
        .post(format!("{base}/api/v2/auth/login"))
        .header(header::REFERER, format!("{base}/"))
        .form(&[
            ("username", input.username.as_str()),
            ("password", input.password.as_str()),
        ])
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "qBittorrent inaccessible"))?;
    if response.status() != StatusCode::OK {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Authentification qBittorrent refusée",
        ));
    }
    let session = session_cookie(response.headers())
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Session qBittorrent absente"))?;
    let body = crate::http::bounded_body(
        response,
        4096,
        || {
            error(
                StatusCode::BAD_GATEWAY,
                "Authentification qBittorrent invalide",
            )
        },
        || {
            error(
                StatusCode::BAD_GATEWAY,
                "Authentification qBittorrent interrompue",
            )
        },
    )
    .await?;
    if !body.is_empty() && body != b"Ok." {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Authentification qBittorrent refusée",
        ));
    }
    let result = fetch_torrents(&client, base, session.clone()).await;
    let _ = client
        .post(format!("{base}/api/v2/auth/logout"))
        .header(header::REFERER, format!("{base}/"))
        .header(header::COOKIE, session)
        .send()
        .await;
    result
}

fn session_cookie(headers: &axum::http::HeaderMap) -> Option<HeaderValue> {
    let mut session = headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .filter_map(|value| value.split(';').next())
        .find(|cookie| {
            (cookie.starts_with("SID=") && cookie.len() > 4
                || cookie.starts_with("QBT_SID=") && cookie.len() > 8)
                && cookie.len() <= 8192
        })
        .and_then(|cookie| HeaderValue::from_str(cookie).ok())?;
    session.set_sensitive(true);
    Some(session)
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Torrent {
    #[serde(default)]
    pub(super) hash: Option<String>,
    name: String,
    state: String,
    progress: f64,
    size: i64,
    dlspeed: i64,
    upspeed: i64,
    ratio: f64,
    category: String,
}

async fn fetch_torrents(
    client: &reqwest::Client,
    base: &str,
    session: HeaderValue,
) -> Result<Vec<Torrent>, ApiError> {
    let unavailable = || error(StatusCode::BAD_GATEWAY, "Lecture qBittorrent impossible");
    let response = client
        .get(format!("{base}/api/v2/torrents/info"))
        .header(header::COOKIE, session)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| unavailable())?;
    let body =
        crate::http::bounded_body(response, MAX_RESPONSE_BYTES, unavailable, unavailable).await?;
    let mut items: Vec<Torrent> = serde_json::from_slice(&body).map_err(|_| unavailable())?;
    for item in &mut items {
        item.hash = item
            .hash
            .take()
            .filter(|hash| {
                matches!(hash.len(), 40 | 64) && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
            .map(|hash| hash.to_ascii_lowercase());
    }
    Ok(items)
}

fn settings_path(config: &Shared) -> std::path::PathBuf {
    config.file.with_file_name("qbittorrent.enc")
}

fn settings_token(config: &Shared) -> Result<&str, ApiError> {
    config.access_token.as_deref().ok_or_else(|| {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Code administrateur absent",
        )
    })
}

fn settings_error() -> ApiError {
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Configuration qBittorrent indisponible",
    )
}

async fn load_settings(config: &Shared) -> Result<Option<ConnectionInput>, ApiError> {
    match tokio::fs::read(settings_path(config)).await {
        Ok(bytes) => crypto::decrypt_typed(&bytes, settings_token(config)?, SETTINGS_PURPOSE)
            .map(Some)
            .ok_or_else(settings_error),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(settings_error()),
    }
}

pub(crate) async fn status(State(config): State<Shared>) -> Result<Json<Value>, ApiError> {
    let settings = load_settings(&config).await?;
    Ok(Json(json!({
        "configured": settings.is_some(),
        "url": settings.as_ref().map(|settings| &settings.url),
    })))
}

pub(crate) async fn save(
    State(config): State<Shared>,
    Json(mut input): Json<ConnectionInput>,
) -> Result<Json<Value>, ApiError> {
    input.url = input.url.trim().to_owned();
    read_torrents(&input, config.network_policy).await?;
    let bytes = crypto::encrypt_typed(&input, settings_token(&config)?, SETTINGS_PURPOSE)
        .map_err(|_| settings_error())?;
    let path = settings_path(&config);
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|_| settings_error())?;
    }
    JsonFile::<()>::new(path)
        .save_bytes(&bytes)
        .await
        .map_err(|_| settings_error())?;
    Ok(Json(json!({"saved":true})))
}

pub(crate) async fn read_summaries(config: &Shared) -> Result<Option<Vec<Torrent>>, ApiError> {
    let Some(settings) = load_settings(config).await? else {
        return Ok(None);
    };
    read_torrents(&settings, config.network_policy)
        .await
        .map(Some)
}

pub(crate) async fn torrents(State(config): State<Shared>) -> Result<Json<Value>, ApiError> {
    let Some(items) = read_summaries(&config).await? else {
        return Ok(Json(json!({"state":"unconfigured","items":[]})));
    };
    Ok(Json(json!({"state":"ok","items":items})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_cookie_accepts_legacy_and_new_names() {
        for cookie in ["SID=legacy", "QBT_SID=modern"] {
            let mut headers = axum::http::HeaderMap::new();
            headers.append(header::SET_COOKIE, HeaderValue::from_static("other=value"));
            headers.append(header::SET_COOKIE, HeaderValue::from_str(cookie).unwrap());
            let session = session_cookie(&headers).unwrap();
            assert_eq!(session.to_str().unwrap(), cookie);
            assert!(session.is_sensitive());
        }
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(header::SET_COOKIE, HeaderValue::from_static("SID="));
        assert!(session_cookie(&headers).is_none());
    }

    #[test]
    fn torrent_summary_excludes_private_upstream_fields() {
        let torrent: Torrent = serde_json::from_value(json!({
            "name":"Test","state":"downloading","progress":0.5,
            "size":100,"dlspeed":15,"upspeed":2,"ratio":0.25,"category":"test",
            "save_path":"/private","tracker":"secret","magnet_uri":"secret"
        }))
        .unwrap();
        let data = serde_json::to_value(torrent).unwrap();
        assert_eq!(data["progress"], 0.5);
        assert!(data.get("save_path").is_none());
        assert!(data.get("tracker").is_none());
        assert!(data.get("magnet_uri").is_none());
    }
}
