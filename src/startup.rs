use super::*;

pub(super) async fn run() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
    let token = env::var("ARR_MANAGER_ACCESS_TOKEN")
        .expect("ARR_MANAGER_ACCESS_TOKEN must be configured (at least 32 characters)");
    assert!(
        token.len() >= 32,
        "ARR_MANAGER_ACCESS_TOKEN must contain at least 32 characters"
    );
    let token = Some(token);
    let config_dir = env::var_os("ARR_MANAGER_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/config"));
    let file = config_dir.join("radarr.enc");
    let sonarr_file = config_dir.join("sonarr.enc");
    let prowlarr_file = config_dir.join("prowlarr.enc");
    let plex_file = config_dir.join("plex.enc");
    let jellyfin_file = config_dir.join("jellyfin.enc");
    let whisparr_file = config_dir.join("whisparr.enc");
    let quven_file = config_dir.join("quven.enc");
    let quven_mcp_file = config_dir.join("quven-mcp.enc");
    let tdarr_file = config_dir.join("tdarr.enc");
    let rdt_file = config_dir.join(Service::Rdt.filename());
    let lidarr_file = config_dir.join(Service::Lidarr.filename());
    let seerr_file = config_dir.join(Service::Seerr.filename());
    let deezer_file = config_dir.join("deezer.json");
    let stored_deezer = crate::storage::json_file::JsonFile::<crate::deezer::DeezerSettings>::new(
        deezer_file.clone(),
    )
    .load_or_default()
    .await
    .unwrap_or_else(|_| {
        tracing::warn!("Deezer settings unreadable; defaulting to enabled");
        crate::deezer::DeezerSettings::default()
    });
    let gotify_file = config_dir.join(Service::Gotify.filename());
    let secret = token.as_deref().unwrap_or_default();
    let stored_quven_mcp = match tokio::fs::read(&quven_mcp_file).await {
        Ok(data) => crate::security::crypto::decrypt_typed::<crate::quven::mcp::McpSettings>(
            &data,
            secret,
            b"quven-mcp-settings",
        ),
        Err(_) => None,
    };
    let stored_lidarr = load_encrypted_settings(&lidarr_file, secret, "Lidarr").await;
    let stored = load_encrypted_settings(&file, secret, "Radarr").await;
    let stored_sonarr = load_encrypted_settings(&sonarr_file, secret, "Sonarr").await;
    let stored_prowlarr = load_encrypted_settings(&prowlarr_file, secret, "Prowlarr").await;
    let stored_plex = load_encrypted_settings(&plex_file, secret, "Plex").await;
    let stored_jellyfin = load_encrypted_settings(&jellyfin_file, secret, "Jellyfin").await;
    let stored_whisparr = load_encrypted_settings(&whisparr_file, secret, "Whisparr").await;
    let stored_quven = load_encrypted_settings(&quven_file, secret, "Quven").await;
    let stored_tdarr = load_encrypted_settings(&tdarr_file, secret, "Tdarr").await;
    let stored_seerr = load_encrypted_settings(&seerr_file, secret, "Seerr").await;
    let stored_gotify = load_encrypted_settings(&gotify_file, secret, "Gotify").await;
    let stored_rdt = match tokio::fs::read(&rdt_file).await {
        Ok(bytes) => {
            let loaded = crate::security::crypto::decrypt_typed::<crate::rdt::RdtSettings>(
                &bytes,
                secret,
                b"rdt-settings",
            );
            if loaded.is_none() {
                tracing::warn!("RDT-Client settings could not be decrypted");
            }
            loaded
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => {
            tracing::warn!("RDT-Client settings could not be read");
            None
        }
    };
    let admin_file = config_dir.join("admin.json");
    // Fail closed: an unreadable or corrupt administrator file must never restore bootstrap access.
    let admin = match tokio::fs::read(&admin_file).await {
        Ok(bytes) => Some(
            serde_json::from_slice::<Admin>(&bytes)
                .expect("Invalid /config/admin.json; refusing to start"),
        ),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => panic!("Cannot read /config/admin.json; refusing to start: {err}"),
    };
    if token.as_deref().is_none_or(str::is_empty) {
        panic!("ARR_MANAGER_ACCESS_TOKEN is required for encrypted settings and signed sessions");
    }
    let special_hotfolder_file = config_dir.join("special-hotfolder.json");
    let special_hotfolder = match tokio::fs::read(&special_hotfolder_file).await {
        Ok(bytes) => serde_json::from_slice::<SpecialHotfolderSettings>(&bytes)
            .expect("Invalid special-hotfolder settings"),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            SpecialHotfolderSettings::default()
        }
        Err(err) => panic!("Cannot read special-hotfolder settings: {err}"),
    };
    let trusted_proxy = env::var("ARR_MANAGER_TRUSTED_PROXY").ok().map(|value| {
        value
            .parse::<IpAddr>()
            .expect("Invalid ARR_MANAGER_TRUSTED_PROXY IP")
    });
    let config = Arc::new(Config {
        network_policy: NetworkPolicy::Production,
        theme_dir: config_dir.join("theme-studio"),
        gateway: crate::gateway::GatewayState::load(config_dir.join("gateway.json"), secret)
            .await
            .expect("Invalid gateway configuration; refusing to start"),
        theme_lock: tokio::sync::Mutex::new(()),
        plex: RwLock::new(stored_plex),
        plex_file,
        jellyfin: RwLock::new(stored_jellyfin),
        jellyfin_file,
        whisparr: RwLock::new(stored_whisparr),
        whisparr_file,
        quven: RwLock::new(stored_quven),
        quven_file,
        quven_mcp: RwLock::new(stored_quven_mcp),
        quven_mcp_file,
        quven_mcp_write_lock: tokio::sync::Mutex::new(()),
        quven_mcp_revision: std::sync::atomic::AtomicU64::new(0),
        rdt: RwLock::new(stored_rdt),
        rdt_file,
        tdarr: RwLock::new(stored_tdarr),
        tdarr_file,
        seerr: RwLock::new(stored_seerr),
        seerr_file,
        lidarr: RwLock::new(stored_lidarr),
        lidarr_file,
        musicbrainz_gate: tokio::sync::Mutex::new(None),
        deezer_gate: tokio::sync::Mutex::new(None),
        deezer: RwLock::new(stored_deezer),
        deezer_file,
        deezer_write_lock: tokio::sync::Mutex::new(()),
        music_cache: tokio::sync::Mutex::new(std::collections::HashMap::new()),
        lidarr_pending: std::sync::Mutex::new(std::collections::HashSet::new()),
        seerr_request_lock: tokio::sync::Mutex::new(()),
        gotify: RwLock::new(stored_gotify),
        gotify_file,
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
        special_hotfolder: RwLock::new(special_hotfolder),
        special_hotfolder_file,
        sonarr_storage_scan: tokio::sync::Mutex::new(None),
        sonarr: RwLock::new(stored_sonarr),
        sonarr_file,
        prowlarr: RwLock::new(stored_prowlarr),
        prowlarr_file,
        settings: RwLock::new(stored),
        access_token: token,
        file,
        admin: RwLock::new(admin),
        admin_file,
        login_failures: tokio::sync::Mutex::new(
            crate::security::login_attempts::LoginAttempts::default(),
        ),
        trusted_proxy,
    });
    #[cfg(target_os = "linux")]
    if env::var("VISION_RECOVERY_ENABLED").as_deref() == Ok("1") {
        config.gateway.recovery.enable();
    }
    tokio::spawn(plex::global::collector::start(config.clone()));
    tokio::spawn(plex::collect(config.clone()));
    tokio::spawn(crate::gateway::collect_personal_history(config.clone()));
    tokio::spawn(monitoring::collect(config.clone()));
    tokio::spawn(crate::downloads::nas_monitor::collect(config.clone()));
    tokio::spawn(gotify::collect(config.clone()));
    tokio::spawn(crate::app::diagnostics::portainer::alerts::collect(
        config.clone(),
    ));
    let app = build_router(config);
    let addr = SocketAddr::from(([0, 0, 0, 0], 8080));
    tracing::info!(%addr, "ARR Manager listening");
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Cannot bind port");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .expect("Server failed");
}
