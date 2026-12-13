//! J.A.R.V.I.S. Gateway: separate, opt-in and read-only external assistant access.
use crate::*;
use axum::middleware;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tokio::sync::{Mutex, RwLock, Semaphore};

pub(crate) mod admin;
pub(crate) mod approvals;
mod assessment;
mod auth;
pub(crate) mod context;
mod extended;
mod mcp;
pub(crate) mod proposal;
pub(crate) mod web_settings;

const API_VERSION: &str = "v1";
const SCOPES: [&str; 18] = [
    "status",
    "integrations",
    "libraries",
    "intelligence",
    "activity",
    "downloads",
    "trends",
    "preview",
    "playback",
    "storage",
    "tdarr",
    "requests",
    "objectives",
    "context",
    "propose",
    "portainer",
    "mcp",
    "web",
];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct GatewaySettings {
    pub(crate) enabled: bool,
    pub(crate) mcp_enabled: bool,
    pub(crate) keys: Vec<GatewayKey>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GatewayKey {
    id: String,
    label: String,
    token_sha256: String,
    scopes: Vec<String>,
    created_at: u64,
    revoked: bool,
}

#[derive(Clone, Serialize)]
struct AccessEvent {
    key_id: String,
    scope: String,
    at: u64,
}

/// Holds only hashed keys, bounded rate counters, and non-sensitive request activity.
pub(crate) struct GatewayState {
    settings: RwLock<GatewaySettings>,
    file: PathBuf,
    update_lock: Mutex<()>,
    rate: Mutex<HashMap<String, (u64, u32)>>,
    activity: Mutex<Vec<AccessEvent>>,
    in_flight: Semaphore,
    approval_lock: Mutex<()>,
    pub(crate) web: web_settings::WebState,
}

impl GatewayState {
    /// Initializes a disabled-by-default Gateway without reading the filesystem.
    pub(crate) fn new(file: PathBuf, settings: GatewaySettings) -> Self {
        let web = web_settings::WebState::new(file.with_file_name("web-intelligence.enc"));
        Self {
            web,
            settings: RwLock::new(settings),
            file,
            update_lock: Mutex::new(()),
            rate: Mutex::new(HashMap::new()),
            activity: Mutex::new(Vec::new()),
            in_flight: Semaphore::new(4),
            approval_lock: Mutex::new(()),
        }
    }

    /// Loads persisted keys. Corrupt configuration fails closed rather than opening access.
    pub(crate) async fn load(file: PathBuf, token: &str) -> std::io::Result<Self> {
        let settings = crate::storage::json_file::JsonFile::<GatewaySettings>::new(file.clone())
            .load_or_default()
            .await?;
        let state = Self::new(file, settings);
        state.web.load(token).await?;
        Ok(state)
    }

    async fn persist(&self, candidate: GatewaySettings) -> Result<(), ApiError> {
        crate::storage::json_file::JsonFile::new(self.file.clone())
            .save(&candidate)
            .await
            .map_err(|_| {
                error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Enregistrement Gateway impossible",
                )
            })?;
        *self.settings.write().await = candidate;
        Ok(())
    }
}

/// Registers only versioned Gateway endpoints, secured by independent Bearer keys.
pub(crate) fn routes(config: Shared) -> Router<Shared> {
    Router::new()
        .route("/api/gateway/v1/status", get(context::status))
        .route("/api/gateway/v1/capabilities", get(context::capabilities))
        .route("/api/gateway/v1/integrations", get(context::integrations))
        .route("/api/gateway/v1/quven-mcp", get(context::quven_mcp))
        .route("/api/gateway/v1/libraries", get(context::libraries))
        .route("/api/gateway/v1/intelligence", get(context::intelligence))
        .route("/api/gateway/v1/context", get(assessment::context))
        .route("/api/gateway/v1/activity", get(context::activity))
        .route("/api/gateway/v1/downloads", get(context::downloads))
        .route("/api/gateway/v1/trends", get(context::trends))
        .route("/api/gateway/v1/playback", get(extended::playback))
        .route("/api/gateway/v1/storage", get(extended::storage))
        .route("/api/gateway/v1/tdarr", get(extended::tdarr))
        .route("/api/gateway/v1/requests", get(extended::requests))
        .route("/api/gateway/v1/objectives", get(extended::objectives))
        .route("/api/gateway/v1/actions/preview", post(context::preview))
        .route("/api/gateway/v1/actions/propose", post(approvals::propose))
        .route("/api/gateway/v1/mcp", post(mcp::handle))
        .route_layer(middleware::from_fn_with_state(config, auth::authorize))
}

pub(crate) fn digest_token(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn gateway_persistence_and_concurrency_limits() {
        let dir = std::env::temp_dir().join(format!(
            "arrmanager-gateway-persistence-{}-{}",
            std::process::id(),
            crate::security::session::now()
        ));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let file = dir.join("gateway.json");
        let state = GatewayState::new(file.clone(), GatewaySettings::default());
        let candidate = GatewaySettings {
            enabled: true,
            mcp_enabled: false,
            keys: vec![GatewayKey {
                id: "test".into(),
                label: "Test".into(),
                token_sha256: digest_token("test-token"),
                scopes: vec!["context".into()],
                created_at: 1,
                revoked: true,
            }],
        };
        state.persist(candidate).await.unwrap();
        let restored = GatewayState::load(file, "test-admin-token").await.unwrap();
        {
            let settings = restored.settings.read().await;
            assert!(settings.enabled);
            assert!(settings.keys[0].revoked);
            assert_eq!(settings.keys[0].scopes, vec!["context"]);
        }
        let permits = restored.in_flight.try_acquire_many(4).unwrap();
        assert!(restored.in_flight.try_acquire().is_err());
        drop(permits);
        assert!(restored.in_flight.try_acquire().is_ok());
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[test]
    fn gateway_defaults_to_disabled_and_has_no_write_scope() {
        assert!(!GatewaySettings::default().enabled);
        assert!(SCOPES.iter().all(|scope| !scope.contains("execute")));
        assert_ne!(digest_token("agw_test"), "agw_test");
    }
}
