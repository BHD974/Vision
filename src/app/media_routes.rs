use super::*;
use axum::http::header;

/// Shared protected media routes, secured by the parent router layer.
pub(super) fn routes(config: Shared) -> Router<Shared> {
    use gateway::personal_schedule;
    use plex::global::collector;
    let recovery = Router::new()
        .route(
            "/api/recovery/catalog",
            get(crate::storage::recovery::catalog),
        )
        .route("/api/recovery/plan", post(crate::storage::recovery::plan));
    #[cfg(target_os = "linux")]
    let recovery = recovery
        .route(
            "/api/recovery/jobs",
            get(crate::storage::recovery_jobs::status).post(crate::storage::recovery_jobs::start),
        )
        .route(
            "/api/recovery/destinations/probe",
            post(crate::storage::recovery_jobs::probe),
        )
        .route(
            "/api/recovery/retention/preview",
            post(crate::storage::recovery_jobs::retention_preview),
        )
        .route(
            "/api/recovery/jobs/reconcile",
            post(crate::storage::recovery_jobs::reconcile),
        )
        .route(
            "/api/recovery/jobs/close",
            post(crate::storage::recovery_jobs::close),
        )
        .route(
            "/api/recovery/jobs/drill",
            post(crate::storage::recovery_jobs::restore_drill),
        );
    let agents = Router::new()
        .route(
            "/api/settings/gateway/agents",
            get(gateway::agents::status).post(gateway::agents::save),
        )
        .route(
            "/api/settings/gateway/agents/probe",
            post(gateway::agents::probe),
        )
        .route(
            "/api/settings/gateway/agents/advisory",
            post(gateway::agents::advisory::run),
        )
        .layer(axum::extract::DefaultBodyLimit::max(16 * 1024))
        .route_layer(middleware::from_fn_with_state(
            config.clone(),
            super::app_security::check_registered_session,
        ));
    let home_assistant = Router::new()
        .route(
            "/api/settings/home-assistant",
            get(crate::home_assistant::status).post(crate::home_assistant::save),
        )
        .route(
            "/api/settings/home-assistant/test",
            post(crate::home_assistant::test),
        )
        .route(
            "/api/settings/home-assistant/entities",
            post(crate::home_assistant::entities),
        )
        .route(
            "/api/settings/home-assistant/commands/preview",
            post(crate::home_assistant::preview),
        )
        .route(
            "/api/settings/home-assistant/commands/prepare",
            post(crate::home_assistant::prepare),
        )
        .route(
            "/api/settings/home-assistant/commands/execute",
            post(crate::home_assistant::execute),
        )
        .layer(axum::extract::DefaultBodyLimit::max(16 * 1024))
        .route_layer(middleware::from_fn_with_state(
            config.clone(),
            super::app_security::check_registered_session,
        ));
    let watch_status = Router::new()
        .route(
            "/api/plex/watch-status/schedule",
            get(plex::retired_watch_index).post(plex::retired_watch_index),
        )
        .route(
            "/api/plex/watch-status/evidence/:section/:offset/:filter",
            get(plex::watch_status_page),
        )
        .route(
            "/api/plex/watch-status/snapshot/:section",
            get(plex::retired_watch_index),
        )
        .route(
            "/api/plex/watch-status/index/:section",
            get(plex::retired_watch_index).post(plex::retired_watch_index),
        )
        .layer(axum::extract::DefaultBodyLimit::max(1024))
        .route_layer(middleware::from_fn_with_state(
            config.clone(),
            super::app_security::check_registered_session,
        ));
    Router::new()
        .merge(watch_status)
        .merge(agents)
        .merge(home_assistant)
        .merge(
            recovery
                .layer(axum::extract::DefaultBodyLimit::max(1024))
                .route_layer(middleware::from_fn_with_state(
                    config,
                    super::app_security::check_registered_session,
                )),
        )
        .route(
            "/api/settings/nas/truenas",
            get(crate::downloads::truenas::status).post(crate::downloads::truenas::save),
        )
        .route(
            "/api/settings/nas/truenas/test",
            post(crate::downloads::truenas::test),
        )
        .route(
            "/api/settings/nas/unraid",
            get(crate::downloads::unraid::status).post(crate::downloads::unraid::save),
        )
        .route(
            "/api/settings/nas/unraid/test",
            post(crate::downloads::unraid::test),
        )
        .route(
            "/api/storage/truenas/configured-capacity",
            post(crate::downloads::truenas::configured_capacity),
        )
        .route(
            "/api/storage/unraid/configured-capacity",
            post(crate::downloads::unraid::configured_capacity),
        )
        .route(
            "/api/storage/unraid/capacity",
            post(crate::downloads::unraid::capacity),
        )
        .route(
            "/api/settings/gateway/personal-schedule",
            get(personal_schedule::status).post(personal_schedule::save),
        )
        .route(
            "/api/settings/gateway/memory",
            get(gateway::memory::status).post(gateway::memory::save),
        )
        .route(
            "/api/settings/gateway/personal-timeline",
            get(gateway::personal_timeline),
        )
        .route(
            "/api/plex/global-index",
            get(collector::status).post(collector::configure),
        )
        .route(
            "/api/settings/seerr/preferences",
            post(gateway::seerr_options::defaults::manage),
        )
        .route(
            "/api/settings/whisparr",
            get(crate::downloads::whisparr::status).post(crate::downloads::whisparr::save),
        )
        .route(
            "/api/settings/whisparr/test",
            post(crate::downloads::whisparr::test),
        )
        .route("/api/plex/children/:id/:offset", get(plex::children))
        .route(
            "/api/plex/matches/:section/:offset",
            get(plex::match_inventory),
        )
        .route("/api/plex/statistics", get(plex::statistics))
        .route("/api/plex/retention", post(plex::save_retention))
        .route("/api/plex/history/:offset", get(plex::playback_history))
        .route("/api/plex/poster/:id", get(plex::poster))
        .route(
            "/api/plex/libraries/:section/:offset",
            get(plex::library_inventory),
        )
        .route("/api/plex/sessions", get(plex::active_sessions))
        .route("/api/plex/overview", get(plex::overview))
        .route("/api/plex/recently-added", get(plex::recently_added))
        .route("/api/settings/plex", get(plex::status).post(plex::save))
        .route("/api/settings/plex/test", post(plex::test))
        .route(
            "/api/settings/jellyfin",
            get(jellyfin::status).post(jellyfin::save),
        )
        .route("/api/settings/jellyfin/test", post(jellyfin::test))
        .route("/api/jellyfin/server", get(jellyfin::server))
        .route("/api/jellyfin/sessions", get(jellyfin::sessions))
        .route("/api/jellyfin/poster/:id", get(jellyfin::poster))
        .route(
            "/api/jellyfin/recently-added",
            get(jellyfin::recently_added),
        )
}

/// Public bundled assets; kept independent of protected media endpoints.
pub(super) fn bundled_assets() -> Router<Shared> {
    Router::new()
        .route("/web/js/agents.js", get(agents_js))
        .route("/web/js/home-assistant.js", get(home_assistant_js))
        .route("/service-logos/radarr.png", get(service_logo_radarr))
        .route("/service-logos/sonarr.png", get(service_logo_sonarr))
        .route("/service-logos/prowlarr.png", get(service_logo_prowlarr))
        .route("/service-logos/plex.png", get(service_logo_plex))
        .route("/service-logos/quven.png", get(service_logo_quven))
        .route("/service-logos/tdarr.png", get(service_logo_tdarr))
        .route("/service-logos/rdtclient.png", get(service_logo_rdtclient))
        .route("/service-logos/seerr.png", get(service_logo_seerr))
        .route("/service-logos/lidarr.png", get(service_logo_lidarr))
        .route("/service-logos/gotify.png", get(service_logo_gotify))
        .route(
            "/service-logos/qbittorrent.png",
            get(service_logo_qbittorrent),
        )
        .route(
            "/service-logos/transmission.png",
            get(service_logo_transmission),
        )
        .route(
            "/service-logos/download-station.png",
            get(service_logo_download_station),
        )
        .route("/service-logos/portainer.png", get(service_logo_portainer))
        .route("/service-logos/deezer.png", get(service_logo_deezer))
        .route("/service-logos/jellyfin.png", get(service_logo_jellyfin))
        .route("/service-logos/whisparr.png", get(service_logo_whisparr))
        .route("/service-logos/synology.png", get(service_logo_synology))
        .route("/service-logos/truenas.png", get(service_logo_truenas))
        .route("/service-logos/unraid.png", get(service_logo_unraid))
}

/// Serves the timeline controls without embedding any personal data.
pub(super) async fn timeline_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/timeline.js"),
    )
}

/// Serves the administrator memory controls without any saved preferences.
pub(super) async fn memory_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/memory.js"),
    )
}

/// Serves the administrator recovery controls without embedding private data.
pub(super) async fn recovery_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/recovery.js"),
    )
}

/// Serves the public script; credentials and configuration remain protected.
pub(super) async fn agents_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/agents.js"),
    )
}

/// Serves the public script without private home state or credentials.
pub(super) async fn home_assistant_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/home-assistant.js"),
    )
}
