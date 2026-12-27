//! Closed public-topic admission: no caller-supplied prompt, context or classification.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Topic {
    Av1Compatibility,
    MediaMetadata,
}

impl Topic {
    pub(super) const ALL: [Self; 2] = [Self::Av1Compatibility, Self::MediaMetadata];
}

// Only these server-owned static prompts may cross an inference boundary.
// Even a private endpoint is not proof of local-only execution.
#[derive(Clone, Copy)]
pub(super) enum Task {
    Probe,
    Advisory(Topic),
}

impl Task {
    pub(super) fn prompt(self) -> &'static str {
        match self {
            Self::Probe => "Reply with exactly VISION_READY and nothing else.",
            Self::Advisory(Topic::Av1Compatibility) => {
                "Give a concise general explanation of AV1 playback compatibility, hardware decoding and fallback considerations. Do not assume any user's equipment or recommend executing commands. Answer as plain text."
            }
            Self::Advisory(Topic::MediaMetadata) => {
                "Explain how public movie metadata such as release year, original title and edition can help distinguish remakes and alternate cuts. State the limitations. Answer as plain text."
            }
        }
    }

    pub(super) fn max_tokens(self) -> u64 {
        match self {
            Self::Probe => MAX_TOKENS,
            Self::Advisory(_) => 512,
        }
    }

    pub(super) fn evidence(
        self,
        adapter: &str,
        model: &str,
        message: &Value,
        tokens: u64,
    ) -> Result<Value, ApiError> {
        let content = message["content"]
            .as_str()
            .map(str::trim)
            .ok_or_else(unavailable)?;
        let mut result = json!({
            "adapter":adapter,"model":model,"reportedOutputTokens":tokens,
            "source":"configuredEndpoint","modelIdentityVerified":false,
            "toolsAllowed":false,"privateContextSent":false
        });
        match self {
            Self::Probe if content == MARKER => {
                result["syntheticProbeVerified"] = json!(true);
            }
            Self::Advisory(topic)
                if !content.is_empty()
                    && content.len() <= 4096
                    && !content
                        .chars()
                        .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t')) =>
            {
                result["topic"] = json!(topic);
                result["advice"] = json!(content);
                result["verifiedFacts"] = json!(false);
                result["advisoryOnly"] = json!(true);
                result["executionAllowed"] = json!(false);
                result["inputPolicy"] = json!("publicCatalogOnly");
            }
            _ => return Err(unavailable()),
        }
        Ok(result)
    }
}

/// No arbitrary user text, private identifiers, context fields or override flags.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    confirm: bool,
    revision: String,
    request_id: String,
    topic: Topic,
    model_id: Option<String>,
    model_ids: Option<Vec<String>>,
}

impl Request {
    fn targets(&self, registry: &Registry) -> Result<Vec<(String, LocalModel)>, ApiError> {
        if let Some(ids) = &self.model_ids {
            if self.model_id.is_some() || ids.len() != 2 || ids[0] == ids[1] {
                return Err(error(StatusCode::BAD_REQUEST, "Sélection modèles invalide"));
            }
            return ids
                .iter()
                .map(|id| {
                    registry
                        .select_advisory(self.topic, Some(id))
                        .ok_or_else(unavailable)
                })
                .collect();
        }
        registry
            .select_advisory(self.topic, self.model_id.as_deref())
            .map(|target| vec![target])
            .ok_or_else(unavailable)
    }
}

enum Authority<'a> {
    Administrator(&'a HeaderMap),
    Gateway(&'a auth::GrantedOrigin, &'a auth::GrantedCredential),
}

impl Authority<'_> {
    fn request_fingerprint(&self, request_id: &str) -> Result<String, ApiError> {
        if !admission::valid_request_id(request_id) {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "Identifiant de conseil invalide",
            ));
        }
        let fingerprint = match self {
            Self::Administrator(_) => {
                digest_token(&format!("public-advisory-admin-v1:{request_id}"))
            }
            Self::Gateway(origin, credential) => {
                let binding = format!("public-advisory-v1\0{}\0{request_id}", origin.0);
                let mac = credential
                    .confirmation_mac(binding.as_bytes())
                    .ok_or_else(unavailable)?;
                crate::security::crypto::lower_hex(&mac)
            }
        };
        Ok(fingerprint)
    }

    async fn check(&self, c: &Shared) -> Result<(), ApiError> {
        match self {
            Self::Administrator(headers) => require_session(c, headers).await,
            Self::Gateway(origin, credential) => {
                let settings = c.gateway.settings.read().await;
                if !settings.mcp_enabled
                    || !credential.still_authorized(&settings, origin, "mcp")
                    || !credential.still_authorized(&settings, origin, "public_advisory")
                {
                    return Err(error(StatusCode::FORBIDDEN, "Conseil IA interdit"));
                }
                Ok(())
            }
        }
    }
}

/// Only a closed topic and explicit attestation; no caller-selected destination.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct DelegatedRequest {
    request_id: String,
    topic: Topic,
    assistant_attests_user_confirmation: bool,
    #[serde(default)]
    compare: bool,
}

pub(in crate::gateway) fn delegated_schema() -> Value {
    json!({"type":"object","additionalProperties":false,
        "required":["requestId","topic","assistantAttestsUserConfirmation"],
        "properties":{"requestId":{"type":"string","pattern":"^[a-f0-9]{32}$",
            "description":"Unique random 32 lowercase hexadecimal characters per consent; never change on retry."},
            "topic":{"type":"string","enum":Topic::ALL},
            "assistantAttestsUserConfirmation":{"type":"boolean","const":true},
            "compare":{"type":"boolean","default":false,"description":"Explicitly request two independent eligible public advisers; no fallback."}}})
}

pub(in crate::gateway) async fn delegate(
    c: &Shared,
    origin: &auth::GrantedOrigin,
    credential: &auth::GrantedCredential,
    args: Value,
) -> Result<Value, ApiError> {
    let input: DelegatedRequest = serde_json::from_value(args)
        .map_err(|_| error(StatusCode::BAD_REQUEST, "Arguments de conseil invalides"))?;
    let request = Request {
        confirm: input.assistant_attests_user_confirmation,
        revision: String::new(),
        request_id: input.request_id,
        topic: input.topic,
        model_id: None,
        model_ids: None,
    };
    let mut result = execute(
        c,
        Authority::Gateway(origin, credential),
        request,
        input.compare,
    )
    .await?;
    if let Some(results) = result.get_mut("results").and_then(Value::as_array_mut) {
        for (index, reply) in results.iter_mut().enumerate() {
            redact_delegated(reply);
            reply["adviserNumber"] = json!(index + 1);
        }
    } else {
        redact_delegated(&mut result);
    }
    result["confirmationSource"] = json!("assistantAttestation");
    result["humanConfirmationVerified"] = json!(false);
    Ok(result)
}

fn redact_delegated(result: &mut Value) {
    if let Some(fields) = result.as_object_mut() {
        fields.remove("model");
        fields.remove("modelId");
    }
}

/// Explicit administrator request; one or two eligible models, no automatic fallback.
pub(crate) async fn run(
    State(c): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<Request>,
) -> Result<Json<Value>, ApiError> {
    execute(&c, Authority::Administrator(&headers), input, false)
        .await
        .map(Json)
}

async fn execute(
    c: &Shared,
    authority: Authority<'_>,
    input: Request,
    delegated_comparison: bool,
) -> Result<Value, ApiError> {
    if !input.confirm {
        return Err(error(StatusCode::BAD_REQUEST, "Confirmation requise"));
    }
    let agents = &c.gateway.agents;
    let _permit = agents
        .slot
        .try_acquire()
        .map_err(|_| error(StatusCode::CONFLICT, "Inférence en cours"))?;
    authority.check(c).await?;
    let delegated = matches!(&authority, Authority::Gateway(..));
    let token = c.access_token.as_deref().ok_or_else(unavailable)?;
    let targets = {
        let registry = agents.registry.read().await;
        if delegated {
            registry
                .delegated_targets(input.topic, delegated_comparison)
                .ok_or_else(unavailable)?
        } else {
            registry.require_revision(token, &input.revision)?;
            input.targets(&registry)?
        }
    };
    let fingerprint = authority.request_fingerprint(&input.request_id)?;
    admission::reserve(
        &agents.file.with_file_name("agent-admission.enc"),
        token,
        &fingerprint,
        crate::security::session::now(),
    )
    .await?;
    let comparison = targets.len() == 2;
    let mut results = Vec::with_capacity(targets.len());
    for (id, model) in targets {
        authority.check(c).await?;
        let reply = agents
            .call(&model, c.network_policy, Task::Advisory(input.topic))
            .await;
        authority.check(c).await?;
        let mut result = match reply {
            Ok(result) => result,
            Err(failure) if !comparison => return Err(failure),
            Err(failure) => json!({
                "adapter":model.adapter(),"model":model.model,
                "availability":"unavailable","privateContextSent":false,
                "toolsAllowed":false,"executionAllowed":false,
                "diagnostic":cooldown::public_diagnostic(&failure)
            }),
        };
        result["modelId"] = json!(id);
        result["selectionReason"] = json!(if delegated {
            "administratorOrderedDelegatedTopic"
        } else if comparison || input.model_id.is_some() {
            "explicitEligibleModel"
        } else {
            "firstConfiguredEligibleModel"
        });
        result["fallbackAllowed"] = json!(false);
        result["duplicateProtectionSeconds"] = json!(admission::WINDOW_SECONDS);
        result["contextProvenance"] = json!({
            "source":"visionPublicCatalog","topic":input.topic,
            "callerDataIncluded":false,"providerRepliesIncluded":false
        });
        results.push(result);
    }
    if !comparison {
        return results.pop().ok_or_else(unavailable);
    }
    Ok(compare(input.topic, results))
}

fn compare(topic: Topic, results: Vec<Value>) -> Value {
    let completed = results
        .iter()
        .filter(|result| result["advice"].is_string())
        .count();
    let agreement = if completed != 2 {
        "insufficientEvidence"
    } else if results[0]["advice"] == results[1]["advice"] {
        "identicalText"
    } else {
        "differentText"
    };
    json!({
        "mode":"publicAdvisoryComparison","topic":topic,"execution":"sequential",
        "requested":2,"completed":completed,"textAgreement":agreement,
        "semanticAgreementVerified":false,"verifiedFacts":false,"results":results,
        "advisoryOnly":true,"executionAllowed":false,"toolsAllowed":false,
        "privateContextSent":false,"inputPolicy":"publicCatalogOnly",
        "fallbackAllowed":false,"providerRepliesShared":false,
        "duplicateProtectionSeconds":admission::WINDOW_SECONDS,
        "contextProvenance":{"source":"visionPublicCatalog","topic":topic,
            "callerDataIncluded":false,"providerRepliesIncluded":false}
    })
}

#[cfg(test)]
#[path = "agents_advisory_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "agents_authority_tests.rs"]
mod authority_tests;

#[cfg(test)]
#[path = "agents_admin_advisory_tests.rs"]
mod admin_tests;
