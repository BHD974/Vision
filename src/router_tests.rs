use super::*;

pub(super) fn test_state(dir: &std::path::Path) -> Shared {
    Arc::new(Config {
        network_policy: NetworkPolicy::LoopbackTest,
        theme_dir: dir.join("theme-studio"),
        gateway: crate::gateway::GatewayState::new(dir.join("gateway.json"), Default::default()),
        theme_lock: tokio::sync::Mutex::new(()),
        plex: RwLock::new(None),
        plex_file: dir.join("plex.enc"),
        jellyfin: RwLock::new(None),
        jellyfin_file: dir.join("jellyfin.enc"),
        whisparr: RwLock::new(None),
        whisparr_file: dir.join("whisparr.enc"),
        quven: RwLock::new(None),
        quven_file: dir.join("quven.enc"),
        quven_mcp: RwLock::new(None),
        quven_mcp_file: dir.join("quven-mcp.enc"),
        quven_mcp_write_lock: tokio::sync::Mutex::new(()),
        quven_mcp_revision: std::sync::atomic::AtomicU64::new(0),
        rdt: RwLock::new(None),
        rdt_file: dir.join("rdt.enc"),
        tdarr: RwLock::new(None),
        tdarr_file: dir.join("tdarr.enc"),
        seerr: RwLock::new(None),
        seerr_file: dir.join("seerr.enc"),
        lidarr: RwLock::new(None),
        lidarr_file: dir.join("lidarr.enc"),
        musicbrainz_gate: tokio::sync::Mutex::new(None),
        deezer_gate: tokio::sync::Mutex::new(None),
        deezer: RwLock::new(crate::deezer::DeezerSettings::default()),
        deezer_file: dir.join("deezer.json"),
        deezer_write_lock: tokio::sync::Mutex::new(()),
        music_cache: tokio::sync::Mutex::new(std::collections::HashMap::new()),
        lidarr_pending: std::sync::Mutex::new(std::collections::HashSet::new()),
        seerr_request_lock: tokio::sync::Mutex::new(()),
        gotify: RwLock::new(None),
        gotify_file: dir.join("gotify.enc"),
        recent_plex_lock: tokio::sync::Mutex::new(()),
        notification_preferences_lock: tokio::sync::Mutex::new(()),
        tdarr_cache: crate::tdarr::cache::StatisticsCache::default(),
        quven_cache: crate::quven::cache::QuvenCache::default(),
        quality_lock: tokio::sync::Mutex::new(()),
        dsm_capacity_slots: Arc::new(tokio::sync::Semaphore::new(1)),
        unraid_save_slots: Arc::new(tokio::sync::Semaphore::new(1)),
        truenas_save_slots: Arc::new(tokio::sync::Semaphore::new(1)),
        nas_monitor_lock: tokio::sync::Mutex::new(()),
        movie_candidate_cache: tokio::sync::Mutex::new(None),
        series_candidate_cache: tokio::sync::Mutex::new(None),
        special_hotfolder: RwLock::new(SpecialHotfolderSettings::default()),
        special_hotfolder_file: dir.join("special-hotfolder.json"),
        sonarr_storage_scan: tokio::sync::Mutex::new(None),
        sonarr: RwLock::new(None),
        sonarr_file: dir.join("sonarr.enc"),
        prowlarr: RwLock::new(None),
        prowlarr_file: dir.join("prowlarr.enc"),
        settings: RwLock::new(None),
        access_token: Some("test-only-secret-at-least-32-characters".into()),
        file: dir.join("radarr.enc"),
        admin: RwLock::new(Some(Admin {
            username: "admin".into(),
            password_hash: "unused".into(),
            session_version: 1,
        })),
        admin_file: dir.join("admin.json"),
        login_failures: tokio::sync::Mutex::new(
            crate::security::login_attempts::LoginAttempts::default(),
        ),
        trusted_proxy: None,
    })
}

pub(super) async fn test_server(app: Router) -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    (format!("http://{addr}"), task)
}

#[path = "router_tests/assets_security.rs"]
mod assets_security;
#[path = "router_tests/favicon_validation.rs"]
mod favicon_validation;
#[path = "router_tests/intelligence.rs"]
mod intelligence;
#[path = "router_tests/lidarr.rs"]
mod lidarr;
#[path = "router_tests/mutations.rs"]
mod mutations;
#[path = "router_tests/prowlarr_special.rs"]
mod prowlarr_special;
#[path = "router_tests/releases.rs"]
mod releases;
#[path = "router_tests/service_artwork.rs"]
mod service_artwork;

#[path = "router_tests/memory.rs"]
mod memory;
#[path = "router_tests/plex_live_catalogue.rs"]
mod plex_live_catalogue;
#[path = "router_tests/plex_watch_status.rs"]
mod plex_watch_status;

#[path = "router_tests/gateway.rs"]
mod gateway;
#[path = "router_tests/theme_studio.rs"]
mod theme_studio;

#[path = "router_tests/quven_inventory.rs"]
mod quven_inventory;
#[path = "router_tests/quven_mcp.rs"]
mod quven_mcp;

#[path = "router_tests/nas.rs"]
mod nas;

#[path = "router_tests/recovery.rs"]
mod recovery;

#[path = "router_tests/recovery_retention.rs"]
mod recovery_retention;

#[path = "router_tests/recovery_acceptance.rs"]
mod recovery_acceptance;
