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
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Confirmation {
    account_id: u64,
    accepted: bool,
}

impl RequestIntent {
    pub(crate) fn matches_target(&self, media_type: &str, media_id: u64) -> bool {
        self.media_type == media_type
            && self.media_id == media_id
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
        body["seasons"] = json!("all");
    }
    if let Some(server_id) = intent.server_id {
        body["serverId"] = json!(server_id);
    }
    if let Some(root_folder) = &intent.root_folder {
        body["rootFolder"] = json!(root_folder);
    }
    body
}

fn verify_identity(intent: &RequestIntent, media: &Value) -> Result<(), ApiError> {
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

/// Creates one explicitly confirmed full-media request, without automatic retries.
pub(crate) async fn create_request(
    State(config): State<Shared>,
    Json(intent): Json<RequestIntent>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    validate(&intent)?;
    require_confirmation(&intent)?;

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
    if response.status().as_u16() != 201 {
        let status = match response.status().as_u16() {
            409 => StatusCode::CONFLICT,
            401 | 403 => StatusCode::FORBIDDEN,
            429 => StatusCode::TOO_MANY_REQUESTS,
            _ => StatusCode::BAD_GATEWAY,
        };
        return Err(error(
            status,
            "Seerr a refusé la demande : vérifiez son état avant de réessayer",
        ));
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
    if request_id.is_none()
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
        "confirmationRequired": true,
        "accountId": account_id,
        "accountDisplayName": account.get("displayName").and_then(Value::as_str),
        "downstreamActionsPossible": true,
        "valid": true,
        "availabilityVerified": true,
        "mediaType": intent.media_type,
        "mediaId": intent.media_id,
        "is4k": intent.is4k,
        "completeSeries": intent.media_type == "tv"
    })))
}

/// Exercise production guards with disposable fixtures, without network calls.
pub(crate) fn diagnostic_guards() -> [bool; 3] {
    let mut intent = RequestIntent {
        media_type: "tv".into(),
        media_id: 42,
        is4k: false,
        server_id: None,
        root_folder: None,
        confirmation: None,
    };
    let full = complete_request_body(&intent, 7)["seasons"] == "all";
    let missing = require_confirmation(&intent).is_err();
    intent.confirmation = Some(Confirmation {
        account_id: 7,
        accepted: true,
    });
    let confirmation = missing
        && require_confirmation(&intent).is_ok()
        && verify_confirmation(&intent, 8).is_err();
    let unknown = verify_availability(&intent, &json!({})).is_err()
        && verify_availability(&intent, &json!({"mediaInfo":{"status":5,"requests":[]}})).is_err()
        && verify_availability(&intent, &json!({"mediaInfo":{"status":1}})).is_err();
    [full, confirmation, unknown]
}

#[cfg(test)]
#[path = "creation_tests.rs"]
mod creation_tests;

#[cfg(test)]
#[path = "intent_tests.rs"]
mod tests;
