use crate::security::network::NetworkPolicy;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{path::PathBuf, sync::Arc};
use tokio::sync::RwLock;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct RadarrSettings {
    pub(super) url: String,
    pub(super) api_key: String,
}
/// Server-owned state; fields remain internal to the application.
pub struct Config {
    pub(super) network_policy: NetworkPolicy,
    pub(super) theme_dir: PathBuf,
    pub(super) gateway: crate::gateway::GatewayState,
    pub(super) theme_lock: tokio::sync::Mutex<()>,
    pub(super) plex: RwLock<Option<RadarrSettings>>,
    pub(super) plex_file: PathBuf,
    pub(super) jellyfin: RwLock<Option<RadarrSettings>>,
    pub(super) jellyfin_file: PathBuf,
    pub(super) whisparr: RwLock<Option<RadarrSettings>>,
    pub(super) whisparr_file: PathBuf,
    pub(super) quven: RwLock<Option<RadarrSettings>>,
    pub(super) quven_file: PathBuf,
    pub(super) quven_mcp: RwLock<Option<crate::quven::mcp::McpSettings>>,
    pub(super) quven_mcp_file: PathBuf,
    pub(super) quven_mcp_write_lock: tokio::sync::Mutex<()>,
    pub(super) quven_mcp_revision: std::sync::atomic::AtomicU64,
    pub(super) rdt: RwLock<Option<crate::rdt::RdtSettings>>,
    pub(super) rdt_file: PathBuf,
    pub(super) tdarr: RwLock<Option<RadarrSettings>>,
    pub(super) tdarr_file: PathBuf,
    pub(super) seerr: RwLock<Option<RadarrSettings>>,
    pub(super) seerr_file: PathBuf,
    pub(super) lidarr: RwLock<Option<RadarrSettings>>,
    pub(super) lidarr_file: PathBuf,
    pub(super) musicbrainz_gate: tokio::sync::Mutex<Option<std::time::Instant>>,
    pub(super) deezer_gate: tokio::sync::Mutex<Option<std::time::Instant>>,
    pub(super) deezer: RwLock<crate::deezer::DeezerSettings>,
    pub(super) deezer_file: PathBuf,
    pub(super) deezer_write_lock: tokio::sync::Mutex<()>,
    pub(super) music_cache:
        tokio::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, Vec<Value>)>>,
    pub(super) lidarr_pending: std::sync::Mutex<std::collections::HashSet<String>>,
    pub(super) seerr_request_lock: tokio::sync::Mutex<()>,
    pub(super) gotify: RwLock<Option<RadarrSettings>>,
    pub(super) gotify_file: PathBuf,
    pub(super) recent_plex_lock: tokio::sync::Mutex<()>,
    pub(super) notification_preferences_lock: tokio::sync::Mutex<()>,
    pub(super) tdarr_cache: crate::tdarr::cache::StatisticsCache,
    pub(super) quven_cache: crate::quven::cache::QuvenCache,
    pub(super) quality_lock: tokio::sync::Mutex<()>,
    /// Admission limit for detached DSM File Station capacity reads.
    pub(super) dsm_capacity_slots: Arc<tokio::sync::Semaphore>,
    /// Allows only one pending Unraid credential replacement.
    pub(super) unraid_save_slots: Arc<tokio::sync::Semaphore>,
    /// Serializes TrueNAS capacity reads and credential replacements.
    pub(super) truenas_save_slots: Arc<tokio::sync::Semaphore>,
    pub(super) nas_monitor_lock: tokio::sync::Mutex<()>,
    pub(super) movie_candidate_cache:
        tokio::sync::Mutex<Option<crate::plex::matching::CandidateCache>>,
    pub(super) series_candidate_cache:
        tokio::sync::Mutex<Option<crate::plex::matching::CandidateCache>>,
    pub(super) special_hotfolder: RwLock<SpecialHotfolderSettings>,
    pub(super) special_hotfolder_file: PathBuf,
    pub(super) sonarr_storage_scan:
        tokio::sync::Mutex<Option<crate::sonarr_catalog::StorageSnapshot>>,
    pub(super) sonarr: RwLock<Option<RadarrSettings>>,
    pub(super) sonarr_file: PathBuf,
    pub(super) prowlarr: RwLock<Option<RadarrSettings>>,
    pub(super) prowlarr_file: PathBuf,
    pub(super) settings: RwLock<Option<RadarrSettings>>,
    pub(super) access_token: Option<String>,
    pub(super) file: PathBuf,
    pub(super) admin: RwLock<Option<Admin>>,
    pub(super) admin_file: PathBuf,
    pub(super) login_failures: tokio::sync::Mutex<crate::security::login_attempts::LoginAttempts>,
    pub(super) trusted_proxy: Option<std::net::IpAddr>,
}
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct SpecialHotfolderSettings {
    pub(super) enabled: bool,
    #[serde(default)]
    pub(super) download_client_id: i64,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Admin {
    pub(super) username: String,
    pub(super) password_hash: String,
    pub(super) session_version: u64,
}
#[derive(Deserialize)]
pub(super) struct Register {
    pub(super) username: String,
    pub(super) password: String,
    pub(super) setup_key: String,
}
#[derive(Deserialize)]
pub(super) struct Login {
    pub(super) username: String,
    pub(super) password: String,
    pub(super) remember: bool,
}
#[derive(Deserialize)]
pub(super) struct ChangePassword {
    pub(super) current_password: String,
    pub(super) new_password: String,
}
#[derive(Deserialize)]
pub(super) struct ResetPassword {
    pub(super) setup_key: String,
    pub(super) new_password: String,
}
#[derive(Deserialize)]
pub(super) struct GrabRelease {
    pub(super) guid: String,
    pub(super) indexer_id: i64,
    pub(super) confirm: bool,
    pub(super) selection: Option<ReleaseSelection>,
}
#[derive(Deserialize)]
pub(super) struct ReleaseSelection {
    pub(super) title: Option<String>,
    pub(super) indexer: Option<String>,
    #[serde(default)]
    pub(super) counterpart: bool,
}
impl ReleaseSelection {
    pub(super) fn matches(&self, release: &Value) -> bool {
        self.title.as_deref() == release.get("title").and_then(Value::as_str)
            && self.indexer.as_deref() == release.get("indexer").and_then(Value::as_str)
    }
}
#[derive(Deserialize)]
pub(super) struct VerifyProwlarrRelease {
    pub(super) guid: String,
    pub(super) indexer_id: i64,
    pub(super) title: String,
    pub(super) size: u64,
    pub(super) indexer: Option<String>,
}
pub(super) type Shared = Arc<Config>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SpecialProwlarrClientSettings {
    pub(super) enabled: bool,
    pub(super) download_client_id: i64,
}
