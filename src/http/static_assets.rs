use super::super::*;

pub(crate) async fn health() -> Json<Value> {
    Json(json!({"status":"ok","service":"arr-manager"}))
}
pub(crate) async fn logo() -> ([(header::HeaderName, &'static str); 2], &'static [u8]) {
    (
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        include_bytes!("../logo.png"),
    )
}
// Only explicit bundled artwork routes are exposed.
macro_rules! service_logo_handler {
    ($name:ident, $file:literal) => {
        pub(crate) async fn $name() -> ([(header::HeaderName, &'static str); 2], &'static [u8]) {
            (
                [
                    (header::CONTENT_TYPE, "image/png"),
                    (header::CACHE_CONTROL, "public, max-age=86400"),
                ],
                include_bytes!($file),
            )
        }
    };
}

service_logo_handler!(service_logo_radarr, "../service-logos/radarr.png");
service_logo_handler!(service_logo_sonarr, "../service-logos/sonarr.png");
service_logo_handler!(service_logo_prowlarr, "../service-logos/prowlarr.png");
service_logo_handler!(service_logo_plex, "../service-logos/plex.png");
service_logo_handler!(service_logo_quven, "../service-logos/quven.png");
service_logo_handler!(service_logo_tdarr, "../service-logos/tdarr.png");
service_logo_handler!(service_logo_rdtclient, "../service-logos/rdtclient.png");
service_logo_handler!(service_logo_seerr, "../service-logos/seerr.png");
service_logo_handler!(service_logo_lidarr, "../service-logos/lidarr.png");
service_logo_handler!(service_logo_gotify, "../service-logos/gotify.png");
pub(crate) async fn favicon() -> ([(header::HeaderName, &'static str); 2], &'static [u8]) {
    (
        [
            (header::CONTENT_TYPE, "image/x-icon"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        include_bytes!("../favicon.ico"),
    )
}
pub(crate) async fn dashboard() -> ([(header::HeaderName, &'static str); 2], String) {
    let version = match env!("CARGO_PKG_VERSION") {
        "0.9.3-beta.3" => "0.9.3.2 Beta".to_owned(),
        "0.9.1-beta.4" => "0.9.1.3 Beta".to_owned(),
        other => other
            .replace("-alpha.", " Alpha ")
            .replace("-beta.", " Beta "),
    };
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        include_str!("../dashboard.html").replace("__APP_VERSION__", &version),
    )
}
pub(crate) async fn dashboard_css() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("../dashboard.css"),
    )
}
/// Serves the Cosmic Dark presentation layer separately from the dashboard base styles.
pub(crate) async fn cosmic_dark_css() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("../cosmic-dark.css"),
    )
}
pub(crate) async fn dashboard_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/entry.js"),
    )
}

/// Serves the local Gateway management module.
pub(crate) async fn gateway_module_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/gateway.js"),
    )
}

pub(crate) async fn dashboard_api_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/api.js"),
    )
}

/// Serves the authenticated read-only discovery frontend module.
pub(crate) async fn discovery_module_js() -> ([(header::HeaderName, &'static str); 1], &'static str)
{
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/discovery.js"),
    )
}

/// Serves Deezer catalogue settings frontend.
pub(crate) async fn deezer_module_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/deezer.js"),
    )
}

/// Serves the Lidarr artist discovery and confirmation frontend.
pub(crate) async fn lidarr_module_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/lidarr.js"),
    )
}

/// Serves the Seerr request and settings frontend.
pub(crate) async fn seerr_module_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/seerr.js"),
    )
}

pub(crate) async fn dashboard_module_js() -> ([(header::HeaderName, &'static str); 1], &'static str)
{
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/dashboard.js"),
    )
}

#[path = "static_assets/predictive.rs"]
mod predictive;
pub(crate) use predictive::predictive_diagnostic_js;

pub(crate) async fn intelligence_module_js(
) -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/intelligence.js"),
    )
}

pub(crate) async fn quality_module_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/quality.js"),
    )
}

pub(crate) async fn sonarr_analysis_js() -> ([(header::HeaderName, &'static str); 1], &'static str)
{
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/sonarr-analysis.js"),
    )
}

pub(crate) async fn quven_module_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/quven.js"),
    )
}

pub(crate) async fn plex_module_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/plex.js"),
    )
}

pub(crate) async fn integration_settings_js(
) -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/integration-settings.js"),
    )
}

pub(crate) async fn integration_probe_js() -> ([(header::HeaderName, &'static str); 1], &'static str)
{
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/integration-probe.js"),
    )
}

pub(crate) async fn release_identity_js() -> ([(header::HeaderName, &'static str); 1], &'static str)
{
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/release-identity.js"),
    )
}

pub(crate) async fn radarr_objectives_js() -> ([(header::HeaderName, &'static str); 1], &'static str)
{
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/radarr-objectives.js"),
    )
}

pub(crate) async fn radarr_library_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/radarr-library.js"),
    )
}

pub(crate) async fn radarr_details_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/radarr-details.js"),
    )
}

pub(crate) async fn sonarr_objectives_js() -> ([(header::HeaderName, &'static str); 1], &'static str)
{
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/sonarr-objectives.js"),
    )
}

pub(crate) async fn release_panel_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/release-panel.js"),
    )
}

pub(crate) async fn sonarr_search_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/sonarr-search.js"),
    )
}

pub(crate) async fn season_search_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/season-search.js"),
    )
}

pub(crate) async fn sonarr_library_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/sonarr-library.js"),
    )
}

#[path = "static_assets/approvals.rs"]
mod approvals;
pub(crate) use approvals::approvals_module_js;
#[path = "static_assets/module_visibility.rs"]
mod module_visibility;
pub(crate) use module_visibility::{account_js, module_visibility_js, music_artwork_js};

pub(crate) async fn gotify_module_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/gotify.js"),
    )
}

pub(crate) async fn tdarr_module_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/tdarr.js"),
    )
}

pub(crate) async fn dom_module_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/dom.js"),
    )
}

/// Serves the read-only RDT-Client settings module.
pub(crate) async fn rdt_module_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/rdt.js"),
    )
}

pub(crate) async fn downloads_module_js() -> ([(header::HeaderName, &'static str); 1], &'static str)
{
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/downloads.js"),
    )
}

pub(crate) async fn monitoring_module_js() -> ([(header::HeaderName, &'static str); 1], &'static str)
{
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/monitoring.js"),
    )
}
#[path = "static_assets/monitoring.rs"]
mod monitoring;
pub(crate) use monitoring::plex_history_artwork_js as plex_history_js;
pub(crate) use monitoring::{app_music_artwork_js, monitoring_analytics_js};

/// Serves the read-only storage source comparison module.
pub(crate) async fn storage_sources_js() -> ([(header::HeaderName, &'static str); 1], &'static str)
{
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/storage-sources.js"),
    )
}

/// Serves the read-only Storage Optimizer presentation module.
pub(crate) async fn storage_module_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/storage.js"),
    )
}

#[path = "static_assets/quven.rs"]
mod quven;
pub(crate) use quven::{quven_improvable_module_js, quven_retention_module_js};

/// Serves the read-only series-first media retention module.
pub(crate) async fn media_retention_module_js(
) -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/media-retention.js"),
    )
}

/// Serves the read-only Media Doctor presentation module.
pub(crate) async fn media_doctor_module_js(
) -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/media-doctor.js"),
    )
}

pub(crate) async fn tab_refresh_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/tab-refresh.js"),
    )
}

/// Serves the optional service artwork enhancement module.
pub(crate) async fn service_artwork_js() -> ([(header::HeaderName, &'static str); 1], &'static str)
{
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/service-artwork.js"),
    )
}

pub(crate) async fn integration_dialogs_js(
) -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/integration-dialogs.js"),
    )
}

#[path = "static_assets/cosmic.rs"]
mod cosmic;
pub(crate) use cosmic::{cosmic_footer, cosmic_hero, cosmic_login_background, cosmic_sidebar};

pub(crate) async fn theme_studio_css() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("../theme-studio.css"),
    )
}

pub(crate) async fn theme_studio_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../web/js/theme-studio.js"),
    )
}
