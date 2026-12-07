use super::*;
use crate::security::login_attempts::{record_failure, requester_ip, reset_failures, throttle};
use axum::extract::ConnectInfo;

pub(crate) async fn persist_admin(c: &Config, admin: &Admin) -> Result<(), ApiError> {
    crate::storage::json_file::JsonFile::new(c.admin_file.clone())
        .save(admin)
        .await
        .map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Enregistrement impossible",
            )
        })
}
pub(crate) async fn account_status(State(c): State<Shared>, headers: HeaderMap) -> Json<Value> {
    let admin = c.admin.read().await;
    Json(
        json!({"configured":admin.is_some(),"authenticated":admin.as_ref().is_some_and(|a|session_ok(&headers,&c,a)),"username":admin.as_ref().and_then(|a|if session_ok(&headers,&c,a){Some(a.username.as_str())}else{None})}),
    )
}
pub(crate) async fn register(
    State(c): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(input): Json<Register>,
) -> Result<(HeaderMap, Json<Value>), ApiError> {
    let ip = requester_ip(peer, &headers, c.trusted_proxy);
    throttle(&c, ip).await?;
    let mut guard = c.admin.write().await;
    if guard.is_some() || c.admin_file.exists() {
        return Err(error(
            StatusCode::CONFLICT,
            "Compte administrateur déjà créé",
        ));
    }
    if input.username.len() < 3
        || input.username.len() > 32
        || !input
            .username
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        || input.password.len() < 12
        || input.password.len() > 256
    {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Identifiant ou mot de passe invalide",
        ));
    }
    if !constant_time_eq(
        input.setup_key.as_bytes(),
        c.access_token.as_deref().unwrap_or("").as_bytes(),
    ) {
        record_failure(&c, ip).await;
        return Err(error(
            StatusCode::UNAUTHORIZED,
            "Clé de configuration invalide",
        ));
    }
    reset_failures(&c, ip).await;
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(input.password.as_bytes(), &salt)
        .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "Hachage impossible"))?
        .to_string();
    let admin = Admin {
        username: input.username,
        password_hash: hash,
        session_version: 1,
    };
    persist_admin(&c, &admin).await?;
    let mut h = HeaderMap::new();
    let raw_cookie = cookie_header(&c, 1, true, secure_request(&headers))?;
    let cookie = axum::http::HeaderValue::from_str(&raw_cookie).map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Cookie de session invalide",
        )
    })?;
    h.insert(header::SET_COOKIE, cookie);
    *guard = Some(admin);
    Ok((h, Json(json!({"created":true}))))
}
pub(crate) async fn login(
    State(c): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(input): Json<Login>,
) -> Result<(HeaderMap, Json<Value>), ApiError> {
    let ip = requester_ip(peer, &headers, c.trusted_proxy);
    throttle(&c, ip).await?;
    let guard = c.admin.read().await;
    let admin = guard
        .as_ref()
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Compte non créé"))?;
    let username_matches = constant_time_eq(admin.username.as_bytes(), input.username.as_bytes());
    let password_matches = PasswordHash::new(&admin.password_hash)
        .ok()
        .is_some_and(|hash| {
            Argon2::default()
                .verify_password(input.password.as_bytes(), &hash)
                .is_ok()
        });
    let valid = username_matches && password_matches;
    if !valid {
        record_failure(&c, ip).await;
        return Err(error(StatusCode::UNAUTHORIZED, "Identifiants invalides"));
    }
    reset_failures(&c, ip).await;
    let mut h = HeaderMap::new();
    let raw_cookie = cookie_header(
        &c,
        admin.session_version,
        input.remember,
        secure_request(&headers),
    )?;
    let cookie = axum::http::HeaderValue::from_str(&raw_cookie).map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Cookie de session invalide",
        )
    })?;
    h.insert(header::SET_COOKIE, cookie);
    Ok((h, Json(json!({"authenticated":true}))))
}
pub(crate) async fn logout(State(c): State<Shared>) -> Result<(HeaderMap, Json<Value>), ApiError> {
    let mut admin = c.admin.write().await;
    if let Some(a) = admin.as_mut() {
        let mut updated = a.clone();
        updated.session_version += 1;
        persist_admin(&c, &updated).await?;
        *a = updated;
    }
    let mut h = HeaderMap::new();
    h.insert(
        header::SET_COOKIE,
        axum::http::HeaderValue::from_static(
            "arr_session=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0",
        ),
    );
    Ok((h, Json(json!({"logged_out":true}))))
}
pub(crate) async fn change_password(
    State(c): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(input): Json<ChangePassword>,
) -> Result<Json<Value>, ApiError> {
    if input.new_password.len() < 12 || input.new_password.len() > 256 {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Nouveau mot de passe invalide",
        ));
    }
    let ip = requester_ip(peer, &headers, c.trusted_proxy);
    throttle(&c, ip).await?;
    let mut guard = c.admin.write().await;
    let admin = guard
        .as_ref()
        .ok_or_else(|| error(StatusCode::UNAUTHORIZED, "Compte non configuré"))?;
    if !session_ok(&headers, &c, admin) {
        return Err(error(
            StatusCode::UNAUTHORIZED,
            "Connexion administrateur requise",
        ));
    }
    let hash = PasswordHash::new(&admin.password_hash)
        .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "Compte invalide"))?;
    if Argon2::default()
        .verify_password(input.current_password.as_bytes(), &hash)
        .is_err()
    {
        record_failure(&c, ip).await;
        return Err(error(
            StatusCode::UNAUTHORIZED,
            "Mot de passe actuel incorrect",
        ));
    }
    let salt = SaltString::generate(&mut OsRng);
    let new_hash = Argon2::default()
        .hash_password(input.new_password.as_bytes(), &salt)
        .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "Hachage impossible"))?
        .to_string();
    let mut updated = admin.clone();
    updated.password_hash = new_hash;
    updated.session_version = updated
        .session_version
        .checked_add(1)
        .ok_or_else(|| error(StatusCode::INTERNAL_SERVER_ERROR, "Session invalide"))?;
    persist_admin(&c, &updated).await?;
    *guard = Some(updated);
    reset_failures(&c, ip).await;
    Ok(Json(json!({"changed":true,"reauthenticate":true})))
}
pub(crate) async fn reset_password(
    State(c): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(input): Json<ResetPassword>,
) -> Result<Json<Value>, ApiError> {
    let ip = requester_ip(peer, &headers, c.trusted_proxy);
    throttle(&c, ip).await?;
    if !constant_time_eq(
        input.setup_key.as_bytes(),
        c.access_token.as_deref().unwrap_or("").as_bytes(),
    ) {
        record_failure(&c, ip).await;
        return Err(error(
            StatusCode::UNAUTHORIZED,
            "Clé de récupération invalide",
        ));
    }
    if input.new_password.len() < 12 || input.new_password.len() > 256 {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Nouveau mot de passe invalide",
        ));
    }
    let mut guard = c.admin.write().await;
    let admin = guard
        .as_ref()
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Compte non créé"))?;
    let salt = SaltString::generate(&mut OsRng);
    let new_hash = Argon2::default()
        .hash_password(input.new_password.as_bytes(), &salt)
        .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "Hachage impossible"))?
        .to_string();
    let mut updated = admin.clone();
    updated.password_hash = new_hash;
    updated.session_version = updated
        .session_version
        .checked_add(1)
        .ok_or_else(|| error(StatusCode::INTERNAL_SERVER_ERROR, "Session invalide"))?;
    persist_admin(&c, &updated).await?;
    *guard = Some(updated);
    reset_failures(&c, ip).await;
    Ok(Json(json!({"reset":true,"reauthenticate":true})))
}
