#[path = "gotify/poller.rs"]
mod poller;
pub(crate) use poller::{collect, delivery_status, gateway_delivery};

#[path = "gotify/preferences.rs"]
mod preferences;

#[path = "gotify/categories.rs"]
mod categories;
pub(crate) use categories::{category_status, save_categories};
pub(crate) use preferences::{save as save_preferences, status as preferences_status};

#[path = "gotify/plex_scan.rs"]
mod plex_scan;
pub(crate) use plex_scan::scan_plex;

use crate::{
    error, integration_settings, models::RadarrSettings, safe_client_with_policy,
    security::network::NetworkPolicy, service::Service, ApiError, Shared,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const VERSION_PATH: &str = "/version";
const MAX_VERSION_BYTES: usize = 16 * 1024;
const MESSAGE_PATH: &str = "/message";
const TEST_TITLE: &str = "Vision · Notification de test";
const TEST_BODY: &str = "Connexion de test envoyée manuellement depuis ArrManager.";
const MAX_MESSAGE_BYTES: usize = 16 * 1024;

#[derive(Deserialize)]
struct GotifyVersion {
    version: String,
}

fn validate_settings(settings: &RadarrSettings, policy: NetworkPolicy) -> Result<(), ApiError> {
    if settings.url.len() > 2048
        || !policy.valid_url(&settings.url)
        || settings.api_key.is_empty()
        || settings.api_key.len() > 512
        || !settings.api_key.bytes().all(|byte| byte.is_ascii_graphic())
    {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Adresse ou token applicatif Gotify invalide",
        ));
    }
    Ok(())
}

/// Checks Gotify server availability without sending the application token.
async fn probe(settings: &RadarrSettings, policy: NetworkPolicy) -> Result<(), ApiError> {
    validate_settings(settings, policy)?;
    let client = safe_client_with_policy(&settings.url, policy).await?;
    let url = format!("{}{}", settings.url.trim_end_matches('/'), VERSION_PATH);
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Gotify inaccessible"))?;
    if !response.status().is_success() {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Gotify a refusé la connexion",
        ));
    }
    if response
        .content_length()
        .is_some_and(|bytes| bytes > MAX_VERSION_BYTES as u64)
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Réponse Gotify trop volumineuse",
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Réponse Gotify interrompue"))?
    {
        if bytes.len().saturating_add(chunk.len()) > MAX_VERSION_BYTES {
            return Err(error(
                StatusCode::BAD_GATEWAY,
                "Réponse Gotify trop volumineuse",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    let version: GotifyVersion = serde_json::from_slice(&bytes)
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Réponse Gotify invalide"))?;
    if version.version.trim().is_empty() || version.version.len() > 128 {
        return Err(error(StatusCode::BAD_GATEWAY, "Version Gotify invalide"));
    }
    Ok(())
}

/// Verifies only the configured Gotify server version; does not send notifications or a token.
pub(crate) async fn gateway_probe(c: &Shared) -> Result<(), ApiError> {
    let settings = c
        .gotify
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Gotify non configuré"))?;
    probe(&settings, c.network_policy).await
}

/// Returns Gotify configuration status without exposing its application token.
pub(crate) async fn status(State(c): State<Shared>) -> Json<Value> {
    integration_settings::integration_settings_status(&c, Service::Gotify).await
}

/// Tests Gotify availability, not application token permissions.
pub(crate) async fn test(
    State(c): State<Shared>,
    Json(settings): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    probe(&settings, c.network_policy).await?;
    Ok(Json(
        json!({"connected":true,"tokenVerified":false,"service":"gotify"}),
    ))
}

/// Saves the application token encrypted after checking Gotify availability.
pub(crate) async fn save(
    State(c): State<Shared>,
    Json(settings): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    probe(&settings, c.network_policy).await?;
    let mut stored = c.gotify.write().await;
    integration_settings::persist_integration_settings(&c, &settings, Service::Gotify).await?;
    *stored = Some(settings);
    Ok(Json(json!({"saved":true,"tokenVerified":false})))
}

#[path = "gotify/artwork.rs"]
mod artwork;

#[derive(Serialize)]
struct GotifyMessage<'a> {
    title: &'a str,
    message: std::borrow::Cow<'a, str>,
    priority: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    extras: Option<Value>,
}

fn message_payload<'a>(title: &'a str, message: &'a str, priority: u8) -> GotifyMessage<'a> {
    GotifyMessage {
        title,
        message: artwork::render(message),
        priority,
        extras: (message.contains("![Affiche](https://") || message.contains("\n\nㅤ\n\n"))
            .then(|| json!({"client::display": {"contentType": "text/markdown"}})),
    }
}

/// Sends a bounded notification and requires a confirmed Gotify message ID.
pub(crate) async fn post_message(
    c: &Shared,
    title: &str,
    message: &str,
    priority: u8,
) -> Result<u64, ApiError> {
    post_payload(c, message_payload(title, message, priority)).await
}

async fn post_payload(c: &Shared, payload: GotifyMessage<'_>) -> Result<u64, ApiError> {
    let settings = c
        .gotify
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Gotify non configuré"))?;
    validate_settings(&settings, c.network_policy)?;
    let client = safe_client_with_policy(&settings.url, c.network_policy).await?;
    let url = format!("{}{}", settings.url.trim_end_matches('/'), MESSAGE_PATH);
    let mut token = axum::http::HeaderValue::from_str(&settings.api_key)
        .map_err(|_| error(StatusCode::BAD_REQUEST, "Token Gotify invalide"))?;
    token.set_sensitive(true);
    let mut response = client
        .post(url)
        .header("X-Gotify-Key", token)
        .json(&payload)
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Gotify inaccessible"))?;
    if !response.status().is_success() {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Notification refusée par Gotify (vérifie le token d'application)",
        ));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_MESSAGE_BYTES as u64)
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Réponse Gotify trop volumineuse",
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Réponse Gotify interrompue"))?
    {
        if bytes.len().saturating_add(chunk.len()) > MAX_MESSAGE_BYTES {
            return Err(error(
                StatusCode::BAD_GATEWAY,
                "Réponse Gotify trop volumineuse",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    let sent: GotifyCreatedMessage = serde_json::from_slice(&bytes)
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Réponse Gotify invalide"))?;
    if sent.id == 0 {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Identifiant Gotify invalide",
        ));
    }
    Ok(sent.id)
}

/// Sends exactly one fixed test notification using the saved Gotify application token.
pub(crate) async fn send_test(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let _confirmed = post_message(&c, TEST_TITLE, TEST_BODY, 5).await?;
    Ok(Json(json!({"sent":true})))
}

/// Explicit manual preview; never updates collector state.
pub(crate) async fn send_import_test(
    State(c): State<Shared>,
    Path(kind): Path<String>,
) -> Result<Json<Value>, ApiError> {
    poller::test_import(&c, &kind).await
}

#[derive(Deserialize)]
struct GotifyCreatedMessage {
    id: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{http::HeaderMap, routing::get, Router};
    use serde_json::json;

    #[test]
    fn artwork_payload_enables_markdown() {
        let payload = message_payload(
            "Film",
            "![Affiche](https://image.tmdb.org/t/p/w500/a.jpg)",
            5,
        );
        assert_eq!(
            serde_json::to_value(payload).unwrap()["extras"]["client::display"]["contentType"],
            "text/markdown"
        );
    }

    #[test]
    fn invalid_token_and_untrusted_host_fail_closed() {
        let settings = RadarrSettings {
            url: "http://127.0.0.1:1234".into(),
            api_key: "test-token".into(),
        };
        assert!(validate_settings(&settings, NetworkPolicy::Production).is_err());
        assert!(validate_settings(&settings, NetworkPolicy::LoopbackTest).is_ok());
        for token in ["", "unsafe\ntoken", "bad token", "x\rvalue"] {
            let invalid = RadarrSettings {
                api_key: token.into(),
                ..settings.clone()
            };
            assert!(validate_settings(&invalid, NetworkPolicy::LoopbackTest).is_err());
        }
    }

    #[tokio::test]
    async fn server_probe_never_sends_token_and_rejects_invalid_responses() {
        let app = Router::new().route(
            VERSION_PATH,
            get(|headers: HeaderMap| async move {
                if headers.contains_key("x-gotify-key") {
                    return (StatusCode::BAD_REQUEST, "token exposed".to_owned());
                }
                (StatusCode::OK, r#"{"version":"2.6.3"}"#.to_owned())
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let settings = RadarrSettings {
            url: format!("http://{address}"),
            api_key: "valid-token".into(),
        };
        assert!(probe(&settings, NetworkPolicy::LoopbackTest).await.is_ok());
        task.abort();

        let app = Router::new().route(
            VERSION_PATH,
            get(|| async { (StatusCode::OK, r#"{"version":""}"#) }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let settings = RadarrSettings {
            url: format!("http://{address}"),
            api_key: "valid-token".into(),
        };
        assert!(probe(&settings, NetworkPolicy::LoopbackTest).await.is_err());
        task.abort();
    }

    #[tokio::test]
    async fn manual_test_requires_saved_settings_and_exact_payload() {
        let empty = crate::router_tests::test_state(std::path::Path::new("/unused-test-config"));
        assert_eq!(
            send_test(State(empty)).await.unwrap_err().0,
            StatusCode::SERVICE_UNAVAILABLE
        );
        let app = Router::new().route(
            MESSAGE_PATH,
            axum::routing::post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                if headers.get("x-gotify-key").and_then(|h| h.to_str().ok()) != Some("valid") {
                    return (StatusCode::UNAUTHORIZED, Json(json!({"error":"forbidden"})));
                }
                if body
                    != json!({
                        "title": TEST_TITLE,
                        "message": TEST_BODY,
                        "priority": 5
                    })
                {
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(json!({"error":"unexpected payload"})),
                    );
                }
                (StatusCode::OK, Json(json!({"id":42})))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let state = crate::router_tests::test_state(std::path::Path::new("/unused-test-config"));
        *state.gotify.write().await = Some(RadarrSettings {
            url: format!("http://{address}"),
            api_key: "valid".into(),
        });
        assert!(send_test(State(state.clone())).await.is_ok());
        state.gotify.write().await.as_mut().unwrap().api_key = "invalid".into();
        assert_eq!(
            send_test(State(state)).await.unwrap_err().0,
            StatusCode::BAD_GATEWAY
        );
        task.abort();
    }

    #[test]
    fn service_uses_private_settings_filename_and_fixed_read_only_path() {
        assert_eq!(Service::Gotify.filename(), "gotify.enc");
        assert_eq!(Service::Gotify.status_path(), "/version");
    }
}
