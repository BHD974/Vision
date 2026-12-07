use super::*;

pub(super) fn valid_settings(s: &RadarrSettings, policy: NetworkPolicy) -> bool {
    s.url.len() <= 2048
        && policy.valid_url(&s.url)
        && !s.api_key.is_empty()
        && s.api_key.len() <= 512
        && s.api_key.bytes().all(|b| b.is_ascii_graphic())
}

pub(super) async fn read(
    s: &RadarrSettings,
    path: &str,
    policy: NetworkPolicy,
) -> Result<Value, ApiError> {
    if !valid_settings(s, policy) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Adresse ou token Plex invalide",
        ));
    }
    let mut token = header::HeaderValue::from_str(&s.api_key)
        .map_err(|_| error(StatusCode::BAD_REQUEST, "Token Plex invalide"))?;
    token.set_sensitive(true);
    let mut response = safe_client_with_policy(&s.url, policy)
        .await?
        .get(format!("{}{}", s.url.trim_end_matches('/'), path))
        .header("X-Plex-Token", token)
        .header(header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Plex inaccessible"))?;
    if !response.status().is_success() {
        return Err(error(StatusCode::BAD_GATEWAY, "Connexion Plex refusée"));
    }
    if response
        .content_length()
        .is_some_and(|len| len > 1024 * 1024)
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Réponse Plex trop volumineuse",
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Réponse Plex interrompue"))?
    {
        if bytes.len().saturating_add(chunk.len()) > 1024 * 1024 {
            return Err(error(
                StatusCode::BAD_GATEWAY,
                "Réponse Plex trop volumineuse",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    let data: Value = serde_json::from_slice(&bytes)
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Réponse Plex invalide"))?;
    Ok(data)
}

pub(super) async fn probe(s: &RadarrSettings, policy: NetworkPolicy) -> Result<Value, ApiError> {
    let data = read(s, "/", policy).await?;
    let server = data
        .get("MediaContainer")
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Serveur Plex non identifié"))?;
    let id = server
        .get("machineIdentifier")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty() && v.len() <= 256)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Identifiant Plex absent"))?;
    Ok(
        json!({"connected":true,"service":"plex","machineIdentifier":id,
        "name":server.get("friendlyName").and_then(Value::as_str),
        "version":server.get("version").and_then(Value::as_str)}),
    )
}
