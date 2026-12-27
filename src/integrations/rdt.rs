use crate::{error, models::Shared, security::network::NetworkPolicy, ApiError};
use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};

#[path = "rdt/client.rs"]
mod client;
#[path = "rdt/models.rs"]
pub(super) mod models;
use client::RdtClient;
#[cfg(test)]
use client::{AUTH_LOGIN, AUTH_STATUS, TORRENTS_PATH};
use models::TorrentList;
#[cfg(test)]
use models::{RawTorrent, TransferState};

const MAX_URL_LENGTH: usize = 2048;
const MAX_USERNAME_LENGTH: usize = 256;
const MAX_PASSWORD_LENGTH: usize = 512;

/// Configures a native RDT-Client connection without a provider API key.
#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct RdtSettings {
    pub(crate) url: String,
    pub(crate) username: String,
    pub(crate) password: String,
}

impl RdtSettings {
    fn validate(&self, policy: NetworkPolicy) -> Result<(), ApiError> {
        if self.url.len() > MAX_URL_LENGTH
            || !policy.valid_url(&self.url)
            || self.username.trim().is_empty()
            || self.username.len() > MAX_USERNAME_LENGTH
            || self.password.is_empty()
            || self.password.len() > MAX_PASSWORD_LENGTH
        {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "Adresse ou identifiants RDT-Client invalides",
            ));
        }
        Ok(())
    }
}

/// Returns RDT-Client configuration metadata without exposing credentials.
pub(crate) async fn status(State(c): State<Shared>) -> Json<serde_json::Value> {
    let settings = c.rdt.read().await;
    Json(serde_json::json!({
        "configured": settings.is_some(),
        "url": settings.as_ref().map(|s| &s.url),
    }))
}

/// Tests a native RDT-Client login and read without storing credentials.
pub(crate) async fn test(
    State(c): State<Shared>,
    Json(settings): Json<RdtSettings>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let items = RdtClient::connect(&settings, c.network_policy)
        .await?
        .list()
        .await?;
    Ok(Json(
        serde_json::json!({"connected": true, "count": items.len()}),
    ))
}

/// Saves validated credentials encrypted on the server.
pub(crate) async fn save(
    State(c): State<Shared>,
    Json(settings): Json<RdtSettings>,
) -> Result<Json<serde_json::Value>, ApiError> {
    RdtClient::connect(&settings, c.network_policy)
        .await?
        .list()
        .await?;
    let token = c.access_token.as_deref().ok_or_else(|| {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Code administrateur absent",
        )
    })?;
    let bytes = crate::security::crypto::encrypt_typed(&settings, token, b"rdt-settings").map_err(
        |_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Chiffrement RDT-Client impossible",
            )
        },
    )?;
    if let Some(parent) = c.rdt_file.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Volume /config indisponible",
            )
        })?;
    }
    crate::storage::json_file::JsonFile::<()>::new(c.rdt_file.clone())
        .save_bytes(&bytes)
        .await
        .map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Enregistrement RDT-Client impossible",
            )
        })?;
    *c.rdt.write().await = Some(settings);
    Ok(Json(serde_json::json!({"saved": true})))
}

/// Returns available transfer summaries or an unconfigured state.
pub(super) async fn read_summaries(
    c: &Shared,
    settings: Option<RdtSettings>,
) -> Result<Option<Vec<models::TorrentSummary>>, ApiError> {
    let Some(settings) = settings else {
        return Ok(None);
    };
    Ok(Some(
        RdtClient::connect(&settings, c.network_policy)
            .await?
            .list_with_details()
            .await?,
    ))
}

/// Returns a bounded, credential-free list of native RDT-Client transfers.
pub(crate) async fn torrents(State(c): State<Shared>) -> Result<Json<TorrentList>, ApiError> {
    let settings = c
        .rdt
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "RDT-Client non configuré"))?;
    let items = RdtClient::connect(&settings, c.network_policy)
        .await?
        .list()
        .await?;
    Ok(Json(TorrentList {
        source: "rdt",
        items,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        http::{header, HeaderMap},
        routing::{get, post},
        Router,
    };
    use serde_json::json;

    #[test]
    fn unsafe_fields_never_reach_browser() {
        let raw: RawTorrent = serde_json::from_value(json!({
            "torrentId": "12345678-1234-1234-1234-123456789abc",
            "hash": "a".repeat(40), "rdName": "Film", "rdStatus": 3,
            "rdProgress": 42, "rdSpeed": 100, "rdSize": 1000,
            "fileOrMagnet": "magnet:?secret", "rdId": "provider-secret",
            "error": null, "downloads": [{"path": "/private","link": "private"}]
        }))
        .unwrap();
        let value = serde_json::to_value(raw.safe_summary().unwrap()).unwrap();
        assert_eq!(value["state"], "downloading");
        assert_eq!(value["providerProgressPercent"], 42);
        for key in ["fileOrMagnet", "rdId", "downloads", "path", "link", "error"] {
            assert!(value.get(key).is_none());
        }
    }

    #[test]
    fn invalid_numbers_and_unrecognized_states_do_not_fabricate_progress() {
        let raw: RawTorrent = serde_json::from_value(json!({
            "torrentId": "12345678-1234-1234-1234-123456789abc",
            "rdProgress": 150, "rdSpeed": -1, "rdStatus": 999
        }))
        .unwrap();
        let value = serde_json::to_value(raw.safe_summary().unwrap()).unwrap();
        assert_eq!(value["providerProgressInvalid"], true);
        assert_eq!(value["providerSpeedInvalid"], true);
        assert!(value["providerProgressPercent"].is_null());
        assert!(value["providerSpeedBytesPerSecond"].is_null());
        assert_eq!(value["state"], "unknown");
    }

    #[tokio::test]
    async fn login_cookie_is_private_and_native_read_requires_authentication() {
        let app = Router::new()
            .route(AUTH_STATUS, get(|| async { StatusCode::FORBIDDEN }))
            .route(
                AUTH_LOGIN,
                post(|Json(body): Json<serde_json::Value>| async move {
                    if body["UserName"] == "vision" && body["Password"] == "private" {
                        (
                            StatusCode::OK,
                            [(header::SET_COOKIE, "SID=test-session; HttpOnly")],
                        )
                    } else {
                        (StatusCode::BAD_REQUEST, [(header::SET_COOKIE, "")])
                    }
                }),
            )
            .route(
                TORRENTS_PATH,
                get(|headers: HeaderMap| async move {
                    if headers.get(header::COOKIE).and_then(|v| v.to_str().ok())
                        != Some("SID=test-session")
                    {
                        return (StatusCode::UNAUTHORIZED, Json(json!([])));
                    }
                    (
                        StatusCode::OK,
                        Json(json!((0..6)
                            .map(|i| json!({
                                "torrentId": format!("12345678-1234-1234-1234-{i:012}"),
                                "rdName": "Film", "rdStatus": 3, "rdProgress": 50,
                                "fileOrMagnet": "private", "rdId": "provider-secret"
                            }))
                            .collect::<Vec<_>>())),
                    )
                }),
            );
        let app = app.route(
            "/Api/Torrents/Get/:id",
            get(
                |axum::extract::Path(id): axum::extract::Path<String>| async move {
                    Json(json!({
                        "torrentId": id,
                        "downloadsCount": if id.ends_with('3') { 2 } else { 1 },
                        "downloads": [{
                            "downloadId": "one", "bytesTotal": 100, "bytesDone": 40,
                            "speed": 10, "downloadStarted": "2026-01-01"
                        }]
                    }))
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let settings = RdtSettings {
            url: format!("http://{address}"),
            username: "vision".into(),
            password: "private".into(),
        };
        let client = RdtClient::connect(&settings, NetworkPolicy::LoopbackTest)
            .await
            .unwrap();
        let items = client.list().await.unwrap();
        assert_eq!(items.len(), 6);
        assert_eq!(items[0].state, TransferState::Downloading);
        let detailed = client.list_with_details().await.unwrap();
        let rows = serde_json::to_value(&detailed).unwrap();
        for index in [0usize, 1, 2, 4] {
            assert_eq!(rows[index]["localCoverage"], "available");
            assert_eq!(rows[index]["providerProgressPercent"], 50);
        }
        assert_eq!(rows[3]["localCoverage"], "partial");
        assert_eq!(rows[5]["localCoverage"], "notRequested");
        assert!(rows[3]["localTransfer"].is_null());
        let value = &rows[0];
        assert_eq!(value["localTransfer"]["downloadedBytes"], 40);
        assert_eq!(value["localTransfer"]["estimatedSecondsRemaining"], 6);
        let wrong = RdtSettings {
            password: "invalid".into(),
            ..settings
        };
        assert!(RdtClient::connect(&wrong, NetworkPolicy::LoopbackTest)
            .await
            .is_err());
        task.abort();
    }
}
