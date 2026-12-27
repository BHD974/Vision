//! Closed encrypted model registry and explicit public-task eligibility.
use super::*;
use crate::{security::crypto, storage::json_file::JsonFile};

const PURPOSE: &[u8] = b"agent-models";
const MAX_MODELS: usize = 4;
const MAX_FILE_BYTES: u64 = 32 * 1024;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    origin: String,
    model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    adapter: Option<String>,
    #[serde(default, rename = "apiKey", skip_serializing_if = "Option::is_none")]
    api_key: Option<String>,
    #[serde(default, rename = "advisoryTopics")]
    advisory_topics: Vec<Topic>,
    #[serde(default, rename = "delegatedAdvisory")]
    delegated_advisory: bool,
}

impl Entry {
    fn target(&self, policy: NetworkPolicy) -> Option<LocalModel> {
        match (self.adapter.as_deref(), self.api_key.as_deref()) {
            (None | Some("ollama"), None) => {
                LocalModel::new(self.origin.clone(), self.model.clone(), policy)
            }
            (Some("nvidia"), Some(key)) => {
                let remote = RemoteModel::new(&self.origin, &self.model, key)?;
                Some(LocalModel {
                    origin: nvidia::ORIGIN.into(),
                    model: self.model.clone(),
                    remote: Some(remote),
                })
            }
            _ => None,
        }
    }
}

/// Administrator-owned model configuration; empty is disabled.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Registry {
    models: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RegistryEdit {
    revision: String,
    models: Vec<Entry>,
}

impl RegistryEdit {
    pub(super) fn apply(
        self,
        current: &Registry,
        token: &str,
        policy: NetworkPolicy,
    ) -> Result<Registry, ApiError> {
        current.require_revision(token, &self.revision)?;
        let mut candidate = Registry {
            models: self.models,
        };
        for entry in &mut candidate.models {
            if entry.adapter.as_deref() == Some("nvidia") && entry.api_key.is_none() {
                entry.api_key = current
                    .models
                    .iter()
                    .find(|old| {
                        old.id == entry.id
                            && old.adapter == entry.adapter
                            && old.origin == entry.origin
                            && old.model == entry.model
                    })
                    .and_then(|old| old.api_key.clone());
            }
        }
        candidate
            .validated(policy)
            .ok_or_else(|| error(StatusCode::BAD_REQUEST, "Configuration modèles invalide"))
    }
}

impl Registry {
    /// Opaque keyed revision binds the exact registry, including write-only credentials.
    fn revision(&self, token: &str) -> Result<String, ApiError> {
        use hmac::{Hmac, Mac};
        let key =
            crypto::derive_subkey(token, b"agent-registry-revision-v1").ok_or_else(unavailable)?;
        let mut mac =
            <Hmac<Sha256> as hmac::KeyInit>::new_from_slice(&key).map_err(|_| unavailable())?;
        let bytes = serde_json::to_vec(self).map_err(|_| unavailable())?;
        mac.update(&bytes);
        Ok(crypto::lower_hex(&mac.finalize().into_bytes()))
    }

    pub(super) fn require_revision(&self, token: &str, revision: &str) -> Result<(), ApiError> {
        if self.revision(token)? != revision {
            return Err(error(
                StatusCode::CONFLICT,
                "Configuration modèles modifiée",
            ));
        }
        Ok(())
    }

    pub(super) fn editable(&self, token: &str, busy: bool) -> Result<Value, ApiError> {
        let mut result = self.public(busy);
        result["revision"] = json!(self.revision(token)?);
        Ok(result)
    }

    pub(super) fn from_environment() -> Self {
        let model = std::env::var(ORIGIN_ENV)
            .ok()
            .zip(std::env::var(MODEL_ENV).ok())
            .map(|(origin, model)| Entry {
                id: "local".into(),
                origin,
                model,
                adapter: None,
                api_key: None,
                advisory_topics: Vec::new(),
                delegated_advisory: false,
            });
        Self {
            models: model.into_iter().collect(),
        }
        .validated(NetworkPolicy::Production)
        .unwrap_or_default()
    }

    pub(super) fn validated(mut self, policy: NetworkPolicy) -> Option<Self> {
        if self.models.len() > MAX_MODELS {
            return None;
        }
        let mut ids = std::collections::HashSet::new();
        let mut endpoints = std::collections::HashSet::new();
        for entry in &mut self.models {
            if entry.id.is_empty()
                || entry.id.len() > 32
                || !entry
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                || !ids.insert(entry.id.clone())
            {
                return None;
            }
            if (entry.delegated_advisory && entry.advisory_topics.is_empty())
                || entry.advisory_topics.len() > Topic::ALL.len()
                || entry
                    .advisory_topics
                    .iter()
                    .enumerate()
                    .any(|(i, topic)| entry.advisory_topics[..i].contains(topic))
            {
                return None;
            }
            let model = entry.target(policy)?;
            entry.origin = model.origin;
            if !endpoints.insert((entry.origin.clone(), entry.model.clone())) {
                return None;
            }
        }
        Some(self)
    }

    pub(super) fn select(&self, id: Option<&str>) -> Option<(String, LocalModel)> {
        let entry = match id {
            Some(id) => self.models.iter().find(|entry| entry.id == id)?,
            None if self.models.len() == 1 => self.models.first()?,
            None => return None,
        };
        let remote = match entry.adapter.as_deref() {
            Some("nvidia") => Some(RemoteModel::new(
                &entry.origin,
                &entry.model,
                entry.api_key.as_deref()?,
            )?),
            _ => None,
        };
        Some((
            entry.id.clone(),
            LocalModel {
                origin: entry.origin.clone(),
                model: entry.model.clone(),
                remote,
            },
        ))
    }

    pub(super) fn select_advisory(
        &self,
        topic: Topic,
        id: Option<&str>,
    ) -> Option<(String, LocalModel)> {
        let entry = self.models.iter().find(|entry| {
            id.is_none_or(|id| entry.id == id) && entry.advisory_topics.contains(&topic)
        })?;
        self.select(Some(&entry.id))
    }

    pub(super) fn delegated_targets(
        &self,
        topic: Topic,
        comparison: bool,
    ) -> Option<Vec<(String, LocalModel)>> {
        let count = if comparison { 2 } else { 1 };
        let targets = self
            .models
            .iter()
            .filter(|entry| entry.delegated_advisory && entry.advisory_topics.contains(&topic))
            .take(count)
            .map(|entry| self.select(Some(&entry.id)))
            .collect::<Option<Vec<_>>>()?;
        (targets.len() == count).then_some(targets)
    }

    pub(super) fn public(&self, busy: bool) -> Value {
        let models: Vec<_> = self
            .models
            .iter()
            .map(|entry| {
                json!({"id":entry.id,"model":entry.model,"origin":entry.origin,
                    "adapter":entry.adapter.as_deref().unwrap_or("ollama"),
                    "credentialConfigured":entry.api_key.is_some(),"localityVerified":false,
                    "advisoryTopics":entry.advisory_topics,"delegatedAdvisory":entry.delegated_advisory})
            })
            .collect();
        json!({
            "adapter":"ollama","adapters":["ollama","nvidia"],
            "configured":!models.is_empty(),"probeAvailable":!models.is_empty(),
            "models":models,"busy":busy,"orchestrationEnabled":false,
            "publicAdvisoryTopics":Topic::ALL,"publicAdvisoryComparisonAvailable":true,
            "delegatedTopics":Topic::ALL.iter().filter(|topic|self.delegated_targets(**topic,false).is_some()).collect::<Vec<_>>(),
            "delegatedComparisonTopics":Topic::ALL.iter().filter(|topic|self.delegated_targets(**topic,true).is_some()).collect::<Vec<_>>(),
            "externalContextPolicy":"publicCatalogOnly",
            "privateInferenceAvailable":false,
            "toolsAllowed":false,"privateContextSent":false
        })
    }

    pub(super) async fn persist(&self, path: &std::path::Path, token: &str) -> io::Result<()> {
        let encrypted = crypto::encrypt_typed(self, token, PURPOSE)
            .map_err(|_| io::Error::other("Model registry encryption failed"))?;
        JsonFile::<()>::new(path.to_path_buf())
            .save_bytes(&encrypted)
            .await
    }

    pub(super) async fn load(path: &std::path::Path, token: &str) -> io::Result<Option<Self>> {
        use tokio::io::AsyncReadExt;
        let file = match tokio::fs::File::open(path).await {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid model registry");
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .await?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(invalid());
        }
        let registry = crypto::decrypt_typed::<Self>(&bytes, token, PURPOSE)
            .and_then(|registry| registry.validated(NetworkPolicy::Production))
            .ok_or_else(invalid)?;
        Ok(Some(registry))
    }
}
