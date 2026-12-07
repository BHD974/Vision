use crate::{error, recent_media, storage::json_file::JsonFile, ApiError, Shared};
use axum::{extract::State, http::StatusCode, Json};
use serde_json::{json, Value};

const SNAPSHOT_FILE: &str = "gotify-plex-snapshot.json";

/// Records one user-requested Plex scan without sending notifications.
pub(crate) async fn scan_plex(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let page = crate::plex::recently_added(State(c.clone())).await?.0;
    let recent = recent_media::parse_recent(&page)
        .map_err(|message| error(StatusCode::BAD_GATEWAY, message))?;

    let _lock = c.recent_plex_lock.lock().await;
    let path = c.gotify_file.with_file_name(SNAPSHOT_FILE);
    let file = JsonFile::<recent_media::RecentSnapshot>::new(path.clone());
    let previous = file
        .load_or_default()
        .await
        .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "Relevé Plex illisible"))?;
    let baseline_created = !previous.initialized;
    let pending = recent_media::candidate_notifications(&previous, &recent);
    // Only the initial silent baseline can be persisted by a manual scan.
    let next = if baseline_created {
        Some(recent_media::compare_recent(&previous, &recent).next)
    } else {
        None
    };
    if let Some(next) = &next {
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(|_| {
                error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Volume /config indisponible",
                )
            })?;
        }
        file.save(next).await.map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Sauvegarde Plex impossible",
            )
        })?;
    }
    Ok(Json(json!({
        "baselineCreated": baseline_created,
        "trackedCount": next.as_ref().unwrap_or(&previous).items.len(),
        "newItems": pending,
        "sent": false
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Router};
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn baseline_is_saved_but_manual_new_items_remain_pending() {
        let dir = std::env::temp_dir().join(format!(
            "arrmanager-gotify-scan-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let counter = std::sync::Arc::new(AtomicUsize::new(0));
        let app = Router::new().route(
            "/library/recentlyAdded",
            get({
                let counter = counter.clone();
                move || {
                    let counter = counter.clone();
                    async move {
                        let request = counter.fetch_add(1, Ordering::SeqCst);
                        let mut items = vec![json!({
                            "ratingKey": "1", "title": "A", "type": "movie", "addedAt": 100
                        })];
                        if request >= 2 {
                            items.push(json!({
                                "ratingKey": "2", "title": "B", "type": "movie", "addedAt": 101
                            }));
                        }
                        Json(json!({"MediaContainer":{"Metadata":items}}))
                    }
                }
            }),
        );
        let (base, task) = crate::router_tests::test_server(app).await;
        let state = crate::router_tests::test_state(&dir);
        *state.plex.write().await = Some(crate::models::RadarrSettings {
            url: base.clone(),
            api_key: "test-plex".into(),
        });
        let first = scan_plex(State(state.clone())).await.unwrap().0;
        assert_eq!(first["baselineCreated"], true);
        assert_eq!(first["newItems"], json!([]));
        let second = scan_plex(State(state.clone())).await.unwrap().0;
        assert_eq!(second["newItems"], json!([]));
        let restarted = crate::router_tests::test_state(&dir);
        *restarted.plex.write().await = Some(crate::models::RadarrSettings {
            url: base,
            api_key: "test-plex".into(),
        });
        let third = scan_plex(State(restarted.clone())).await.unwrap().0;
        assert_eq!(third["baselineCreated"], false);
        assert_eq!(third["newItems"][0]["id"], "2");
        assert_eq!(third["sent"], false);
        let repeated = scan_plex(State(restarted)).await.unwrap().0;
        assert_eq!(repeated["newItems"][0]["id"], "2");
        assert_eq!(repeated["trackedCount"], 1);
        task.abort();
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[tokio::test]
    async fn invalid_persistent_state_fails_closed() {
        let dir = std::env::temp_dir().join(format!(
            "arrmanager-gotify-invalid-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let path = dir.join(SNAPSHOT_FILE);
        tokio::fs::write(&path, b"not-json").await.unwrap();
        let loaded = JsonFile::<recent_media::RecentSnapshot>::new(path)
            .load_or_default()
            .await;
        assert!(loaded.is_err());
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}
