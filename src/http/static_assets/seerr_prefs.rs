use super::*;

/// Serves administrator preferences for Seerr.
pub(crate) async fn seerr_prefs_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../web/js/seerr-prefs.js"),
    )
}
