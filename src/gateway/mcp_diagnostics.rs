//! Process-local admin diagnostics. Never retain raw client-provided strings.
use super::*;
use std::collections::VecDeque;

const LIMIT: usize = 16;
const RETENTION: u64 = 24 * 60 * 60;

#[derive(Default)]
pub(in crate::gateway) struct Diagnostics {
    entries: VecDeque<Entry>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum Outcome {
    Matched,
    Proposed,
    InvalidVersion,
    InvalidClient,
    Unavailable,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    assistant_id: String,
    client: Option<&'static str>,
    version: Option<String>,
    requested: Option<String>,
    offered: Option<&'static str>,
    attempted_at: u64,
    matched_at: Option<u64>,
    tools: usize,
    outcome: Outcome,
}

fn client_name(value: &Value) -> Option<&'static str> {
    // Display labels only. Unknown names can contain credentials or personal data.
    let name = value.as_str()?;
    [
        "Codex",
        "codex-cli",
        "codex-mcp-client",
        "Muse",
        "Claude",
        "Claude Code",
        "Claude Desktop",
        "OpenJarvis",
        "OpenUltron",
        "OpenClaw",
        "Hermes Agent",
        "AIRI",
    ]
    .into_iter()
    .find(|label| label.eq_ignore_ascii_case(name))
}

fn client_version(value: &Value) -> Option<String> {
    let version = value.as_str()?;
    if version.len() > 19 || !(2..=4).contains(&version.split('.').count()) {
        return None;
    }
    version
        .split('.')
        .all(|v| !v.is_empty() && v.len() <= 4 && v.bytes().all(|b| b.is_ascii_digit()))
        .then(|| version.to_owned())
}

impl Diagnostics {
    fn expire(&mut self, now: u64) {
        self.entries
            .retain(|e| now.saturating_sub(e.attempted_at) < RETENTION);
    }

    fn record(&mut self, mut entry: Entry) {
        self.expire(entry.attempted_at);
        if let Some(i) = self
            .entries
            .iter()
            .position(|e| e.assistant_id == entry.assistant_id)
        {
            if let Some(old) = self.entries.remove(i) {
                let recent = old
                    .matched_at
                    .filter(|t| entry.attempted_at.saturating_sub(*t) < RETENTION);
                entry.matched_at = entry.matched_at.or(recent);
            }
        }
        self.entries.push_front(entry);
        self.entries.truncate(LIMIT);
    }

    /// Exposes only active assistant metadata to the authenticated settings view.
    pub(in crate::gateway) fn snapshot(&mut self, settings: &GatewaySettings) -> Value {
        self.expire(crate::security::session::now());
        self.entries.retain(|entry| {
            settings.keys.iter().any(|key| {
                !key.revoked
                    && key.id == entry.assistant_id
                    && key.scopes.iter().any(|s| s == "mcp")
            })
        });
        json!({"supported":protocol::SUPPORTED,"attempts":self.entries})
    }
}

/// Records an initialize response, without inferring a persistent session.
pub(super) async fn initialize(
    c: Shared,
    scopes: GrantedScopes,
    origin: GrantedOrigin,
    credential: GrantedCredential,
    input: Value,
    id: Value,
) -> Result<Json<Value>, ApiError> {
    let params = &input["params"];
    let client = client_name(&params["clientInfo"]["name"]);
    let version = client_version(&params["clientInfo"]["version"]);
    let proposed = protocol::negotiate(&params["protocolVersion"]);
    let requested = proposed.and_then(|_| params["protocolVersion"].as_str().map(str::to_owned));
    let tools = TOOLS
        .iter()
        .filter(|(name, _, _)| tool_allowed(&scopes, name))
        .count();
    let assistant_id = origin.0.clone();
    let reply = dispatch::dispatch(c.clone(), scopes, origin, credential, input, id).await;
    let now = crate::security::session::now();
    let offered = proposed.filter(|_| matches!(&reply, Ok(Json(v)) if v["result"].is_object()));
    let outcome = match offered {
        Some(v) if Some(v) == requested.as_deref() => Outcome::Matched,
        Some(_) => Outcome::Proposed,
        None if proposed.is_none() => Outcome::InvalidVersion,
        None if reply.is_err() => Outcome::Unavailable,
        None => Outcome::InvalidClient,
    };
    c.gateway.diagnostics.lock().await.record(Entry {
        assistant_id,
        client,
        version,
        requested,
        offered,
        attempted_at: now,
        matched_at: matches!(outcome, Outcome::Matched).then_some(now),
        tools,
        outcome,
    });
    reply
}

/// Adds bounded context without echoing any additional provider content.
pub(super) fn provider_error(mut failure: crate::ApiError) -> crate::ApiError {
    if failure.0 == axum::http::StatusCode::BAD_GATEWAY {
        let axum::Json(body) = &mut failure.1;
        if let Some(fields) = body.as_object_mut() {
            let context = serde_json::json!({
                "code":"upstreamFailure","httpStatus":502,
                "retryAllowed":false,"outcomeVerified":false
            });
            fields.insert("diagnostic".into(), context);
        }
    }
    failure
}

#[test]
fn upstream_context_preserves_existing_codes_and_ignores_permission_denials() {
    use axum::http::StatusCode;
    let mut failure = crate::error(StatusCode::BAD_GATEWAY, "Indisponible");
    let axum::Json(body) = &mut failure.1;
    body["arrFailure"] = serde_json::json!("providerUnavailable");
    let (status, axum::Json(body)) = provider_error(failure);
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(body["arrFailure"], "providerUnavailable");
    assert_eq!(body["diagnostic"]["retryAllowed"], false);
    let denied = crate::error(StatusCode::FORBIDDEN, "Refusé");
    let (_, axum::Json(body)) = provider_error(denied);
    assert!(body.get("diagnostic").is_none());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_metadata_cannot_store_free_text() {
        assert_eq!(client_name(&json!("private name")), None);
        assert_eq!(client_name(&json!("OpenUltron")), Some("OpenUltron"));
        assert_eq!(client_name(&json!("OpenUltron secret")), None);
        assert_eq!(client_version(&json!("Bearer secret")), None);
        assert_eq!(client_version(&json!("1.2.3-key")), None);
        assert_eq!(client_version(&json!("1.2.3")).as_deref(), Some("1.2.3"));
    }

    #[test]
    fn limits_and_expires_attempts_per_key() {
        let mut history = Diagnostics::default();
        for index in 0..=LIMIT {
            history.record(Entry {
                assistant_id: index.to_string(),
                client: None,
                version: None,
                requested: None,
                offered: None,
                attempted_at: 1,
                matched_at: None,
                tools: 0,
                outcome: Outcome::InvalidVersion,
            });
        }
        assert_eq!(history.entries.len(), LIMIT);
        history.expire(1 + RETENTION);
        assert!(history.entries.is_empty());
    }
}
