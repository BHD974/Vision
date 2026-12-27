use super::*;
use axum::{
    extract::Request,
    http::header,
    middleware::Next,
    response::{IntoResponse, Response},
};

const RATE_WINDOW_SECONDS: u64 = 60;
const RATE_LIMIT: u32 = 60;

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
        ("/api/gateway/v1/mcp" | "/api/gateway/v1/tools/call", "POST") => Some("mcp"),
        ("/api/gateway/v1/tools" | "/api/gateway/v1/mcp", "GET") => Some("mcp"),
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

/// Credential proof retained only inside the authenticated request.
#[derive(Clone)]
pub(super) struct GrantedCredential {
    token_hash: String,
}

impl GrantedCredential {
    /// Authenticates a persisted challenge without storing the credential in it.
    pub(super) fn confirmation_mac(&self, bytes: &[u8]) -> Option<Vec<u8>> {
        use hmac::{Hmac, Mac};
        let mut mac =
            <Hmac<Sha256> as hmac::KeyInit>::new_from_slice(self.token_hash.as_bytes()).ok()?;
        mac.update(b"vision-operation-confirmation-v1\0");
        mac.update(bytes);
        Some(mac.finalize().into_bytes().to_vec())
    }

    #[cfg(test)]
    pub(super) fn for_test(token: &str) -> Self {
        Self {
            token_hash: digest_token(token),
        }
    }

    /// Recheck the current credential and scope before reserving an operation.
    pub(super) fn still_authorized(
        &self,
        settings: &GatewaySettings,
        origin: &GrantedOrigin,
        scope: &str,
    ) -> bool {
        authorized_scopes(settings, &origin.0, scope, &self.token_hash).is_some()
    }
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

fn throttled(retry_after: Option<u64>) -> Response {
    let (message, code) = if retry_after.is_some() {
        ("Limite Gateway atteinte", "gatewayRateLimited")
    } else {
        ("Gateway occupée, réessayer ultérieurement", "gatewayBusy")
    };
    let body = json!({"error":message,"code":code,"source":"gateway","retryAfter":retry_after});
    let mut response = (StatusCode::TOO_MANY_REQUESTS, Json(body)).into_response();
    if let Some(value) =
        retry_after.and_then(|seconds| axum::http::HeaderValue::try_from(seconds.to_string()).ok())
    {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    response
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
        rate.retain(|_, (start, _)| now.saturating_sub(*start) < RATE_WINDOW_SECONDS);
        let counter = rate.entry(id.clone()).or_insert((now, 0));
        if now.saturating_sub(counter.0) >= RATE_WINDOW_SECONDS {
            *counter = (now, 0);
        }
        if counter.1 >= RATE_LIMIT {
            let remaining = RATE_WINDOW_SECONDS - now.saturating_sub(counter.0);
            return Ok(throttled(Some(remaining)));
        }
        counter.1 += 1;
    }
    let _permit = match c.gateway.in_flight.try_acquire() {
        Ok(permit) => permit,
        Err(_) => return Ok(throttled(None)),
    };
    // Recheck after rate limiting and permit acquisition: revocation may race those awaits.
    let settings = c.gateway.settings.read().await;
    authorized_scopes(&settings, &id, scope, &hash)
        .ok_or_else(|| error(StatusCode::UNAUTHORIZED, "Clé Gateway révoquée"))?;
    if request.uri().path() == "/api/gateway/v1/mcp" {
        if !settings.mcp_enabled {
            return Err(error(StatusCode::NOT_FOUND, "MCP désactivé"));
        }
        let headers = request.headers();
        if headers.contains_key(header::ORIGIN) || headers.contains_key(header::REFERER) {
            return Err(error(StatusCode::FORBIDDEN, "Origine MCP interdite"));
        }
    }
    request.extensions_mut().insert(GrantedOrigin(id.clone()));
    let credential = GrantedCredential { token_hash: hash };
    let id_for_recheck = id.clone();
    c.gateway
        .record_access(AccessEvent {
            key_id: id,
            scope: scope.to_owned(),
            at: now,
        })
        .await?;
    // The final authorization check is complete; do not hold the settings
    // read lock across an external Gateway request or its downstream awaits.
    drop(settings);
    let settings = c.gateway.settings.read().await;
    if request.uri().path() == "/api/gateway/v1/mcp" && !settings.mcp_enabled {
        return Err(error(StatusCode::NOT_FOUND, "MCP désactivé"));
    }
    if !credential.still_authorized(&settings, &GrantedOrigin(id_for_recheck.clone()), scope) {
        return Err(error(StatusCode::UNAUTHORIZED, "Clé Gateway révoquée"));
    }
    let current_scopes =
        authorized_scopes(&settings, &id_for_recheck, scope, &credential.token_hash)
            .ok_or_else(|| error(StatusCode::UNAUTHORIZED, "Clé Gateway révoquée"))?;
    request
        .extensions_mut()
        .insert(GrantedScopes(current_scopes.to_vec()));
    request.extensions_mut().insert(credential);
    drop(settings);
    Ok(next.run(request).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotated_credentials_and_other_assistants_are_isolated() {
        let mut settings = GatewaySettings {
            enabled: true,
            mcp_enabled: true,
            keys: vec![
                GatewayKey {
                    id: "assistant-a".into(),
                    label: "Assistant A".into(),
                    token_sha256: digest_token("old-a"),
                    scopes: vec!["mcp".into(), "status".into()],
                    created_at: 1,
                    revoked: false,
                },
                GatewayKey {
                    id: "assistant-b".into(),
                    label: "Assistant B".into(),
                    token_sha256: digest_token("token-b"),
                    scopes: vec!["mcp".into(), "libraries".into()],
                    created_at: 1,
                    revoked: false,
                },
            ],
        };
        settings.keys[0].token_sha256 = digest_token("new-a");
        assert!(
            authorized_scopes(&settings, "assistant-a", "mcp", &digest_token("old-a")).is_none()
        );
        assert!(
            authorized_scopes(&settings, "assistant-a", "mcp", &digest_token("new-a")).is_some()
        );
        assert!(
            authorized_scopes(&settings, "assistant-b", "mcp", &digest_token("token-b")).is_some()
        );
        assert!(authorized_scopes(
            &settings,
            "assistant-a",
            "libraries",
            &digest_token("new-a")
        )
        .is_none());
    }

    #[test]
    fn delegated_credential_rechecks_rotation_revocation_and_scope() {
        let mut settings = GatewaySettings {
            enabled: true,
            mcp_enabled: true,
            keys: vec![GatewayKey {
                id: "key-1".into(),
                label: "Test".into(),
                token_sha256: digest_token("test-only-token"),
                scopes: vec!["mcp".into(), "execute_radarr_add".into()],
                created_at: 1,
                revoked: false,
            }],
        };
        let proof = GrantedCredential {
            token_hash: digest_token("test-only-token"),
        };
        let origin = GrantedOrigin("key-1".into());
        let scope = "execute_radarr_add";
        assert!(proof.still_authorized(&settings, &origin, scope));
        assert!(!proof.still_authorized(&settings, &origin, "execute_sonarr_add"));
        settings.keys[0].scopes.retain(|value| value != scope);
        assert!(!proof.still_authorized(&settings, &origin, scope));
        settings.keys[0].scopes.push(scope.into());
        settings.keys[0].revoked = true;
        assert!(!proof.still_authorized(&settings, &origin, scope));
        settings.keys[0].revoked = false;
        settings.keys[0].token_sha256 = digest_token("rotated");
        assert!(!proof.still_authorized(&settings, &origin, scope));
    }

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
    fn rest_tools_require_gateway_scope_and_exact_methods() {
        use axum::http::Method;
        assert_eq!(
            required_scope("/api/gateway/v1/tools", &Method::GET),
            Some("mcp")
        );
        assert_eq!(
            required_scope("/api/gateway/v1/tools/call", &Method::POST),
            Some("mcp")
        );
        assert_eq!(
            required_scope("/api/gateway/v1/tools/call", &Method::GET),
            None
        );
        assert_eq!(required_scope("/api/gateway/v1/tools", &Method::POST), None);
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

#[cfg(test)]
#[path = "auth_rate_tests.rs"]
mod rate_tests;
