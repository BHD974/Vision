//! Explicit bounded inference for server-owned public tasks. No private context or tools.
use super::*;
use crate::security::network::{safe_client_with_policy, NetworkPolicy};
use axum::http::HeaderMap;
use std::io;

#[path = "agents_registry.rs"]
mod registry;
pub(crate) use registry::Registry;
use registry::RegistryEdit;

#[path = "agents_nvidia.rs"]
mod nvidia;
use nvidia::RemoteModel;

#[path = "agents_advisory.rs"]
pub(crate) mod advisory;
use advisory::{Task, Topic};

#[path = "agents_admission.rs"]
mod admission;

#[path = "agents_cooldown.rs"]
mod cooldown;

const ORIGIN_ENV: &str = "VISION_OLLAMA_ORIGIN";
const MODEL_ENV: &str = "VISION_OLLAMA_MODEL";
const MAX_REPLY: usize = 64 * 1024;
const MAX_TOKENS: u64 = 64;
const MARKER: &str = "VISION_READY";

#[derive(Clone)]
struct LocalModel {
    origin: String,
    model: String,
    remote: Option<RemoteModel>,
}

impl LocalModel {
    fn new(origin: String, model: String, policy: NetworkPolicy) -> Option<Self> {
        let (name, tag) = model.split_once(':')?;
        let valid_part = |part: &str| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        };
        if origin.len() > 2048
            || !policy.valid_url(&origin)
            || model.len() > 128
            || !valid_part(name)
            || !valid_part(tag)
            || tag.to_ascii_lowercase().contains("cloud")
            || name.to_ascii_lowercase().contains("cloud")
        {
            return None;
        }
        let origin = url::Url::parse(&origin).ok()?.to_string();
        Some(Self {
            origin,
            model,
            remote: None,
        })
    }

    fn request(&self, task: Task) -> Value {
        json!({
            "model":self.model,
            "messages":[{"role":"user","content":task.prompt()}],
            "stream":false,
            "options":{"num_predict":task.max_tokens(),"temperature":0}
        })
    }

    fn evidence(&self, value: &Value, task: Task) -> Result<Value, ApiError> {
        let message = &value["message"];
        let tokens = value["eval_count"]
            .as_u64()
            .filter(|count| (1..=task.max_tokens()).contains(count))
            .ok_or_else(unavailable)?;
        if value.get("error").is_some()
            || value["model"] != self.model
            || value["done"] != true
            || value["done_reason"] != "stop"
            || message["role"] != "assistant"
            || message.get("tool_calls").is_some_and(|calls| {
                !calls.is_null() && !calls.as_array().is_some_and(Vec::is_empty)
            })
        {
            return Err(unavailable());
        }
        task.evidence("ollama", &self.model, message, tokens)
    }

    fn adapter(&self) -> &'static str {
        if self.remote.is_some() {
            "nvidia"
        } else {
            "ollama"
        }
    }

    async fn call(&self, policy: NetworkPolicy, task: Task) -> Result<Value, ApiError> {
        if let Some(remote) = &self.remote {
            return remote.call(task).await;
        }
        let client = safe_client_with_policy(&self.origin, policy)
            .await
            .map_err(|_| unavailable())?;
        let url = url::Url::parse(&self.origin)
            .and_then(|origin| origin.join("/api/chat"))
            .map_err(|_| unavailable())?;
        let mut response = client
            .post(url)
            .json(&self.request(task))
            .send()
            .await
            .map_err(|_| unavailable())?;
        cooldown::check_response(&response)?;
        if !response.status().is_success()
            || response
                .content_length()
                .is_some_and(|length| length > MAX_REPLY as u64)
        {
            return Err(unavailable());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
            if bytes.len().saturating_add(chunk.len()) > MAX_REPLY {
                return Err(unavailable());
            }
            bytes.extend_from_slice(&chunk);
        }
        let value = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
        self.evidence(&value, task)
    }
}

/// Optional encrypted local-model registry and shared inference slot.
pub(crate) struct AgentState {
    registry: RwLock<Registry>,
    file: PathBuf,
    slot: Semaphore,
    cooldowns: cooldown::Cooldowns,
}

impl AgentState {
    /// Starts with the optional deployment defaults; no filesystem or network access.
    pub(super) fn new(file: PathBuf) -> Self {
        Self {
            registry: RwLock::new(Registry::from_environment()),
            file,
            slot: Semaphore::new(1),
            cooldowns: cooldown::Cooldowns::default(),
        }
    }

    /// An existing encrypted registry overrides deployment defaults, including an empty registry.
    pub(super) async fn load(&self, token: &str) -> io::Result<()> {
        if let Some(registry) = Registry::load(&self.file, token).await? {
            *self.registry.write().await = registry;
        }
        Ok(())
    }

    async fn call(
        &self,
        model: &LocalModel,
        policy: NetworkPolicy,
        task: Task,
    ) -> Result<Value, ApiError> {
        self.cooldowns.check(&model.origin)?;
        let result = model.call(policy, task).await;
        if let Err(failure) = &result {
            self.cooldowns.observe(&model.origin, failure);
        }
        result
    }

    async fn status(&self, token: &str) -> Result<Value, ApiError> {
        self.registry
            .read()
            .await
            .editable(token, self.slot.available_permits() == 0)
    }
}

/// Exposes configuration readiness only; does not contact the endpoint.
pub(crate) async fn status(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let token = c.access_token.as_deref().ok_or_else(unavailable)?;
    c.gateway.agents.status(token).await.map(Json)
}

/// Replaces the closed registry only after authenticated encrypted persistence.
pub(crate) async fn save(
    State(c): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<RegistryEdit>,
) -> Result<Json<Value>, ApiError> {
    let agents = &c.gateway.agents;
    let _permit = agents
        .slot
        .try_acquire()
        .map_err(|_| error(StatusCode::CONFLICT, "Sonde modèle en cours"))?;
    let mut current = agents.registry.write().await;
    require_session(&c, &headers).await?;
    let token = c.access_token.as_deref().ok_or_else(unavailable)?;
    let candidate = input.apply(&current, token, c.network_policy)?;
    candidate
        .persist(&agents.file, token)
        .await
        .map_err(|_| unavailable())?;
    let response = candidate.editable(token, false)?;
    *current = candidate;
    Ok(Json(response))
}

/// Closed confirmation request; never accepts a URL, prompt, key or tool.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ProbeRequest {
    confirm: bool,
    revision: String,
    model_id: Option<String>,
    model_ids: Option<Vec<String>>,
}

impl ProbeRequest {
    fn targets(&self, registry: &Registry) -> Result<Vec<(String, LocalModel)>, ApiError> {
        if let Some(ids) = &self.model_ids {
            if self.model_id.is_some() || ids.len() != 2 || ids[0] == ids[1] {
                return Err(error(StatusCode::BAD_REQUEST, "Sélection modèles invalide"));
            }
            return ids
                .iter()
                .map(|id| registry.select(Some(id)).ok_or_else(unavailable))
                .collect();
        }
        registry
            .select(self.model_id.as_deref())
            .map(|target| vec![target])
            .ok_or_else(unavailable)
    }
}

fn unavailable() -> ApiError {
    error(StatusCode::SERVICE_UNAVAILABLE, "Sonde modèle indisponible")
}

async fn require_session(c: &Shared, headers: &HeaderMap) -> Result<(), ApiError> {
    if !c
        .admin
        .read()
        .await
        .as_ref()
        .is_some_and(|admin| crate::security::session::session_ok(headers, c, admin))
    {
        return Err(error(
            StatusCode::UNAUTHORIZED,
            "Connexion administrateur requise",
        ));
    }
    Ok(())
}

/// Sends one bounded synthetic probe only on explicit administrator request.
pub(crate) async fn probe(
    State(c): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<ProbeRequest>,
) -> Result<Json<Value>, ApiError> {
    if !input.confirm {
        return Err(error(StatusCode::BAD_REQUEST, "Confirmation requise"));
    }
    let agents = &c.gateway.agents;
    let _permit = agents
        .slot
        .try_acquire()
        .map_err(|_| error(StatusCode::CONFLICT, "Sonde modèle en cours"))?;
    require_session(&c, &headers).await?;
    let token = c.access_token.as_deref().ok_or_else(unavailable)?;
    let targets = {
        let registry = agents.registry.read().await;
        registry.require_revision(token, &input.revision)?;
        input.targets(&registry)?
    };
    let comparison = targets.len() == 2;
    let mut results = Vec::with_capacity(targets.len());
    for (id, model) in targets {
        require_session(&c, &headers).await?;
        let reply = agents.call(&model, c.network_policy, Task::Probe).await;
        require_session(&c, &headers).await?;
        let mut result = match reply {
            Ok(result) => result,
            Err(failure) if !comparison => return Err(failure),
            Err(failure) => json!({
                "adapter":model.adapter(),"model":model.model,
                "syntheticProbeVerified":false,"availability":"unavailable",
                "modelIdentityVerified":false,"toolsAllowed":false,"privateContextSent":false,
                "diagnostic":cooldown::public_diagnostic(&failure)
            }),
        };
        result["modelId"] = json!(id);
        results.push(result);
    }
    if !comparison {
        return results.pop().map(Json).ok_or_else(unavailable);
    }
    let verified = results
        .iter()
        .filter(|result| result["syntheticProbeVerified"] == true)
        .count();
    Ok(Json(json!({
        "mode":"syntheticComparison","execution":"sequential",
        "requested":2,"verified":verified,"results":results,
        "orchestrationEnabled":false,"toolsAllowed":false,"privateContextSent":false
    })))
}

#[cfg(test)]
#[path = "agents_tests.rs"]
mod tests;

#[cfg(test)]
mod comparison_tests {
    use super::*;

    #[test]
    fn exact_comparison_is_bounded_ordered_and_all_targets_must_exist() {
        let registry: Registry = serde_json::from_value(json!({"models":[
            {"id":"small","origin":"http://ollama:11434/","model":"example:small"},
            {"id":"large","origin":"http://ollama:11434/","model":"example:large"}
        ]}))
        .unwrap();
        let registry = registry.validated(NetworkPolicy::Production).unwrap();
        let request: ProbeRequest = serde_json::from_value(
            json!({"confirm":true,"revision":"fixture","modelIds":["large","small"]}),
        )
        .unwrap();
        let targets = request.targets(&registry).unwrap();
        assert_eq!(targets[0].0, "large");
        assert_eq!(targets[1].0, "small");
        for invalid in [
            json!({"confirm":true,"revision":"fixture","modelIds":[]}),
            json!({"confirm":true,"revision":"fixture","modelIds":["small"]}),
            json!({"confirm":true,"revision":"fixture","modelIds":["small","small"]}),
            json!({"confirm":true,"revision":"fixture","modelIds":["small","missing"]}),
            json!({"confirm":true,"revision":"fixture","modelIds":["small","large","missing"]}),
            json!({"confirm":true,"revision":"fixture","modelId":"small","modelIds":["small","large"]}),
        ] {
            let request: ProbeRequest = serde_json::from_value(invalid).unwrap();
            assert!(request.targets(&registry).is_err());
        }
    }
}
