use super::*;

/// Shared protected read-only media routes, secured by the parent router layer.
pub(super) fn routes() -> Router<Shared> {
    Router::new()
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

/// Public bundled logos; kept independent of protected media endpoints.
pub(super) fn service_logos() -> Router<Shared> {
    Router::new()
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
}
