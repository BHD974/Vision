//! Bounded independent Unraid capacity observations.
use super::remote::{bounded_json, SettingsFile};
use crate::{error, safe_client_with_policy, ApiError, Shared};
use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const QUERY: &str = "query { array { capacity { kilobytes { total free } } } }";
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;
/// Storage identity shared with isolated Recovery.
pub(crate) const SETTINGS: SettingsFile = SettingsFile {
    filename: "sentinel-unraid.enc",
    purpose: b"sentinel-unraid-settings",
};

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Connection {
    url: String,
    api_key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredConsent {
    pub(super) consent: bool,
}

/// Explicit one-shot consent and transient connection details.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Consent {
    url: String,
    api_key: String,
    consent: bool,
}

fn number(value: &Value) -> Option<u64> {
    let text = value.as_str()?;
    if text.is_empty()
        || text.len() > 16
        || !text.bytes().all(|b| b.is_ascii_digit())
        || (text.len() > 1 && text.starts_with('0'))
    {
        return None;
    }
    text.parse::<u64>()
        .ok()
        .filter(|value| *value <= MAX_SAFE_INTEGER)
}

fn project(body: &Value) -> Option<Value> {
    if !body["errors"].is_null() {
        return None;
    }
    let capacity = &body["data"]["array"]["capacity"]["kilobytes"];
    let total = number(&capacity["total"])?;
    let free = number(&capacity["free"])?;
    if total == 0 || free > total {
        return None;
    }
    Some(json!({
        "state":"measured",
        "observedAt":crate::now(),
        "data":{"array":{"capacity":{"kilobytes":{
            "total":total.to_string(),"free":free.to_string()
        }}}}
    }))
}

fn admit(c: &Shared) -> Result<tokio::sync::OwnedSemaphorePermit, ApiError> {
    c.unraid_save_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| {
            error(
                StatusCode::CONFLICT,
                "Lecture ou enregistrement Unraid déjà en cours",
            )
        })
}

/// Performs a fixed read-only GraphQL query without storing or returning the API key.
pub(crate) async fn capacity(
    State(config): State<Shared>,
    Json(input): Json<Consent>,
) -> Result<Json<Value>, ApiError> {
    if !input.consent {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Accord de lecture Unraid requis",
        ));
    }
    let _permit = admit(&config)?;
    measure(
        &config,
        &Connection {
            url: input.url,
            api_key: input.api_key,
        },
    )
    .await
}

async fn measure(config: &Shared, input: &Connection) -> Result<Json<Value>, ApiError> {
    let invalid = || error(StatusCode::BAD_REQUEST, "Connexion Unraid requise");
    if input.url.len() > 2048
        || input.api_key.is_empty()
        || input.api_key.len() > 1024
        || input
            .api_key
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(invalid());
    }
    let mut key = reqwest::header::HeaderValue::from_str(&input.api_key).map_err(|_| invalid())?;
    key.set_sensitive(true);
    let url = input.url.trim();
    let client = safe_client_with_policy(url, config.network_policy).await?;
    let response = client
        .post(format!("{}/graphql", url.trim_end_matches('/')))
        .header("x-api-key", key)
        .json(&json!({"query":QUERY}))
        .send()
        .await;
    let Ok(response) = response else {
        return Ok(Json(json!({"state":"unavailable"})));
    };
    match response.status() {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            return Ok(Json(json!({"state":"denied"})));
        }
        StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => {
            return Ok(Json(json!({"state":"unsupported"})));
        }
        status if !status.is_success() => {
            return Ok(Json(json!({"state":"unavailable"})));
        }
        _ => {}
    }
    let body: Value = match bounded_json(response, "Réponse Unraid invalide").await {
        Ok(body) => body,
        Err(_) => return Ok(Json(json!({"state":"unknown"}))),
    };
    Ok(Json(
        project(&body).unwrap_or_else(|| json!({"state":"unknown"})),
    ))
}

/// Returns only non-secret saved connection metadata.
pub(crate) async fn status(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let saved = SETTINGS.load::<Connection>(&c).await?;
    Ok(Json(json!({
        "configured":saved.is_some(),"url":saved.as_ref().map(|s| &s.url),
        "readOnly":true,"connectionVerified":false
    })))
}

/// Tests the supplied credentials using the existing fixed capacity query.
pub(crate) async fn test(
    State(c): State<Shared>,
    Json(input): Json<Connection>,
) -> Result<Json<Value>, ApiError> {
    let _permit = admit(&c)?;
    measure(&c, &input).await
}

/// Saves credentials only after a measured, redacted response.
pub(crate) async fn save(
    State(c): State<Shared>,
    Json(mut input): Json<Connection>,
) -> Result<Json<Value>, ApiError> {
    let permit = admit(&c)?;
    tokio::spawn(async move {
        // Keep admission until an accepted settings write has settled.
        let _permit = permit;
        input.url = input.url.trim().to_owned();
        let mut report = measure(&c, &input).await?.0;
        let verified = report["state"] == "measured";
        if verified {
            SETTINGS.save(&c, &input).await?;
        }
        report["saved"] = json!(verified);
        Ok(Json(report))
    })
    .await
    .map_err(|_| error(StatusCode::BAD_GATEWAY, "Enregistrement Unraid interrompu"))?
}

/// Reads the stored independent connection after explicit administrator consent.
pub(crate) async fn configured_capacity(
    State(c): State<Shared>,
    Json(input): Json<StoredConsent>,
) -> Result<Json<Value>, ApiError> {
    if !input.consent {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Accord de lecture Unraid requis",
        ));
    }
    read_stored(&c, None).await
}

/// Reads only the connection bound to the explicit monitoring plan.
pub(crate) async fn scheduled_capacity(
    c: Shared,
    revision: u64,
    binding: String,
) -> Result<Json<Value>, ApiError> {
    read_stored(&c, Some((revision, &binding))).await
}

async fn read_stored(c: &Shared, expected: Option<(u64, &str)>) -> Result<Json<Value>, ApiError> {
    let _permit = admit(c)?;
    let Some(settings) = SETTINGS.load::<Connection>(c).await? else {
        return Ok(Json(json!({"state":"notConfigured"})));
    };
    if let Some((revision, expected)) = expected {
        if !super::nas_monitor::admitted(c, &SETTINGS, revision, expected).await? {
            return Ok(Json(json!({"state":"changed"})));
        }
    }
    let report = measure(c, &settings).await?;
    if SETTINGS.load::<Connection>(c).await?.as_ref() != Some(&settings) {
        return Ok(Json(json!({"state":"changed"})));
    }
    Ok(report)
}
