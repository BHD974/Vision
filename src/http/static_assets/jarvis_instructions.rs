use super::*;

pub(crate) async fn jarvis_instructions_js(
) -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../web/js/jarvis-instructions.js"),
    )
}
