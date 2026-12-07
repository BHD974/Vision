use crate::{
    downloads::remote::{bounded_json, SettingsFile},
    error, safe_client_with_policy, ApiError, Shared,
};
use axum::{
    extract::{Path, State},
    http::{HeaderValue, StatusCode},
    routing::{get, post},
    Json, Router,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};

#[path = "portainer_alerts.rs"]
pub(crate) mod alerts;

const SETTINGS: SettingsFile = SettingsFile {
    filename: "portainer.enc",
    purpose: b"portainer-settings",
};

#[derive(Deserialize, Serialize)]
struct Settings {
    url: String,
    api_key: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all(deserialize = "PascalCase"))]
struct Environment {
    id: u64,
    name: String,
    #[serde(rename(deserialize = "Type"))]
    kind: u8,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all(deserialize = "PascalCase"))]
pub(super) struct Container {
    id: String,
    names: Vec<String>,
    image: String,
    state: String,
    status: String,
}

#[derive(Deserialize)]
struct Restart {
    confirm: bool,
}

pub(crate) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/settings/portainer", get(status).post(save))
        .route("/api/settings/portainer/test", post(test))
        .route("/api/portainer/environments", get(environments))
        .route("/api/portainer/:environment/containers", get(containers))
        .route(
            "/api/portainer/:environment/containers/:id/restart",
            post(restart),
        )
        .route(
            "/api/settings/portainer/alerts",
            get(alerts::status).post(alerts::save),
        )
}

struct Client {
    client: reqwest::Client,
    base: String,
    key: HeaderValue,
}

impl Client {
    async fn stored(config: &Shared) -> Result<Option<Self>, ApiError> {
        let Some(settings) = SETTINGS.load(config).await? else {
            return Ok(None);
        };
        Self::connect(config, &settings).await.map(Some)
    }

    async fn connect(config: &Shared, settings: &Settings) -> Result<Self, ApiError> {
        let url = settings.url.trim();
        let token = settings.api_key.trim();
        if url.len() > 2048 || token.is_empty() || token.len() > 1024 {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "Adresse ou clé Portainer invalide",
            ));
        }
        let mut key = HeaderValue::from_str(token)
            .map_err(|_| error(StatusCode::BAD_REQUEST, "Clé Portainer invalide"))?;
        key.set_sensitive(true);
        Ok(Self {
            client: safe_client_with_policy(url, config.network_policy).await?,
            base: url.trim_end_matches('/').to_owned(),
            key,
        })
    }

    async fn read<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        let response = self
            .client
            .get(format!("{}{path}", self.base))
            .header("X-API-Key", self.key.clone())
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|_| unavailable())?;
        bounded_json(response, "Réponse Portainer invalide").await
    }

    async fn environments(&self) -> Result<Vec<Environment>, ApiError> {
        let mut items: Vec<Environment> = self.read("/api/endpoints").await?;
        // Docker, Agent on Docker, and Edge Agent on Docker.
        items.retain(|item| matches!(item.kind, 1 | 2 | 4));
        Ok(items)
    }

    async fn containers(&self, environment: u64) -> Result<Vec<Container>, ApiError> {
        if environment == 0 {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "Environnement Portainer invalide",
            ));
        }
        self.read(&format!(
            "/api/endpoints/{environment}/docker/containers/json?all=true"
        ))
        .await
    }

    async fn restart(&self, environment: u64, id: &str) -> Result<(), ApiError> {
        self.client
            .post(format!(
                "{}/api/endpoints/{environment}/docker/containers/{id}/restart",
                self.base
            ))
            .header("X-API-Key", self.key.clone())
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|_| unavailable())?;
        Ok(())
    }
}

fn unavailable() -> ApiError {
    error(
        StatusCode::BAD_GATEWAY,
        "Portainer inaccessible ou requête refusée",
    )
}

fn valid_container_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

async fn require_client(config: &Shared) -> Result<Client, ApiError> {
    Client::stored(config)
        .await?
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Portainer non configuré"))
}

async fn status(State(config): State<Shared>) -> Result<Json<Value>, ApiError> {
    let settings = SETTINGS.load::<Settings>(&config).await?;
    Ok(Json(json!({
        "configured":settings.is_some(),
        "url":settings.as_ref().map(|settings| &settings.url)
    })))
}

async fn test(
    State(config): State<Shared>,
    Json(settings): Json<Settings>,
) -> Result<Json<Value>, ApiError> {
    let items = Client::connect(&config, &settings)
        .await?
        .environments()
        .await?;
    Ok(Json(json!({"ok":true,"count":items.len()})))
}

async fn save(
    State(config): State<Shared>,
    Json(mut settings): Json<Settings>,
) -> Result<Json<Value>, ApiError> {
    settings.url = settings.url.trim().to_owned();
    Client::connect(&config, &settings)
        .await?
        .environments()
        .await?;
    SETTINGS.save(&config, &settings).await?;
    Ok(Json(json!({"saved":true})))
}

pub(crate) async fn inventory(
    config: &Shared,
    environment: Option<u64>,
) -> Result<Value, ApiError> {
    let client = require_client(config).await?;
    if let Some(environment) = environment {
        let items = client.containers(environment).await?;
        return Ok(json!({"environment":environment,"items":items}));
    }
    let items = client.environments().await?;
    Ok(json!({"items":items}))
}

async fn environments(State(config): State<Shared>) -> Result<Json<Value>, ApiError> {
    inventory(&config, None).await.map(Json)
}

async fn containers(
    State(config): State<Shared>,
    Path(environment): Path<u64>,
) -> Result<Json<Value>, ApiError> {
    inventory(&config, Some(environment)).await.map(Json)
}

async fn restart(
    State(config): State<Shared>,
    Path((environment, id)): Path<(u64, String)>,
    Json(input): Json<Restart>,
) -> Result<Json<Value>, ApiError> {
    if !input.confirm || environment == 0 || !valid_container_id(&id) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Confirme le conteneur à redémarrer",
        ));
    }
    let client = require_client(&config).await?;
    let items = client.containers(environment).await?;
    if !items.iter().any(|item| item.id == id) {
        return Err(error(StatusCode::NOT_FOUND, "Conteneur introuvable"));
    }
    client.restart(environment, &id).await?;
    let state = client
        .containers(environment)
        .await
        .ok()
        .and_then(|items| items.into_iter().find(|item| item.id == id));
    Ok(Json(json!({"accepted":true,"container":state})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderMap;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    #[tokio::test]
    async fn restart_requires_confirmation_and_targets_only_the_selected_container() {
        let id = "a".repeat(64);
        let sent = Arc::new(AtomicUsize::new(0));
        let on_restart = {
            let id = id.clone();
            let sent = sent.clone();
            move |headers: HeaderMap, Path((environment, target)): Path<(u64, String)>| {
                let sent = sent.clone();
                let id = id.clone();
                async move {
                    assert_eq!(headers["x-api-key"], "test-token");
                    assert_eq!(environment, 3);
                    assert_eq!(target, id);
                    sent.fetch_add(1, Ordering::SeqCst);
                    StatusCode::NO_CONTENT
                }
            }
        };
        let app = Router::new()
            .route(
                "/api/endpoints/:environment/docker/containers/json",
                get(|| async {
                    Json(
                        json!([{"Id":"a".repeat(64),"Names":["/plex"],"Image":"plex",
                    "State":"running","Status":"Up 1 minute"}]),
                    )
                }),
            )
            .route(
                "/api/endpoints/:environment/docker/containers/:id/restart",
                post(on_restart),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let dir = std::env::temp_dir().join(format!(
            "arrmanager-portainer-{}-{}",
            std::process::id(),
            address.port()
        ));
        let config = crate::router_tests::test_state(&dir);
        SETTINGS
            .save(
                &config,
                &Settings {
                    url: format!("http://{address}"),
                    api_key: "test-token".into(),
                },
            )
            .await
            .unwrap();
        for (confirm, id) in [(false, id.clone()), (true, "b".repeat(64))] {
            assert!(restart(
                State(config.clone()),
                Path((3, id)),
                Json(Restart { confirm })
            )
            .await
            .is_err());
        }
        let result = restart(
            State(config),
            Path((3, id)),
            Json(Restart { confirm: true }),
        )
        .await
        .unwrap();
        assert_eq!(sent.load(Ordering::SeqCst), 1);
        assert_eq!(result.0["container"]["state"], "running");
        server.abort();
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}
