use super::*;

pub(crate) async fn approvals_module_js() -> ([(header::HeaderName, &'static str); 1], &'static str)
{
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../web/js/approvals.js"),
    )
}

pub(crate) async fn approval_link_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../web/js/approval-link.js"),
    )
}
