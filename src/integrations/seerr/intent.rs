use super::*;

#[path = "intent_availability.rs"]
mod availability;
use availability::verify_availability;
use availability::verify_availability_with_requests;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RequestIntent {
    media_type: String,
    media_id: u64,
    is4k: bool,
    #[serde(default)]
    server_id: Option<u64>,
    #[serde(default)]
    root_folder: Option<String>,
    #[serde(default)]
    confirmation: Option<Confirmation>,
    #[serde(default, deserialize_with = "selected_seasons")]
    seasons: Option<Vec<u64>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Confirmation {
    account_id: u64,
    accepted: bool,
}

fn selected_seasons<'de, D>(deserializer: D) -> Result<Option<Vec<u64>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    const LIMIT: usize = 100;
    let mut seasons = Vec::<u64>::deserialize(deserializer)?;
    let count = seasons.len();
    seasons.sort_unstable();
    seasons.dedup();
    if count == 0 || count > LIMIT || count != seasons.len() || seasons.contains(&0) {
        return Err(serde::de::Error::custom("Sélection de saisons invalide"));
    }
    Ok(Some(seasons))
}

impl RequestIntent {
    pub(crate) fn matches_target(
        &self,
        media_type: &str,
        media_id: u64,
        seasons: Option<&[u64]>,
    ) -> bool {
        self.media_type == media_type
            && self.media_id == media_id
            && (media_type == "tv") == seasons.is_some()
            && self.seasons.as_deref() == seasons
            && !self.is4k
            && self.server_id.is_some()
            && self
                .root_folder
                .as_ref()
                .is_some_and(|folder| !folder.is_empty())
    }
}

fn verify_confirmation(intent: &RequestIntent, account_id: u64) -> Result<(), ApiError> {
    if let Some(confirmation) = &intent.confirmation {
        if !confirmation.accepted || confirmation.account_id != account_id {
            return Err(error(
                StatusCode::CONFLICT,
                "Confirmation ou compte Seerr incohérent",
            ));
        }
    }
    Ok(())
}

fn validate(intent: &RequestIntent) -> Result<(), ApiError> {
    if intent.media_type != "tv" && intent.seasons.is_some() {
        return Err(error(StatusCode::BAD_REQUEST, "Série requise"));
    }
    if intent.media_id == 0 || !matches!(intent.media_type.as_str(), "movie" | "tv") {
        return Err(error(StatusCode::BAD_REQUEST, "Demande Seerr invalide"));
    }
    Ok(())
}

fn complete_request_body(intent: &RequestIntent, account_id: u64) -> Value {
    let mut body = json!({
        "mediaType": intent.media_type,
        "mediaId": intent.media_id,
        "is4k": intent.is4k,
        "userId": account_id
    });
    if intent.media_type == "tv" {
        body["seasons"] = match &intent.seasons {
            Some(numbers) => json!(numbers),
            None => json!("all"),
        };
    }
    if let Some(server_id) = intent.server_id {
        body["serverId"] = json!(server_id);
    }
    if let Some(root_folder) = &intent.root_folder {
        body["rootFolder"] = json!(root_folder);
    }
    body
}

fn seasons_match(intent: &RequestIntent, media: &Value, exact: bool) -> bool {
    let Some(numbers) = &intent.seasons else {
        return true;
    };
    let Some(rows) = media["seasons"].as_array() else {
        return false;
    };
    (!exact || rows.len() == numbers.len())
        && numbers.iter().all(|number| {
            rows.iter()
                .filter(|row| row["seasonNumber"].as_u64() == Some(*number))
                .count()
                == 1
        })
}

fn receipt_matches(intent: &RequestIntent, created: &Value) -> bool {
    let kind = created.get("type");
    let format = created.get("is4k");
    let server = created.get("serverId");
    let exact = intent.seasons.is_some();
    (!exact || (kind.is_some() && format.is_some()))
        && kind.is_none_or(|v| v.as_str() == Some(intent.media_type.as_str()))
        && format.is_none_or(|v| v.as_bool() == Some(intent.is4k))
        && server.is_none_or(|v| v.as_u64().is_some() && v.as_u64() == intent.server_id)
        && seasons_match(intent, created, true)
}

fn verify_identity(intent: &RequestIntent, media: &Value) -> Result<(), ApiError> {
    if !seasons_match(intent, media, false) {
        return Err(error(StatusCode::CONFLICT, "Saisons Seerr non vérifiées"));
    }
    if media.get("id").and_then(Value::as_u64) != Some(intent.media_id) {
        return Err(error(StatusCode::BAD_GATEWAY, "Identité Seerr incohérente"));
    }
    Ok(())
}

const MEDIA_READ_ERRORS: ReadErrors = ReadErrors {
    transport: "Seerr : lecture du média inaccessible",
    status: "Seerr : lecture du média refusée",
    json: "Seerr : réponse du média invalide",
};

const ACCOUNT_READ_ERRORS: ReadErrors = ReadErrors {
    transport: "Seerr : identification du compte inaccessible",
    status: "Seerr : identification du compte refusée",
    json: "Seerr : réponse du compte invalide",
};

pub(crate) fn require_confirmation(intent: &RequestIntent) -> Result<(), ApiError> {
    if intent
        .confirmation
        .as_ref()
        .is_none_or(|confirmation| !confirmation.accepted || confirmation.account_id == 0)
    {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Confirmation explicite requise pour Seerr",
        ));
    }
    Ok(())
}

fn refusal(code: u16) -> ApiError {
    let (status, message) = match code {
        400 | 422 => (StatusCode::BAD_REQUEST, "Paramètres refusés par Seerr"),
        401 | 403 => (StatusCode::FORBIDDEN, "Compte non autorisé par Seerr"),
        409 => (StatusCode::CONFLICT, "Conflit de demande Seerr"),
        429 => (StatusCode::TOO_MANY_REQUESTS, "Limite Seerr atteinte"),
        _ => (StatusCode::BAD_GATEWAY, "Résultat Seerr incertain"),
    };
    error(status, message)
}

/// Creates one explicitly confirmed media request, without automatic retries.
pub(crate) async fn create_request(
    State(config): State<Shared>,
    Json(intent): Json<RequestIntent>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let (status, value, _) = create_inner(&config, intent, None, std::future::ready(Ok(0))).await?;
    Ok((status, value))
}

/// Signed selection for an assistant-attested request, not a human-session decision.
pub(crate) struct DelegatedSelection {
    pub(crate) settings: RadarrSettings,
    pub(crate) title: String,
    pub(crate) account_id: u64,
}

/// Reuses the existing serialized request checks and reserves immediately before POST.
pub(crate) async fn create_inner(
    config: &Shared,
    intent: RequestIntent,
    delegated: Option<DelegatedSelection>,
    reserve: impl std::future::Future<Output = Result<u64, ApiError>>,
) -> Result<(StatusCode, Json<Value>, u64), ApiError> {
    validate(&intent)?;
    if delegated.is_none() {
        require_confirmation(&intent)?;
    }

    // Serialize submissions and re-read upstream availability after acquiring the lock.
    let _request_guard = config.seerr_request_lock.lock().await;
    let settings = config
        .seerr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Seerr non configuré"))?;
    let client = ArrClient::new(&settings, config.network_policy).await?;
    let account: Value = client
        .get_json("/api/v1/auth/me", ACCOUNT_READ_ERRORS)
        .await?;
    let account_id = account
        .get("id")
        .and_then(Value::as_u64)
        .filter(|id| *id > 0)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Compte Seerr non identifié"))?;
    verify_confirmation(&intent, account_id)?;

    let path = format!("/api/v1/{}/{}", intent.media_type, intent.media_id);
    let media: Value = client.get_json(&path, MEDIA_READ_ERRORS).await?;
    verify_identity(&intent, &media)?;
    verify_availability_with_requests(&client, &intent, &media).await?;

    destinations::verify(
        &client,
        &intent.media_type,
        intent.is4k,
        intent.server_id,
        intent.root_folder.as_deref(),
    )
    .await?;
    let body = complete_request_body(&intent, account_id);
    if delegated.as_ref().is_some_and(|expected| {
        let field = if intent.media_type == "movie" {
            "title"
        } else {
            "name"
        };
        expected.settings.url != settings.url
            || expected.settings.api_key != settings.api_key
            || expected.account_id != account_id
            || media[field].as_str() != Some(expected.title.as_str())
    }) {
        return Err(error(StatusCode::CONFLICT, "Sélection Seerr modifiée"));
    }
    let attempted_at = reserve.await?;
    // Delegated reservations already pin the configuration at the journal boundary.
    let current = if delegated.is_none() {
        let current = config.seerr.read().await;
        if current
            .as_ref()
            .is_none_or(|value| value.url != settings.url || value.api_key != settings.api_key)
        {
            return Err(error(StatusCode::CONFLICT, "Configuration Seerr modifiée"));
        }
        Some(current)
    } else {
        None
    };
    let response = client
        .post("/api/v1/request")
        .json(&body)
        .send()
        .await
        .map_err(|_| {
            error(
                StatusCode::BAD_GATEWAY,
                "Envoi Seerr incertain : vérifiez les demandes avant de réessayer",
            )
        })?;
    drop(current);
    if response.status().as_u16() != 201 {
        return Err(refusal(response.status().as_u16()));
    }
    let created: Value = ArrClient::parse_json_response(response, ERRORS)
        .await
        .map_err(|_| {
            error(
                StatusCode::BAD_GATEWAY,
                "Demande possiblement créée : vérifiez Seerr avant de réessayer",
            )
        })?;
    let request_id = created
        .get("id")
        .and_then(Value::as_u64)
        .filter(|id| *id > 0);
    let requested_by = created
        .get("requestedBy")
        .and_then(|user| user.get("id"))
        .and_then(Value::as_u64);
    let requested_media = created
        .get("media")
        .and_then(|media| media.get("tmdbId"))
        .and_then(Value::as_u64);
    if !receipt_matches(&intent, &created)
        || request_id.is_none()
        || requested_by != Some(account_id)
        || requested_media != Some(intent.media_id)
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Attribution Seerr incertaine : vérifiez la demande avant de réessayer",
        ));
    }
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "submitted": true,
            "requestId": request_id,
            "mediaType": intent.media_type,
            "mediaId": intent.media_id,
            "is4k": intent.is4k,
            "accountId": account_id
        })),
        attempted_at,
    ))
}

/// Validates request identity against Seerr without submitting a request.
pub(crate) async fn validate_intent(
    State(config): State<Shared>,
    Json(intent): Json<RequestIntent>,
) -> Result<Json<Value>, ApiError> {
    validate(&intent)?;
    let settings = config
        .seerr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Seerr non configuré"))?;
    let client = ArrClient::new(&settings, config.network_policy).await?;
    let path = format!("/api/v1/{}/{}", intent.media_type, intent.media_id);
    let media: Value = client.get_json(&path, MEDIA_READ_ERRORS).await?;
    verify_identity(&intent, &media)?;
    verify_availability_with_requests(&client, &intent, &media).await?;
    let account: Value = client
        .get_json("/api/v1/auth/me", ACCOUNT_READ_ERRORS)
        .await?;
    let account_id = account
        .get("id")
        .and_then(Value::as_u64)
        .filter(|id| *id > 0)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Compte Seerr non identifié"))?;
    verify_confirmation(&intent, account_id)?;
    destinations::verify(
        &client,
        &intent.media_type,
        intent.is4k,
        intent.server_id,
        intent.root_folder.as_deref(),
    )
    .await?;
    let body = complete_request_body(&intent, account_id);
    Ok(Json(json!({
        "requestPreview": body,
        "verifiedTitle": media.get(if intent.media_type == "movie" { "title" } else { "name" }).and_then(Value::as_str),
        "seasonOptions": project_seasons(&media),
        "confirmationRequired": true,
        "accountId": account_id,
        "accountDisplayName": account.get("displayName").and_then(Value::as_str),
        "downstreamActionsPossible": true,
        "valid": true,
        "availabilityVerified": true,
        "mediaType": intent.media_type,
        "mediaId": intent.media_id,
        "is4k": intent.is4k,
        "completeSeries": intent.media_type == "tv" && intent.seasons.is_none()
    })))
}

#[path = "intent_options.rs"]
mod options;
pub(crate) use options::read_media_options;

#[path = "intent_diagnostics.rs"]
mod diagnostics;
pub(crate) use diagnostics::diagnostic_guards;

#[cfg(test)]
#[path = "creation_tests.rs"]
mod creation_tests;

#[cfg(test)]
#[path = "intent_tests.rs"]
mod tests;
