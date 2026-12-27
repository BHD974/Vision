use super::super::*;
use hmac::{Hmac, Mac};
use subtle::ConstantTimeEq;

pub(crate) fn authorized(headers: &HeaderMap, config: &Config) -> bool {
    match &config.access_token {
        Some(token) if !token.is_empty() => headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(|v| constant_time_eq(v.as_bytes(), token.as_bytes()))
            .unwrap_or(false),
        _ => false,
    }
}
pub(crate) fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    bool::from(a.ct_eq(b))
}
pub(crate) type ApiError = (StatusCode, Json<Value>);
pub(crate) fn error(code: StatusCode, msg: &'static str) -> ApiError {
    (code, Json(json!({"error":msg})))
}
pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub(crate) fn sign(secret: &str, payload: &str) -> Option<String> {
    let key = crate::security::crypto::derive_subkey(secret, b"session")?;
    let mut mac = <Hmac<Sha256> as hmac::KeyInit>::new_from_slice(&key).ok()?;
    mac.update(payload.as_bytes());
    Some(
        mac.finalize()
            .into_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    )
}
pub(crate) fn unique_session_cookie(headers: &HeaderMap) -> Option<&str> {
    let mut session = None;
    for header in headers.get_all(header::COOKIE) {
        let header = header.to_str().ok()?;
        for cookie in header.split(';').map(str::trim) {
            if let Some(value) = cookie.strip_prefix("arr_session=") {
                if session.replace(value).is_some() {
                    return None;
                }
            }
        }
    }
    session
}

pub(crate) fn session_ok(headers: &HeaderMap, c: &Config, admin: &Admin) -> bool {
    let Some(secret) = c.access_token.as_deref() else {
        return false;
    };
    let Some(cookie) = unique_session_cookie(headers) else {
        return false;
    };
    if cookie.len() > 128 {
        return false;
    }
    let parts: Vec<&str> = cookie.split('.').collect();
    if parts.len() != 3 || parts[2].len() != 64 {
        return false;
    }
    let (Ok(version), Ok(exp)) = (parts[0].parse::<u64>(), parts[1].parse::<u64>()) else {
        return false;
    };
    let current = now();
    if version != admin.session_version
        || exp <= current
        || exp > current.saturating_add(31 * 86400)
    {
        return false;
    }
    let payload = format!("{version}.{exp}");
    sign(secret, &payload)
        .is_some_and(|expected| constant_time_eq(parts[2].as_bytes(), expected.as_bytes()))
}
pub(crate) async fn require_auth(headers: &HeaderMap, c: &Config) -> Result<(), ApiError> {
    let admin = c.admin.read().await;
    if let Some(a) = admin.as_ref() {
        if session_ok(headers, c, a) {
            Ok(())
        } else {
            Err(error(
                StatusCode::UNAUTHORIZED,
                "Connexion administrateur requise",
            ))
        }
    } else if authorized(headers, c) {
        Ok(())
    } else {
        Err(error(StatusCode::UNAUTHORIZED, "Accès non autorisé"))
    }
}
pub(crate) fn request_origin(headers: &HeaderMap) -> Option<url::Url> {
    let value = headers
        .get(header::ORIGIN)
        .or_else(|| headers.get(header::REFERER))?
        .to_str()
        .ok()?;
    let parsed = url::Url::parse(value).ok()?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.username() != ""
        || parsed.password().is_some()
    {
        return None;
    }
    if headers.contains_key(header::ORIGIN)
        && (parsed.path() != "/" || parsed.query().is_some() || parsed.fragment().is_some())
    {
        return None;
    }
    Some(parsed)
}
pub(crate) fn origin_ok(headers: &HeaderMap) -> bool {
    let mut hosts = headers.get_all(header::HOST).iter();
    let Some(host) = hosts.next().and_then(|value| value.to_str().ok()) else {
        return false;
    };
    if hosts.next().is_some()
        || host.contains(',')
        || host.contains(char::is_whitespace)
        || host
            .bytes()
            .any(|byte| matches!(byte, b'@' | b'/' | b'?' | b'#' | b'\\'))
    {
        return false;
    }
    let Some(origin) = request_origin(headers) else {
        return false;
    };
    let scheme = origin.scheme();
    let Ok(authority) = url::Url::parse(&format!("{scheme}://{host}/")) else {
        return false;
    };
    authority.host_str() == origin.host_str()
        && authority.port_or_known_default() == origin.port_or_known_default()
}
pub(crate) fn secure_request(headers: &HeaderMap) -> bool {
    // Never trust client-supplied X-Forwarded-Proto.
    request_origin(headers).is_some_and(|origin| origin.scheme() == "https") && origin_ok(headers)
}

pub(crate) fn cookie_header(
    c: &Config,
    version: u64,
    remember: bool,
    secure: bool,
) -> Result<String, ApiError> {
    let exp = now() + if remember { 30 * 86400 } else { 12 * 3600 };
    let payload = format!("{version}.{exp}");
    let sig = c
        .access_token
        .as_deref()
        .filter(|token| !token.is_empty())
        .and_then(|token| sign(token, &payload))
        .ok_or_else(|| error(StatusCode::INTERNAL_SERVER_ERROR, "Session indisponible"))?;
    Ok(format!(
        "arr_session={payload}.{sig}; Path=/; HttpOnly; SameSite=Strict; Max-Age={}; {}",
        exp.saturating_sub(now()),
        if secure { "Secure" } else { "" }
    ))
}

#[cfg(test)]
#[path = "session_cookie_tests.rs"]
mod session_cookie_tests;

#[cfg(test)]
#[path = "session_origin_tests.rs"]
mod session_origin_tests;
