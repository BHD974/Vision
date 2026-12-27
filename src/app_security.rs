use super::*;

pub(super) async fn security_headers(request: Request, next: Next) -> Response {
    const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; img-src 'self' https://image.tmdb.org https://artworks.thetvdb.com https://assets.fanart.tv https://cdn-images.dzcdn.net; object-src 'none'; frame-ancestors 'none'; base-uri 'none'";
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        "content-security-policy",
        axum::http::HeaderValue::from_static(CONTENT_SECURITY_POLICY),
    );
    response.headers_mut().insert(
        "x-content-type-options",
        axum::http::HeaderValue::from_static("nosniff"),
    );
    response.headers_mut().insert(
        "referrer-policy",
        axum::http::HeaderValue::from_static("no-referrer"),
    );
    response
}

pub(super) async fn check_origin(request: Request, next: Next) -> Result<Response, ApiError> {
    if !matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    ) && !origin_ok(request.headers())
    {
        return Err(error(StatusCode::FORBIDDEN, "Origine interdite"));
    }
    Ok(next.run(request).await)
}

pub(super) async fn check_session(
    State(config): State<Shared>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    require_auth(request.headers(), &config).await?;
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    Ok(response)
}

/// Requires a real administrator session even during initial setup.
pub(super) async fn check_registered_session(
    State(config): State<Shared>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let valid = config.admin.read().await.as_ref().is_some_and(|admin| {
        crate::security::session::session_ok(request.headers(), &config, admin)
    });
    if !valid {
        return Err(error(
            StatusCode::UNAUTHORIZED,
            "Connexion administrateur requise",
        ));
    }
    Ok(next.run(request).await)
}
