use super::*;

/// Serves the safe aggregate-only Predictive diagnostics helper.
pub(crate) async fn predictive_diagnostic_js(
) -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../web/js/predictive-diagnostic.js"),
    )
}
