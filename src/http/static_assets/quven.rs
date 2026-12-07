use super::*;

/// Serves the read-only Quven improvements panel.
pub(crate) async fn quven_improvable_module_js(
) -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../web/js/quven-improvable.js"),
    )
}

/// Serves the native Quven inventory evidence module for Media Doctor.
pub(crate) async fn quven_retention_module_js(
) -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../web/js/quven-retention.js"),
    )
}
