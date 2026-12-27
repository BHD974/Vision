use super::catalog::libraries;
use super::client::{probe, read};
use super::*;

pub(crate) async fn status(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    Ok(crate::integration_settings::integration_settings_status(&c, Service::Plex).await)
}

pub(crate) async fn test(
    State(c): State<Shared>,
    Json(s): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    let server = probe(&s, c.network_policy).await?;
    libraries(&read(&s, "/library/sections", c.network_policy).await?)?;
    Ok(Json(server))
}

pub(crate) async fn save(
    State(c): State<Shared>,
    Json(s): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    probe(&s, c.network_policy).await?;
    libraries(&read(&s, "/library/sections", c.network_policy).await?)?;
    let _schedule_guard = c.gateway.playback_schedule.lock().await;
    let _history_guard = c.gateway.history_lock.lock().await;
    let mut guard = c.plex.write().await;
    let secret = c.access_token.as_deref().ok_or_else(|| {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Code administrateur absent",
        )
    })?;
    let encrypted = encrypt(&s, secret)
        .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "Chiffrement impossible"))?;
    if let Some(parent) = c.plex_file.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Volume /config indisponible",
            )
        })?;
    }
    let changed = guard
        .as_ref()
        .is_none_or(|old| old.url != s.url || old.api_key != s.api_key);
    if changed {
        global::collector::invalidate_locked(&c).await?;
        crate::gateway::personal_identity::invalidate_locked(
            &c,
            &[
                "personal-plex-index.json",
                "personal-plex-metadata.json",
                "personal-plex-watch-index.json",
            ],
        )
        .await?;
    }
    crate::storage::json_file::JsonFile::<()>::new(c.plex_file.clone())
        .save_bytes(&encrypted)
        .await
        .map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Enregistrement Plex impossible",
            )
        })?;
    if !changed {
        c.gateway
            .playback_revision
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    *guard = Some(s);
    Ok(Json(json!({"saved":true})))
}
