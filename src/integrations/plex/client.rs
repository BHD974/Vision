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
    let client = safe_client_with_policy(&s.url, policy).await?;
    read_page(&client, s, path).await
}

/// A single validated endpoint and connection pool for one bounded scan pass.
pub(super) struct Reader<'a> {
    client: reqwest::Client,
    settings: &'a RadarrSettings,
}

impl<'a> Reader<'a> {
    pub(super) async fn new(settings: &'a RadarrSettings, policy: NetworkPolicy) -> Option<Self> {
        if !valid_settings(settings, policy) {
            return None;
        }
        let client = safe_client_with_policy(&settings.url, policy).await.ok()?;
        Some(Self { client, settings })
    }

    pub(super) async fn page(&self, path: &str) -> Result<Value, ApiError> {
        read_page(&self.client, self.settings, path).await
    }

    /// Rejects owner proof when the server accepts anonymous or invalid credentials.
    pub(super) async fn owner_token_verified(&self) -> bool {
        let url = format!("{}/myplex/account", self.settings.url.trim_end_matches('/'));
        let invalid = "vision-invalid-owner-proof";
        if self.settings.api_key == invalid {
            return false;
        }
        let rejected = |result: Result<reqwest::Response, reqwest::Error>| {
            result.is_ok_and(|response| {
                matches!(
                    response.status(),
                    StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
                )
            })
        };
        if !rejected(self.client.get(&url).send().await)
            || !rejected(
                self.client
                    .get(&url)
                    .header("X-Plex-Token", invalid)
                    .send()
                    .await,
            )
        {
            return false;
        }
        let Ok(identity) = self.page("/identity").await else {
            return false;
        };
        if identity["MediaContainer"]["claimed"] != true
            || !identity["MediaContainer"]["machineIdentifier"]
                .as_str()
                .is_some_and(|id| !id.is_empty() && id.len() <= 256)
        {
            return false;
        }
        self.page("/myplex/account").await.is_ok_and(|data| {
            data["MyPlex"]["signInState"] == "ok"
                && data["MyPlex"]["username"]
                    .as_str()
                    .is_some_and(|name| !name.is_empty() && name.len() <= 512)
        })
    }
}

async fn read_page(
    client: &reqwest::Client,
    s: &RadarrSettings,
    path: &str,
) -> Result<Value, ApiError> {
    let mut token = header::HeaderValue::from_str(&s.api_key)
        .map_err(|_| error(StatusCode::BAD_REQUEST, "Token Plex invalide"))?;
    token.set_sensitive(true);
    let mut response = client
        .get(format!("{}{}", s.url.trim_end_matches('/'), path))
        .header("X-Plex-Token", token)
        .header(header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Plex inaccessible"))?;
    if response.status() == StatusCode::TOO_MANY_REQUESTS {
        let delay = response
            .headers()
            .get(header::RETRY_AFTER)
            .map(|v| v.to_str().ok().and_then(|s| s.parse::<u64>().ok()));
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            Json(
                json!({"error":"Limite Plex atteinte","retryAfter":delay.flatten(),
                "manualRetry":delay == Some(None)}),
            ),
        ));
    }
    if matches!(
        response.status(),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
    ) {
        return Err(error(StatusCode::FORBIDDEN, "Accès Plex refusé"));
    }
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
