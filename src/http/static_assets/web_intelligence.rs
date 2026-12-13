use super::*;

pub(crate) async fn web_intelligence_js() -> ([(header::HeaderName, &'static str); 1], &'static str)
{
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../web/js/web-intelligence.js"),
    )
}
