#[path = "diagnostics.rs"]
pub(crate) mod diagnostics;
#[path = "integrations/lidarr.rs"]
pub(crate) mod lidarr;
mod media_routes;
mod ui_preferences;
use super::*;
use crate::gateway;
use crate::http::theme_studio;
use axum::{
    extract::Request,
    http::Method,
    middleware::{self, Next},
    response::Response,
};
#[path = "app_security.rs"]
mod app_security;
use app_security::{check_origin, check_session, security_headers};
fn public_routes() -> Router<Shared> {
    Router::new()
        .route("/", get(dashboard))
        .route("/dashboard.css", get(dashboard_css))
        .route("/cosmic-assets/cosmic-hero.webp", get(cosmic_hero))
        .route("/cosmic-assets/cosmic-sidebar.webp", get(cosmic_sidebar))
        .route("/cosmic-assets/cosmic-footer.webp", get(cosmic_footer))
        .route(
            "/cosmic-assets/login-background.webp",
            get(cosmic_login_background),
        )
        .route("/cosmic-dark.css", get(cosmic_dark_css))
        .route("/theme-studio.css", get(theme_studio_css))
        .route("/theme-assets/:kind", get(theme_studio::serve))
        .route("/dashboard.js", get(dashboard_js))
        .route("/web/js/i18n.js", get(i18n_module_js))
        .route("/web/js/language-settings.js", get(language_settings_js))
        .route("/web/i18n/:language", get(i18n_catalog))
        .route("/web/api.js", get(dashboard_api_js))
        .route("/web/js/dashboard.js", get(dashboard_module_js))
        .route("/web/js/seerr-prefs.js", get(seerr_prefs_js))
        .route("/web/js/seerr.js", get(seerr_module_js))
        .route("/web/js/lidarr.js", get(lidarr_module_js))
        .route("/web/js/deezer.js", get(deezer_module_js))
        .route("/web/js/intelligence.js", get(intelligence_module_js))
        .route(
            "/web/js/predictive-diagnostic.js",
            get(predictive_diagnostic_js),
        )
        .route("/web/js/discovery.js", get(discovery_module_js))
        .route("/web/js/quality.js", get(quality_module_js))
        .route("/web/js/storage-sources.js", get(storage_sources_js))
        .route("/web/js/storage.js", get(storage_module_js))
        .route("/web/js/recovery.js", get(media_routes::recovery_js))
        .route("/web/js/media-doctor.js", get(media_doctor_module_js))
        .route("/web/js/media-retention.js", get(media_retention_module_js))
        .route("/web/js/quven-retention.js", get(quven_retention_module_js))
        .route(
            "/web/js/quven-improvable.js",
            get(quven_improvable_module_js),
        )
        .route("/web/js/plex.js", get(plex_module_js))
        .route("/web/js/jellyfin.js", get(jellyfin_module_js))
        .route("/web/js/quven.js", get(quven_module_js))
        .route("/web/js/dom.js", get(dom_module_js))
        .route("/web/js/service-artwork.js", get(service_artwork_js))
        .route("/web/js/tdarr.js", get(tdarr_module_js))
        .route("/web/js/gotify.js", get(gotify_module_js))
        .route("/web/js/portainer.js", get(diagnostics::portainer_js))
        .route("/web/js/approvals.js", get(approvals_module_js))
        .route("/web/js/approval-link.js", get(approval_link_js))
        .route("/web/js/rdt.js", get(rdt_module_js))
        .route("/web/js/downloads.js", get(downloads_module_js))
        .route("/web/js/monitoring.js", get(monitoring_module_js))
        .route(
            "/web/js/monitoring-analytics.js",
            get(monitoring_analytics_js),
        )
        .route("/web/js/radarr-library.js", get(radarr_library_js))
        .route("/web/js/radarr-details.js", get(radarr_details_js))
        .route("/web/js/sonarr-objectives.js", get(sonarr_objectives_js))
        .route("/web/js/release-panel.js", get(release_panel_js))
        .route("/web/js/sonarr-search.js", get(sonarr_search_js))
        .route("/web/js/season-search.js", get(season_search_js))
        .route("/web/js/sonarr-library.js", get(sonarr_library_js))
        .route("/web/js/account.js", get(account_js))
        .route("/web/js/module-visibility.js", get(module_visibility_js))
        .route("/web/js/music-artwork.js", get(music_artwork_js))
        .route("/web/js/app-music-artwork.js", get(app_music_artwork_js))
        .route("/web/js/plex-history-artwork.js", get(plex_history_js))
        .route("/web/js/theme-studio.js", get(theme_studio_js))
        .route("/web/js/memory.js", get(media_routes::memory_js))
        .route("/web/js/timeline.js", get(media_routes::timeline_js))
        .route("/web/js/gateway.js", get(gateway_module_js))
        .route(
            "/web/js/jarvis-instructions.js",
            get(jarvis_instructions_js),
        )
        .route("/web/js/web-intelligence.js", get(web_intelligence_js))
        .route("/web/js/console.js", get(diagnostics::console_module_js))
        .route("/web/js/tab-refresh.js", get(tab_refresh_js))
        .route(
            "/web/js/integration-dialogs.js",
            get(integration_dialogs_js),
        )
        .route("/web/js/radarr-objectives.js", get(radarr_objectives_js))
        .route("/web/js/release-identity.js", get(release_identity_js))
        .route("/web/js/integration-probe.js", get(integration_probe_js))
        .route(
            "/web/js/integration-settings.js",
            get(integration_settings_js),
        )
        .route("/web/js/sonarr-analysis.js", get(sonarr_analysis_js))
        .route("/health", get(health))
        .route("/logo.png", get(logo))
        .merge(media_routes::bundled_assets())
        .route("/favicon.ico", get(favicon))
        .route("/api/account/status", get(account_status))
        .route("/api/account/register", post(register))
        .route("/api/account/login", post(login))
        .route("/api/account/reset", post(reset_password))
        .route_layer(middleware::from_fn(check_origin))
}
fn protected_routes(config: Shared) -> Router<Shared> {
    Router::new()
        .route(
            "/api/settings/gateway",
            get(gateway::admin::status).post(gateway::admin::update),
        )
        .route(
            "/api/settings/gateway/keys",
            post(gateway::admin::create_key),
        )
        .route(
            "/api/settings/gateway/keys/:id",
            axum::routing::delete(gateway::admin::revoke_key).patch(gateway::admin::update_key),
        )
        .route(
            "/api/settings/gateway/keys/:id/rotate",
            post(gateway::admin::rotate_key),
        )
        .route(
            "/api/settings/gateway/instructions",
            get(gateway::instructions::status).post(gateway::instructions::save),
        )
        .route(
            "/api/settings/gateway/personal-profiles",
            get(gateway::personal_identity::profiles),
        )
        .route(
            "/api/settings/gateway/personal-identity",
            get(gateway::personal_identity::status).post(gateway::personal_identity::save),
        )
        .route(
            "/api/settings/gateway/activity",
            get(gateway::admin::activity),
        )
        .route(
            "/api/settings/web-intelligence",
            get(gateway::web_settings::status).post(gateway::web_settings::save),
        )
        .merge(diagnostics::routes())
        .merge(ui_preferences::routes())
        .merge(gateway::approvals::observation::routes())
        .route(
            "/api/approvals/:id/grab",
            post(gateway::approvals::release::execute),
        )
        .route(
            "/api/approvals/:id/preflight-arr",
            get(gateway::approvals::preflight_arr),
        )
        .route(
            "/api/approvals/:id/validate-arr-draft",
            post(gateway::approvals::validate_arr_draft),
        )
        .route(
            "/api/approvals/:id/execute-arr",
            post(gateway::approvals::execute_arr),
        )
        .route(
            "/api/approvals/:id/preflight-seerr",
            get(gateway::approvals::preflight_seerr),
        )
        .route(
            "/api/approvals/:id/execute-seerr",
            post(gateway::approvals::execute_seerr),
        )
        .route(
            "/api/approvals/:id/decision",
            post(gateway::approvals::decide),
        )
        .route("/api/theme/assets", get(theme_studio::status))
        .route(
            "/api/theme/assets/:kind",
            post(theme_studio::upload)
                .delete(theme_studio::restore)
                .layer(axum::extract::DefaultBodyLimit::max(8 * 1024 * 1024)),
        )
        .route(
            "/api/settings/gotify",
            get(gotify::status).post(gotify::save),
        )
        .route("/api/settings/gotify/test", post(gotify::test))
        .route("/api/settings/seerr", get(seerr::status).post(seerr::save))
        .route("/api/settings/seerr/test", post(seerr::test))
        .route(
            "/api/settings/lidarr",
            get(lidarr_settings_status).post(save_lidarr_settings),
        )
        .route("/api/settings/lidarr/test", post(test_lidarr_settings))
        .route(
            "/api/settings/deezer",
            get(deezer::status).post(deezer::save),
        )
        .route("/api/settings/deezer/test", post(deezer::test))
        .route("/api/deezer/discovery", get(deezer::music_discovery))
        .route("/api/deezer/album-artwork", get(deezer::album_artwork))
        .route("/api/lidarr/artists/search", get(lidarr::search))
        .route("/api/lidarr/options", get(lidarr::options::options))
        .route("/api/lidarr/artists/validate", post(lidarr::add::preview))
        .route("/api/lidarr/artists", post(lidarr::add::create))
        .route("/api/seerr/search", get(seerr::search))
        .route("/api/seerr/discovery", get(seerr::discovery_trending))
        .route("/api/seerr/recently-added", get(seerr::recently_added))
        .route("/api/seerr/media/:kind/:id", get(seerr::details))
        .route("/api/seerr/requests", get(seerr::requests))
        .route("/api/seerr/account", get(seerr::account))
        .route("/api/seerr/destinations", get(seerr::list_destinations))
        .route("/api/seerr/request/validate", post(seerr::validate_intent))
        .route("/api/seerr/request", post(seerr::create_request))
        .route("/api/gotify/test-message", post(gotify::send_test))
        .route(
            "/api/gotify/test-import/:kind",
            post(gotify::send_import_test),
        )
        .route("/api/gotify/plex-scan", post(gotify::scan_plex))
        .route("/api/gotify/deliveries", get(gotify::delivery_status))
        .route(
            "/api/gotify/preferences",
            get(gotify::preferences_status).post(gotify::save_preferences),
        )
        .route(
            "/api/settings/notifications",
            get(gotify::preferences_status).post(gotify::save_preferences),
        )
        .route(
            "/api/settings/notifications/categories",
            get(gotify::category_status).post(gotify::save_categories),
        )
        .route("/api/settings/tdarr", get(tdarr::status).post(tdarr::save))
        .route("/api/settings/tdarr/test", post(tdarr::test))
        .route("/api/tdarr/server", get(tdarr::server))
        .route("/api/tdarr/nodes", get(tdarr::nodes))
        .route("/api/tdarr/statistics", get(tdarr::statistics))
        .route("/api/tdarr/readiness", get(tdarr::readiness))
        .route("/api/tdarr/resources", get(tdarr::resources))
        .route("/api/tdarr/diagnostics", get(tdarr::diagnostics))
        .route("/api/settings/quven", get(quven::status).post(quven::save))
        .route("/api/settings/quven/test", post(quven::test))
        .route(
            "/api/settings/quven/mcp",
            get(quven::mcp::status).post(quven::mcp::save),
        )
        .route("/api/settings/quven/mcp/test", post(quven::mcp::test))
        .route("/api/settings/quven/mcp/disable", post(quven::mcp::disable))
        .route("/api/quven/server", get(quven::server))
        .route("/api/quven/libraries", get(quven::libraries))
        .route("/api/quven/statistics", get(quven::statistics))
        .route("/api/quven/sessions", get(quven::sessions))
        .route("/api/quven/history/:offset", get(quven::history))
        .route(
            "/api/quven/items/:library/:kind/:page",
            get(quven::inventory::list),
        )
        .route(
            "/api/quven/improvable/:library/:reason/:page",
            get(quven::improvable::list),
        )
        .merge(media_routes::routes(config.clone()))
        .route("/api/monitoring/samples", get(monitoring::samples))
        .route("/api/monitoring/analytics", get(monitoring::analytics))
        .route(
            "/api/predictive/summary",
            get(monitoring::predictive_summary),
        )
        .route(
            "/api/monitoring/history/:source",
            get(monitoring::archived_history),
        )
        .route(
            "/api/sonarr/objectives",
            get(get_sonarr_objectives).post(save_sonarr_objectives),
        )
        .route("/api/account/logout", post(logout))
        .route("/api/account/password", post(change_password))
        .route(
            "/api/settings/special-hotfolder",
            get(get_special_hotfolder_settings).post(save_special_hotfolder_settings),
        )
        .route(
            "/api/settings/special-hotfolder/test",
            post(test_special_hotfolder_settings),
        )
        .route(
            "/api/settings/special-hotfolder/clients",
            get(list_special_prowlarr_clients),
        )
        .route("/api/sonarr/series", get(sonarr_series))
        .route("/api/sonarr/storage", get(sonarr_storage))
        .route(
            "/api/sonarr/series/:series_id/episodes",
            get(sonarr_episodes),
        )
        .route(
            "/api/sonarr/series/:series_id/seasons/:season_number/releases",
            get(sonarr_season_releases),
        )
        .route(
            "/api/sonarr/series/:series_id/episodes/:episode_id/releases",
            get(sonarr_episode_releases),
        )
        .route(
            "/api/sonarr/series/:series_id/episodes/:episode_id/grab",
            post(sonarr_episode_grab),
        )
        .route(
            "/api/prowlarr/series/:series_id/seasons/:season_number/releases",
            get(prowlarr_season_releases),
        )
        .route(
            "/api/prowlarr/series/:series_id/episodes/:episode_id/releases",
            get(prowlarr_episode_releases),
        )
        .route(
            "/api/prowlarr/series/:series_id/specials/:episode_id/releases",
            get(prowlarr_special_releases),
        )
        .route(
            "/api/prowlarr/series/:series_id/specials/:episode_id/verify",
            post(verify_prowlarr_special),
        )
        .route(
            "/api/prowlarr/series/:series_id/specials/:episode_id/grab",
            post(grab_prowlarr_special),
        )
        .route("/api/radarr/movies", get(radarr_movies))
        .route(
            "/api/radarr/movies/:movie_id/releases",
            get(radarr_releases),
        )
        .route("/api/radarr/movies/:movie_id/grab", post(radarr_grab))
        .route("/api/settings/rdt", get(rdt::status).post(rdt::save))
        .route("/api/settings/rdt/test", post(rdt::test))
        .route("/api/downloads/rdt", get(rdt::torrents))
        .route("/api/downloads/queues", get(downloads::queues))
        .route("/api/downloads/center", get(downloads::center))
        .route("/api/dashboard/activity", get(dashboard_activity))
        .route("/api/intelligence/summary", get(intelligence_summary))
        .route(
            "/api/settings/radarr/library-objectives",
            get(get_library_objectives).post(save_library_objectives),
        )
        .route(
            "/api/settings/radarr/movie-objectives",
            get(get_movie_objectives),
        )
        .route(
            "/api/settings/radarr/movie-objectives/:id",
            post(save_movie_objectives),
        )
        .route("/api/dashboard/integrations", get(dashboard_integrations))
        .route(
            "/api/settings/radarr/quality-objectives",
            get(get_quality_objectives).post(save_quality_objectives),
        )
        .route(
            "/api/settings/radarr",
            get(settings_status).post(save_settings),
        )
        .route("/api/settings/radarr/test", post(test_settings))
        .route("/api/settings/prowlarr/test", post(test_prowlarr_settings))
        .route("/api/settings/sonarr/test", post(test_sonarr_settings))
        .route(
            "/api/settings/sonarr",
            get(sonarr_settings_status).post(save_sonarr_settings),
        )
        .route(
            "/api/settings/prowlarr",
            get(prowlarr_settings_status).post(save_prowlarr_settings),
        )
        .route_layer(middleware::from_fn_with_state(config, check_session))
        .route_layer(middleware::from_fn(check_origin))
}
/// Constructs the HTTP router with the supplied application state.
pub(super) fn build_router(config: Shared) -> Router {
    public_routes()
        .merge(protected_routes(config.clone()))
        .merge(gateway::routes(config.clone()))
        .layer(middleware::from_fn(security_headers))
        .with_state(config)
}
