//! Persistent credential-bound preparation and explicitly delegated confirmation.
use super::{
    auth::{GrantedCredential, GrantedOrigin},
    operation::Operation,
    *,
};
use crate::storage::json_file::JsonFile;
use aes_gcm::aead::{rand_core::RngCore, OsRng};

#[path = "operation_provider.rs"]
mod provider;
pub(super) use provider::seerr_input;
use provider::Evidence;
#[path = "operation_confirm_film.rs"]
mod film;
#[path = "operation_grab_status.rs"]
pub(super) mod grab;
pub(super) use film::installation_binding;

const LIFETIME: u64 = 300;
const MAX_RECORDS: usize = 256;
const MAX_PER_ORIGIN: usize = 16;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Status {
        confirmation_id: String,
    },
    Prepare {
        intent: Operation,
    },
    Discard {
        confirmation_id: String,
        intent: Operation,
    },
    Confirm {
        confirmation_id: String,
        intent: Operation,
        assistant_attests_user_confirmation: bool,
    },
}

pub(super) struct Consent {
    pub(super) id: String,
    pub(super) intent: Operation,
    pub(super) created: u64,
    pub(super) expires: u64,
    pub(super) binding: Vec<u8>,
    pub(super) view: Value,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: String,
    origin: String,
    intent: Operation,
    #[serde(default)]
    provider_evidence: Option<Evidence>,
    #[serde(default)]
    installation_binding: Option<Vec<u8>>,
    created_at: u64,
    expires_at: u64,
    mac: Vec<u8>,
}
fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn unavailable() -> ApiError {
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Stockage des confirmations indisponible",
    )
}
fn denied() -> ApiError {
    error(StatusCode::FORBIDDEN, "Confirmation non autorisée")
}
fn invalid_confirmation() -> ApiError {
    error(
        StatusCode::CONFLICT,
        "Confirmation absente, expirée ou modifiée",
    )
}

impl Record {
    fn signed_bytes(&self) -> Result<Vec<u8>, ApiError> {
        serde_json::to_vec(&(
            &self.id,
            &self.origin,
            &self.intent,
            &self.provider_evidence,
            &self.installation_binding,
            self.created_at,
            self.expires_at,
        ))
        .map_err(|_| unavailable())
    }

    fn valid(&self) -> bool {
        valid_id(&self.id)
            && !self.origin.is_empty()
            && self.intent.valid()
            && (self.intent.delegation_scope().is_some()
                || matches!(self.intent, Operation::ContainerControl { .. }))
            && self.created_at.checked_add(LIFETIME) == Some(self.expires_at)
            && self.mac.len() == 32
    }

    fn matches(
        &self,
        origin: &GrantedOrigin,
        credential: &GrantedCredential,
        intent: &Operation,
        now: u64,
    ) -> bool {
        self.valid()
            && self.origin == origin.0
            && &self.intent == intent
            && now >= self.created_at
            && now < self.expires_at
            && self
                .signed_bytes()
                .ok()
                .and_then(|bytes| credential.confirmation_mac(&bytes))
                .is_some_and(|mac| crate::security::session::constant_time_eq(&self.mac, &mac))
    }
}
fn validate_records(records: &[Record]) -> Result<(), ApiError> {
    let mut ids = std::collections::HashSet::new();
    if records.len() > MAX_RECORDS + grab::MAX_HISTORY
        || records
            .iter()
            .any(|record| !record.valid() || !ids.insert(&record.id))
    {
        return Err(unavailable());
    }
    Ok(())
}

async fn change_with_evidence(
    gateway: &GatewayState,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    request: Request,
    provider_evidence: Option<Evidence>,
    installation_binding: Option<Vec<u8>>,
) -> Result<Value, ApiError> {
    let intent = match &request {
        Request::Prepare { intent } | Request::Discard { intent, .. } => intent,
        Request::Confirm { .. } | Request::Status { .. } => return Err(denied()),
    };
    let scope = intent
        .delegation_scope()
        .filter(|_| intent.valid())
        .ok_or_else(denied)?;
    let _guard = gateway.confirmation_lock.lock().await;
    let settings = gateway.settings.read().await;
    provider::check_persist_scope(&settings, origin, credential, &request, scope)?;
    let file = grab::file(gateway);
    let mut records = file.load_or_default().await.map_err(|_| unavailable())?;
    validate_records(&records)?;
    let now = crate::security::session::now();
    records.retain(|record| grab::retain(record, now));
    let response = match request {
        Request::Prepare { intent } => {
            if grab::at_capacity(&records, origin) {
                return Err(error(
                    StatusCode::TOO_MANY_REQUESTS,
                    "Trop de confirmations en attente",
                ));
            }
            let mut random = [0u8; 16];
            OsRng
                .try_fill_bytes(&mut random)
                .map_err(|_| unavailable())?;
            let id = format!("{:032x}", u128::from_be_bytes(random));
            if records.iter().any(|record| record.id == id) {
                return Err(unavailable());
            }
            let mut record = Record {
                id,
                origin: origin.0.clone(),
                intent,
                provider_evidence,
                installation_binding,
                created_at: now,
                expires_at: now.checked_add(LIFETIME).ok_or_else(unavailable)?,
                mac: Vec::new(),
            };
            record.mac = credential
                .confirmation_mac(&record.signed_bytes()?)
                .ok_or_else(unavailable)?;
            let mut response = json!({
                "status": "prepared", "confirmation_id": record.id, "intent": record.intent,
                "expires_at": record.expires_at, "provider_validated": record.provider_evidence.is_some(),
                "provider_evidence": record.provider_evidence.as_ref().map(Evidence::public_view),
                "execution_available": record.installation_binding.is_some() && record.provider_evidence.is_some(),
                "human_approval_verified": false
            });
            provider::warn(&record.intent, &mut response);
            records.push(record);
            response
        }
        Request::Discard {
            confirmation_id,
            intent,
        } => {
            let index = records
                .iter()
                .position(|record| {
                    !grab::consumed(record)
                        && record.id == confirmation_id
                        && record.matches(origin, credential, &intent, now)
                })
                .ok_or_else(invalid_confirmation)?;
            records.remove(index);
            json!({"status":"discarded","execution_available":false})
        }
        Request::Confirm { .. } | Request::Status { .. } => return Err(denied()),
    };
    file.save(&records).await.map_err(|_| unavailable())?;
    drop(settings);
    Ok(response)
}

/// Shared MCP/REST entry point; assistant-supplied identity and approval are not trusted.
pub(super) async fn handle(
    c: &Shared,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    args: Value,
) -> Result<Value, ApiError> {
    let request = serde_json::from_value(args).map_err(|_| {
        error(
            StatusCode::BAD_REQUEST,
            "Paramètres de confirmation invalides",
        )
    })?;
    provider::reject_retired(&request)?;
    if let Request::Status { confirmation_id } = &request {
        if !valid_id(confirmation_id) {
            return Err(invalid_confirmation());
        }
        return grab::status(c, origin, credential, confirmation_id).await;
    }
    if let Request::Confirm {
        confirmation_id,
        intent,
        assistant_attests_user_confirmation,
    } = &request
    {
        if !*assistant_attests_user_confirmation {
            return Err(denied());
        }
        return film::confirm(
            c,
            origin,
            credential,
            confirmation_id.clone(),
            intent.clone(),
        )
        .await;
    }
    let started = std::time::Instant::now();
    let mut binding = None;
    let evidence = if let Request::Prepare { intent } = &request {
        let scope = intent
            .delegation_scope()
            .filter(|_| intent.valid())
            .ok_or_else(denied)?;
        let settings = c.gateway.settings.read().await;
        if !settings.mcp_enabled
            || !credential.still_authorized(&settings, origin, "mcp")
            || !credential.still_authorized(&settings, origin, scope)
        {
            return Err(denied());
        }
        drop(settings);
        binding = Some(film::installation_binding(c, credential, intent).await?);
        let evidence = provider::validate(c, origin, credential, intent).await?;
        if let Some(expected) = &binding {
            if &film::installation_binding(c, credential, intent).await? != expected {
                return Err(invalid_confirmation());
            }
        }
        Some(evidence)
    } else {
        None
    };
    let save = change_with_evidence(&c.gateway, origin, credential, request, evidence, binding);
    let result = save.await?;
    grab::prepared(&result, started.elapsed());
    Ok(result)
}

fn variant(kind: &str, fields: &[(&str, Value)]) -> Value {
    let mut properties = serde_json::Map::new();
    properties.insert("operation".into(), json!({"const":kind}));
    let mut required = vec!["operation"];
    for (name, value) in fields {
        properties.insert((*name).into(), value.clone());
        required.push(name);
    }
    json!({"type":"object","additionalProperties":false,"required":required,"properties":properties})
}

/// Describes the owner-approved delegated operation categories.
pub(super) fn schema() -> Value {
    let id = json!({"type":"integer","minimum":1});
    let destination = json!({"type":"integer","minimum":0});
    let folder = json!({"type":"string","minLength":1,"maxLength":2048,"description":"Use rootFolderRef from vision_seerr_options; legacy explicit paths remain supported."});
    let boolean = json!({"type":"boolean"});
    let seasons = |minimum| {
        json!({"type":"array","minItems":1,"maxItems":100,
        "uniqueItems":true,"items":{"type":"integer","minimum":minimum,"maximum":4294967295u64}})
    };
    let variants = [
        variant(
            "release_grab",
            &[
                ("selection", provider::grab_schema()),
                ("accept_profile_score", boolean.clone()),
            ],
        ),
        variant(
            "film_add",
            &[
                ("tmdb_id", id.clone()),
                ("root_folder_id", id.clone()),
                ("quality_profile_id", id.clone()),
                ("monitored", boolean.clone()),
            ],
        ),
        variant(
            "series_add",
            &[
                ("tvdb_id", id.clone()),
                ("root_folder_id", id.clone()),
                ("quality_profile_id", id.clone()),
                ("series_type", json!({"enum":["standard","anime","daily"]})),
                ("seasons", seasons(0)),
            ],
        ),
        variant(
            "artist_add",
            &[
                ("musicbrainz_id", json!({"type":"string","format":"uuid"})),
                ("root_folder_id", id.clone()),
                ("quality_profile_id", id.clone()),
                ("metadata_profile_id", id.clone()),
            ],
        ),
        variant(
            "movie_request",
            &[
                ("tmdb_id", id.clone()),
                ("account_id", id.clone()),
                ("destination_id", destination.clone()),
                ("root_folder", folder.clone()),
                ("is_4k", boolean.clone()),
            ],
        ),
        variant(
            "series_request",
            &[
                ("tmdb_id", id.clone()),
                ("account_id", id),
                ("destination_id", destination),
                ("root_folder", folder),
                ("is_4k", boolean),
                ("seasons", seasons(1)),
            ],
        ),
    ];
    json!({"type":"object","additionalProperties":false,"required":["action"],
        "properties":{"action":{"enum":["prepare","discard","confirm","status"]},"assistant_attests_user_confirmation":{"type":"boolean"},
            "intent":{"oneOf":variants},"confirmation_id":{"type":"string","pattern":"^[0-9a-f]{32}$"}},
        "oneOf":[{"properties":{"action":{"const":"prepare"}},"required":["intent"],"not":{"anyOf":[{"required":["confirmation_id"]},{"required":["assistant_attests_user_confirmation"]}]}},
            {"properties":{"action":{"const":"discard"}},"required":["confirmation_id","intent"],"not":{"required":["assistant_attests_user_confirmation"]}},
            {"properties":{"action":{"const":"confirm"},
                "assistant_attests_user_confirmation":{"const":true}},
                "required":["confirmation_id","intent","assistant_attests_user_confirmation"]},
            {"properties":{"action":{"const":"status"}},"required":["confirmation_id"],
                "not":{"anyOf":[{"required":["intent"]},{"required":["assistant_attests_user_confirmation"]}]}}]})
}

#[cfg(test)]
#[path = "operation_confirmation_tests.rs"]
mod tests;
