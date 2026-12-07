use super::*;

pub(crate) async fn i18n_module_js() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../web/js/i18n.js"),
    )
}

pub(crate) async fn i18n_catalog(
    axum::extract::Path(language): axum::extract::Path<String>,
) -> Result<([(header::HeaderName, &'static str); 1], &'static str), StatusCode> {
    let catalog = crate::i18n::catalog(&language).ok_or(StatusCode::NOT_FOUND)?;
    Ok((
        [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
        catalog,
    ))
}

pub(crate) async fn language_settings_js() -> ([(header::HeaderName, &'static str); 1], &'static str)
{
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../web/js/language-settings.js"),
    )
}
