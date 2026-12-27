//! J.A.R.V.I.S. Gateway: separate, opt-in and read-only external assistant access.
use crate::*;
use axum::middleware;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tokio::sync::{Mutex, RwLock, Semaphore};

/// A pass shares only fingerprints, never credentials or viewer selections.
pub(crate) type PlaybackProbe = tokio::sync::watch::Receiver<Option<(String, String)>>;

pub(crate) mod admin;
/// Optional local inference adapter, separate from inbound assistant credentials.
pub(crate) mod agents;
pub(crate) mod approvals;
mod arr_destination;
mod arr_failure;
mod assessment;
mod auth;
mod candidate_reads;
pub(crate) mod context;
mod extended;
pub(crate) mod instructions;
pub(crate) mod inventory;
mod mcp;
/// Explicit administrator preferences and decisions.
pub(crate) mod memory;
mod metrics;
mod operation;
mod operation_confirmation;
pub(crate) use mcp::history::{collect as collect_personal_history, genre_key, personal_timeline};
pub(crate) mod personal_identity;
#[cfg(target_os = "linux")]
pub(crate) use mcp::history::{
    history_fingerprint, validate_archived_history, validate_history_capture,
};
pub(crate) mod personal_schedule;
pub(crate) mod proposal;
mod release_review;
pub(crate) mod seerr_options;
#[path = "operation_seerr_readback.rs"]
mod seerr_readback;
pub(crate) mod task_confirmation;
#[cfg(test)]
/// Test-only helpers for scoped transport requests.
pub(crate) mod test_tools;
pub(crate) mod web_settings;

const API_VERSION: &str = "v1";
const SCOPES: [&str; 28] = [
    "status",
    "integrations",
    "libraries",
    "intelligence",
    "activity",
    "downloads",
    "trends",
    "preview",
    "playback",
    "personal_history",
    "memory_read",
    "global_history",
    "storage",
    "tdarr",
    "requests",
    "objectives",
    "context",
    "propose",
    "portainer",
    "mcp",
    "web",
    "public_advisory",
    "execute_radarr_add",
    "execute_sonarr_add",
    "execute_lidarr_add",
    "execute_seerr_request",
    "execute_arr_grab",
    "execute_arr_override",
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

#[derive(Clone, Serialize, Deserialize)]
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
    diagnostics: Mutex<mcp::diagnostics::Diagnostics>,
    metrics: Mutex<metrics::Metrics>,
    in_flight: Semaphore,
    candidates: candidate_reads::Reads,
    approval_lock: Mutex<()>,
    portainer_operation: Semaphore,
    confirmation_lock: Mutex<()>,
    #[cfg(target_os = "linux")]
    pub(crate) recovery: crate::storage::recovery_jobs::JobState,
    pub(crate) history_lock: Mutex<()>,
    pub(crate) history_revision: std::sync::atomic::AtomicU64,
    history_scan: Semaphore,
    volume_lock: Mutex<()>,
    /// Serializes playback schedule updates independently of network activity.
    pub(crate) playback_schedule: Mutex<()>,
    /// Only a live sender owns the collection slot.
    pub(crate) playback_scan: Mutex<Option<PlaybackProbe>>,
    /// Invalidates in-flight work even when settings change back.
    pub(crate) playback_revision: std::sync::atomic::AtomicU64,
    pub(crate) web: web_settings::WebState,
    pub(crate) agents: agents::AgentState,
    pub(crate) home_assistant: crate::home_assistant::HomeState,
}

impl GatewayState {
    /// Serializes approved restart operations and configuration or policy writes.
    pub(crate) fn portainer_permit(&self) -> Result<tokio::sync::SemaphorePermit<'_>, ApiError> {
        self.portainer_operation
            .try_acquire()
            .map_err(|_| error(StatusCode::CONFLICT, "Opération Portainer en cours"))
    }

    /// Returns the owner directory for the fixed personal recovery members.
    #[cfg(target_os = "linux")]
    pub(crate) fn personal_recovery_root(&self) -> &std::path::Path {
        self.file
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."))
    }

    /// Isolates playback evidence by server and Plex credential fingerprint.
    pub(crate) fn playback_path(&self, key: &str) -> PathBuf {
        self.file.with_file_name(format!("playback-{key}.sqlite"))
    }

    pub(crate) fn personal_plex_metadata_path(&self) -> std::path::PathBuf {
        self.file.with_file_name("personal-plex-metadata.json")
    }

    /// Initializes a disabled-by-default Gateway without reading the filesystem.
    pub(crate) fn new(file: PathBuf, mut settings: GatewaySettings) -> Self {
        for key in &mut settings.keys {
            key.scopes.retain(|scope| {
                !matches!(
                    scope.as_str(),
                    "execute_portainer_start" | "execute_portainer_restart"
                )
            });
        }
        let web = web_settings::WebState::new(file.with_file_name("web-intelligence.enc"));
        Self {
            web,
            agents: agents::AgentState::new(file.with_file_name("agent-models.enc")),
            home_assistant: crate::home_assistant::HomeState::new(
                file.with_file_name(Service::HomeAssistant.filename()),
            ),
            settings: RwLock::new(settings),
            file,
            update_lock: Mutex::new(()),
            rate: Mutex::new(HashMap::new()),
            activity: Mutex::new(Vec::new()),
            diagnostics: Mutex::default(),
            metrics: Mutex::new(metrics::Metrics::default()),
            in_flight: Semaphore::new(4),
            candidates: candidate_reads::Reads::default(),
            approval_lock: Mutex::new(()),
            portainer_operation: Semaphore::new(1),
            confirmation_lock: Mutex::new(()),
            #[cfg(target_os = "linux")]
            recovery: crate::storage::recovery_jobs::JobState::default(),
            history_lock: Mutex::new(()),
            history_revision: std::sync::atomic::AtomicU64::new(0),
            history_scan: Semaphore::new(1),
            volume_lock: Mutex::new(()),
            playback_schedule: Mutex::new(()),
            playback_scan: Mutex::new(None),
            playback_revision: std::sync::atomic::AtomicU64::new(0),
        }
    }

    /// Loads persisted keys. Corrupt configuration fails closed rather than opening access.
    pub(crate) async fn load(file: PathBuf, token: &str) -> std::io::Result<Self> {
        let settings = crate::storage::json_file::JsonFile::<GatewaySettings>::new(file.clone())
            .load_or_default()
            .await?;
        let state = Self::new(file, settings);
        state.web.load(token).await?;
        state.agents.load(token).await?;
        state.home_assistant.load(token).await?;
        let mut events = state.activity_file().load_or_default().await?;
        Self::trim_activity(&mut events);
        *state.activity.lock().await = events;
        Ok(state)
    }

    fn activity_file(&self) -> crate::storage::json_file::JsonFile<Vec<AccessEvent>> {
        crate::storage::json_file::JsonFile::new(self.file.with_file_name("gateway-activity.json"))
    }

    fn trim_activity(events: &mut Vec<AccessEvent>) {
        if events.len() > 50 {
            let excess = events.len() - 50;
            events.drain(..excess);
        }
    }

    async fn record_access(&self, event: AccessEvent) -> Result<(), ApiError> {
        let mut events = self.activity.lock().await;
        let mut candidate = events.clone();
        candidate.push(event);
        Self::trim_activity(&mut candidate);
        self.activity_file().save(&candidate).await.map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Gateway audit unavailable",
            )
        })?;
        *events = candidate;
        Ok(())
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
        .route("/api/gateway/v1/mcp", post(mcp::handle).get(mcp::no_stream))
        .route("/api/gateway/v1/tools", get(mcp::rest::list))
        .route("/api/gateway/v1/tools/call", post(mcp::rest::call))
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
        state
            .record_access(AccessEvent {
                key_id: "test".into(),
                scope: "context".into(),
                at: 1,
            })
            .await
            .unwrap();
        let restored = GatewayState::load(file, "test-admin-token").await.unwrap();
        {
            let settings = restored.settings.read().await;
            assert!(settings.enabled);
            assert!(settings.keys[0].revoked);
            assert_eq!(settings.keys[0].scopes, vec!["context"]);
        }
        assert_eq!(restored.activity.lock().await.len(), 1);
        assert_eq!(restored.activity.lock().await[0].key_id, "test");
        let permits = restored.in_flight.try_acquire_many(4).unwrap();
        assert!(restored.in_flight.try_acquire().is_err());
        drop(permits);
        assert!(restored.in_flight.try_acquire().is_ok());
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[test]
    fn gateway_defaults_to_disabled_and_has_only_explicit_write_scopes() {
        assert!(!GatewaySettings::default().enabled);
        let execution_scopes: Vec<_> = SCOPES
            .iter()
            .copied()
            .filter(|scope| scope.starts_with("execute"))
            .collect();
        assert_eq!(
            execution_scopes,
            vec![
                "execute_radarr_add",
                "execute_sonarr_add",
                "execute_lidarr_add",
                "execute_seerr_request",
                "execute_arr_grab",
                "execute_arr_override",
            ]
        );
        assert!(GatewaySettings::default().keys.is_empty());
        assert_ne!(digest_token("agw_test"), "agw_test");
    }
}

// Tests define the minimum boundary for future operational scopes.
#[cfg(test)]
#[path = "operational_boundary_tests.rs"]
mod operational_boundary_tests;
