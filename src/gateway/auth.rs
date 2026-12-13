use super::*;
use axum::{
    extract::Request,
    http::header,
    middleware::Next,
    response::{IntoResponse, Response},
};

#[derive(Clone)]
pub(super) struct GrantedScopes(pub(super) Vec<String>);

#[derive(Clone)]
pub(super) struct GrantedOrigin(pub(super) String);

fn required_scope(path: &str, method: &axum::http::Method) -> Option<&'static str> {
    match (path, method.as_str()) {
        ("/api/gateway/v1/status" | "/api/gateway/v1/capabilities", "GET") => Some("status"),
        ("/api/gateway/v1/integrations", "GET") => Some("integrations"),
        ("/api/gateway/v1/quven-mcp", "GET") => Some("mcp"),
        ("/api/gateway/v1/libraries", "GET") => Some("libraries"),
        ("/api/gateway/v1/intelligence", "GET") => Some("intelligence"),
        ("/api/gateway/v1/context", "GET") => Some("context"),
        ("/api/gateway/v1/activity", "GET") => Some("activity"),
        ("/api/gateway/v1/downloads", "GET") => Some("downloads"),
        ("/api/gateway/v1/trends", "GET") => Some("trends"),
        ("/api/gateway/v1/playback", "GET") => Some("playback"),
        ("/api/gateway/v1/storage", "GET") => Some("storage"),
        ("/api/gateway/v1/tdarr", "GET") => Some("tdarr"),
        ("/api/gateway/v1/requests", "GET") => Some("requests"),
        ("/api/gateway/v1/objectives", "GET") => Some("objectives"),
        ("/api/gateway/v1/actions/preview", "POST") => Some("preview"),
        ("/api/gateway/v1/actions/propose", "POST") => Some("propose"),
        ("/api/gateway/v1/mcp", "POST") => Some("mcp"),
        _ => None,
    }
}

fn authorized_scopes<'a>(
    settings: &'a GatewaySettings,
    id: &str,
    scope: &str,
    token_hash: &str,
) -> Option<&'a [String]> {
    if !settings.enabled {
        return None;
    }
    settings
        .keys
        .iter()
        .find(|key| {
            key.id == id
                && !key.revoked
                && crate::security::session::constant_time_eq(
                    key.token_sha256.as_bytes(),
                    token_hash.as_bytes(),
                )
                && key.scopes.iter().any(|allowed| allowed == scope)
        })
        .map(|key| key.scopes.as_slice())
}

#[cfg(test)]
fn key_still_authorized(settings: &GatewaySettings, id: &str, scope: &str) -> bool {
    authorized_scopes(settings, id, scope, &digest_token("test-only-token")).is_some()
}

/// Rejects sessions and the administrator token: only independent Gateway keys are accepted.
pub(super) async fn authorize(
    State(c): State<Shared>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let mut response = authorize_inner(c, request, next).await.into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    Ok(response)
}

async fn authorize_inner(
    c: Shared,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let scope = required_scope(request.uri().path(), request.method())
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Route Gateway inconnue"))?;
    let token = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|value| {
            value.len() == 68
                && value.starts_with("agw_")
                && value[4..].bytes().all(|byte| byte.is_ascii_hexdigit())
        })
        .ok_or_else(|| error(StatusCode::UNAUTHORIZED, "Clé Gateway requise"))?;
    let hash = digest_token(token);
    let settings = c.gateway.settings.read().await;
    if !settings.enabled {
        return Err(error(StatusCode::NOT_FOUND, "Gateway désactivée"));
    }
    let key = settings
        .keys
        .iter()
        .find(|key| {
            !key.revoked
                && crate::security::session::constant_time_eq(
                    key.token_sha256.as_bytes(),
                    hash.as_bytes(),
                )
        })
        .ok_or_else(|| error(StatusCode::UNAUTHORIZED, "Clé Gateway invalide"))?;
    if !key.scopes.iter().any(|allowed| allowed == scope) {
        return Err(error(
            StatusCode::FORBIDDEN,
            "Permission Gateway insuffisante",
        ));
    }
    let id = key.id.clone();
    drop(settings);

    let now = crate::security::session::now();
    {
        let mut rate = c.gateway.rate.lock().await;
        rate.retain(|_, (start, _)| now.saturating_sub(*start) < 60);
        let counter = rate.entry(id.clone()).or_insert((now, 0));
        if now.saturating_sub(counter.0) >= 60 {
            *counter = (now, 0);
        }
        if counter.1 >= 60 {
            return Err(error(
                StatusCode::TOO_MANY_REQUESTS,
                "Limite Gateway atteinte",
            ));
        }
        counter.1 += 1;
    }
    let _permit = c.gateway.in_flight.try_acquire().map_err(|_| {
        error(
            StatusCode::TOO_MANY_REQUESTS,
            "Gateway occupée, réessayer ultérieurement",
        )
    })?;
    // Recheck after rate limiting and permit acquisition: revocation may race those awaits.
    let settings = c.gateway.settings.read().await;
    let current_scopes = authorized_scopes(&settings, &id, scope, &hash)
        .ok_or_else(|| error(StatusCode::UNAUTHORIZED, "Clé Gateway révoquée"))?;
    request
        .extensions_mut()
        .insert(GrantedScopes(current_scopes.to_vec()));
    request.extensions_mut().insert(GrantedOrigin(id.clone()));
    {
        let mut activity = c.gateway.activity.lock().await;
        activity.push(AccessEvent {
            key_id: id,
            scope: scope.to_owned(),
            at: now,
        });
        if activity.len() > 50 {
            let excess = activity.len() - 50;
            activity.drain(..excess);
        }
    }
    // The final authorization check is complete; do not hold the settings
    // read lock across an external Gateway request or its downstream awaits.
    drop(settings);
    Ok(next.run(request).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn final_authorization_uses_current_tool_scopes() {
        let mut settings = GatewaySettings {
            enabled: true,
            mcp_enabled: true,
            keys: vec![GatewayKey {
                id: "key-1".into(),
                label: "Test".into(),
                token_sha256: digest_token("test-only-token"),
                scopes: vec!["mcp".into(), "propose".into()],
                created_at: 1,
                revoked: false,
            }],
        };
        let initial =
            authorized_scopes(&settings, "key-1", "mcp", &digest_token("test-only-token"))
                .unwrap()
                .to_vec();
        settings.keys[0].scopes.retain(|scope| scope != "propose");
        let current =
            authorized_scopes(&settings, "key-1", "mcp", &digest_token("test-only-token")).unwrap();
        assert!(initial.iter().any(|scope| scope == "propose"));
        assert!(!current.iter().any(|scope| scope == "propose"));
    }

    #[test]
    fn scopes_are_bounded_and_methods_do_not_expose_execution() {
        assert_eq!(
            required_scope("/api/gateway/v1/context", &axum::http::Method::GET),
            Some("context")
        );
        assert_eq!(
            required_scope("/api/gateway/v1/context", &axum::http::Method::POST),
            None
        );
        assert_eq!(
            required_scope("/api/gateway/v1/libraries", &axum::http::Method::GET),
            Some("libraries")
        );
        assert_eq!(
            required_scope("/api/gateway/v1/libraries", &axum::http::Method::POST),
            None
        );
        assert_eq!(
            required_scope("/api/gateway/v1/actions/preview", &axum::http::Method::POST),
            Some("preview")
        );
        assert_eq!(
            required_scope("/api/gateway/v1/actions/execute", &axum::http::Method::POST),
            None
        );
    }
}

#[cfg(test)]
#[path = "auth_revocation_tests.rs"]
mod revocation_tests;
