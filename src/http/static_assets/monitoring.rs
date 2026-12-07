use super::*;

/// Serves pure, read-only archive calculations shared by Monitoring and History.
pub(crate) async fn monitoring_analytics_js(
) -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../web/js/monitoring-analytics.js"),
    )
}

/// Serves the shared, bounded music artwork client.
pub(crate) async fn app_music_artwork_js() -> ([(header::HeaderName, &'static str); 1], &'static str)
{
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../web/js/app-music-artwork.js"),
    )
}

/// Serves the Plex history artwork fallback policy.
pub(crate) async fn plex_history_artwork_js(
) -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../web/js/plex-history-artwork.js"),
    )
}
