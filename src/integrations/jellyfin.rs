use super::*;

const MAX_JSON_BYTES: usize = 1024 * 1024;
fn valid_settings(s: &RadarrSettings, policy: NetworkPolicy) -> bool {
    s.url.len() <= 2048
        && policy.valid_url(&s.url)
        && !s.api_key.is_empty()
        && s.api_key.len() <= 512
        && s.api_key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn authorization(s: &RadarrSettings) -> Result<header::HeaderValue, ApiError> {
    let mut auth=header::HeaderValue::from_str(&format!(
        "MediaBrowser Client=\"Vision\", Device=\"ArrManager\", DeviceId=\"arrmanager\", Version=\"{}\", Token=\"{}\"",env!("CARGO_PKG_VERSION"),s.api_key
    )).map_err(|_| error(StatusCode::BAD_REQUEST,"Clé Jellyfin invalide"))?;
    auth.set_sensitive(true);
    Ok(auth)
}

#[cfg(test)]
#[path = "jellyfin/version_tests.rs"]
mod version_tests;

fn valid_item_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn poster_url(id: Option<&str>) -> Option<String> {
    id.filter(|id| valid_item_id(id))
        .map(|id| format!("/api/jellyfin/poster/{id}"))
}

#[path = "jellyfin/personal.rs"]
mod personal;
pub(crate) use personal::personal_playback;

#[path = "jellyfin/poster.rs"]
mod poster;
pub(crate) use poster::image as poster;

/// Modern Jellyfin authorization; credentials are never sent in URLs or returned to the browser.
async fn read(s: &RadarrSettings, path: &str, policy: NetworkPolicy) -> Result<Value, ApiError> {
    if !valid_settings(s, policy) || !path.starts_with('/') {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Adresse ou clé Jellyfin invalide",
        ));
    }
    let auth = authorization(s)?;
    let mut response = safe_client_with_policy(&s.url, policy)
        .await?
        .get(format!("{}{}", s.url.trim_end_matches('/'), path))
        .header(header::AUTHORIZATION, auth)
        .header(header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Jellyfin inaccessible"))?;
    if !response.status().is_success() {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Jellyfin a refusé la connexion",
        ));
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAX_JSON_BYTES as u64)
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Réponse Jellyfin trop volumineuse",
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Réponse Jellyfin interrompue"))?
    {
        if bytes.len().saturating_add(chunk.len()) > MAX_JSON_BYTES {
            return Err(error(
                StatusCode::BAD_GATEWAY,
                "Réponse Jellyfin trop volumineuse",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes)
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Réponse Jellyfin invalide"))
}
async fn probe(s: &RadarrSettings, policy: NetworkPolicy) -> Result<Value, ApiError> {
    let info = read(s, "/System/Info", policy).await?;
    let id = info
        .get("Id")
        .and_then(Value::as_str)
        .filter(|x| !x.is_empty() && x.len() <= 256)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Serveur Jellyfin non identifié"))?;
    Ok(json!({"connected":true,"service":"jellyfin","serverId":id,
        "name":info.get("ServerName").and_then(Value::as_str),
        "version":info.get("Version").and_then(Value::as_str)}))
}
pub(crate) async fn status(State(c): State<Shared>) -> Json<Value> {
    let s = c.jellyfin.read().await;
    Json(json!({"configured":s.is_some(),"url":s.as_ref().map(|settings|&settings.url)}))
}
pub(crate) async fn test(
    State(c): State<Shared>,
    Json(s): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    Ok(Json(probe(&s, c.network_policy).await?))
}
pub(crate) async fn save(
    State(c): State<Shared>,
    Json(s): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    probe(&s, c.network_policy).await?;
    let token = c.access_token.as_deref().ok_or_else(|| {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Code administrateur absent",
        )
    })?;
    let encrypted = encrypt(&s, token)
        .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "Chiffrement impossible"))?;
    if let Some(parent) = c.jellyfin_file.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Volume /config indisponible",
            )
        })?;
    }
    let _history_guard = c.gateway.history_lock.lock().await;
    let mut guard = c.jellyfin.write().await;
    if guard
        .as_ref()
        .is_none_or(|old| old.url != s.url || old.api_key != s.api_key)
    {
        crate::gateway::personal_identity::invalidate_locked(&c, &["personal-jellyfin-index.json"])
            .await?;
    }
    crate::storage::json_file::JsonFile::<()>::new(c.jellyfin_file.clone())
        .save_bytes(&encrypted)
        .await
        .map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Enregistrement Jellyfin impossible",
            )
        })?;
    *guard = Some(s);
    Ok(Json(json!({"saved":true})))
}
pub(crate) async fn server(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let s = c
        .jellyfin
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Jellyfin non configuré"))?;
    Ok(Json(probe(&s, c.network_policy).await?))
}
fn project_session(item: &Value) -> Option<Value> {
    let media = item.get("NowPlayingItem")?.as_object()?;
    let title = media
        .get("Name")?
        .as_str()?
        .chars()
        .take(256)
        .collect::<String>();
    let series = media
        .get("SeriesName")
        .and_then(Value::as_str)
        .map(|s| s.chars().take(256).collect::<String>());
    let state = if item.pointer("/PlayState/IsPaused").and_then(Value::as_bool) == Some(true) {
        "paused"
    } else {
        "playing"
    };
    let mode = match item
        .pointer("/PlayState/PlayMethod")
        .and_then(Value::as_str)
    {
        Some("DirectPlay") => "direct_play",
        Some("DirectStream") => "direct_stream",
        Some("Transcode") => "transcode",
        _ => "unknown",
    };
    let duration = media
        .get("RunTimeTicks")
        .and_then(Value::as_u64)
        .map(|n| n as f64 / 10_000_000.0);
    let position = item
        .pointer("/PlayState/PositionTicks")
        .and_then(Value::as_u64)
        .map(|n| n as f64 / 10_000_000.0);
    let progress = duration
        .filter(|n| *n > 0.0)
        .and_then(|d| position.map(|p| (100.0 * p / d).clamp(0.0, 100.0)));
    Some(
        json!({"title":title,"series":series,"user":item.get("UserName").and_then(Value::as_str).map(|s|s.chars().take(128).collect::<String>()),
        "player":item.get("DeviceName").and_then(Value::as_str).map(|s|s.chars().take(128).collect::<String>()),
        "state":state,"mode":mode,"progress":progress,"posterUrl":poster_url(media.get("Id").and_then(Value::as_str)),"bandwidthKbps":null}),
    )
}
pub(crate) async fn sessions(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let settings = c.jellyfin.read().await.clone();
    let Some(s) = settings else {
        return Ok(Json(json!({"configured":false,"items":[]})));
    };
    let raw = read(&s, "/Sessions", c.network_policy).await?;
    let items = raw
        .as_array()
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Sessions Jellyfin invalides"))?;
    Ok(Json(
        json!({"configured":true,"items":items.iter().take(200).filter_map(project_session).collect::<Vec<_>>()}),
    ))
}
pub(crate) async fn recently_added(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let s = c
        .jellyfin
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Jellyfin non configuré"))?;
    let raw = read(
        &s,
        "/Items/Latest?Limit=20&Fields=DateCreated,ProviderIds",
        c.network_policy,
    )
    .await?;
    let items = raw
        .as_array()
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Ajouts Jellyfin invalides"))?;
    Ok(Json(
        json!({"source":"jellyfin","coverage":"latest-only","items":items.iter().take(20).filter_map(|item|{
        Some(json!({"id":item.get("Id")?.as_str()?,
            "title":item.get("Name")?.as_str()?.chars().take(256).collect::<String>(),
            "type":item.get("Type").and_then(Value::as_str),
            "tmdbId":item.pointer("/ProviderIds/Tmdb").and_then(Value::as_str).and_then(|id|id.parse::<u64>().ok()),
            "posterUrl":poster_url(item.get("Id").and_then(Value::as_str)),
            "dateCreated":item.get("DateCreated").and_then(Value::as_str)}))
    }).collect::<Vec<_>>() }),
    ))
}
/// Bounded internal inventory sample; only the Gateway comparison projects results.
pub(crate) async fn comparison_inventory(c: &Shared, offset: u64) -> Result<Value, ApiError> {
    let s = c
        .jellyfin
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Jellyfin non configuré"))?;
    let path = format!("/Items?Recursive=true&IncludeItemTypes=Movie,Series&Fields=ProviderIds&Limit=100&StartIndex={offset}");
    let page = read(&s, &path, c.network_policy).await?;
    if !page["Items"]
        .as_array()
        .is_some_and(|items| items.len() <= 100)
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Inventaire Jellyfin invalide",
        ));
    }
    Ok(page)
}

pub(crate) async fn personal_accounts(c: &Shared) -> Result<Value, ApiError> {
    let settings = c
        .jellyfin
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Jellyfin not configured"))?;
    let raw = read(&settings, "/Users", c.network_policy).await?;
    let rows = raw
        .as_array()
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Jellyfin users unavailable"))?;
    let items: Vec<_> = rows
        .iter()
        .take(500)
        .filter_map(|row| {
            let id = row["Id"].as_str().filter(|id| valid_item_id(id))?;
            let name = row["Name"].as_str().filter(|name| name.len() <= 256)?;
            Some(json!({"id":id,"name":name,"administrator":row["Policy"]["IsAdministrator"].as_bool()}))
        })
        .collect();
    Ok(json!({"items":items,"partial":rows.len()>500}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projects_sessions_without_secrets() {
        let input = json!({"NowPlayingItem":{"Name":"Film","RunTimeTicks":100000000},"PlayState":{"PositionTicks":50000000,"PlayMethod":"Transcode"},"RemoteEndPoint":"10.0.0.1","AccessToken":"secret"});
        let projected = project_session(&input).unwrap();
        assert_eq!(projected["mode"], "transcode");
        assert_eq!(projected["progress"], 50.0);
        assert!(!projected.to_string().contains("secret"));
        assert!(!projected.to_string().contains("10.0.0.1"));
        assert!(project_session(&json!({"DeviceName":"idle"})).is_none());
    }
}
