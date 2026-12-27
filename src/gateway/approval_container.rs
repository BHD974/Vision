//! Read-only projection of historical delegated Portainer receipts.
use super::*;
use crate::app::diagnostics::portainer::Action;
use crate::gateway::auth::GrantedCredential;

fn saved(item: &Proposal) -> Option<(Action, String)> {
    let record = item.portainer_record.as_ref()?;
    let data: Value = serde_json::from_str(&item.input.consequences).ok()?;
    let action = serde_json::from_value(data["action"].clone()).ok()?;
    let binding = data["credentialBinding"].as_str()?;
    (valid_binding(binding) && valid_binding(&record.binding)).then(|| (action, binding.to_owned()))
}

pub(in crate::gateway::approvals) fn kind(item: &Proposal) -> Value {
    match action(item) {
        Some(Action::Start) => json!("portainer_start"),
        Some(Action::Restart) => json!("portainer_restart"),
        None if item.release_attempt.is_some() && item.status == ProposalStatus::Attested => {
            json!("release_grab")
        }
        None => json!(item.input.kind),
    }
}

pub(super) fn action(item: &Proposal) -> Option<Action> {
    saved(item).map(|(action, _)| action)
}

pub(in crate::gateway::approvals) fn scope(item: &Proposal) -> Option<&'static str> {
    action(item).map(|_| "portainer")
}

fn owner(credential: &GrantedCredential, id: &str) -> Option<String> {
    let input = format!("portainer-attempt-v1:{id}");
    let mac = credential.confirmation_mac(input.as_bytes())?;
    Some(mac.iter().map(|b| format!("{b:02x}")).collect())
}

pub(in crate::gateway) async fn status(
    c: &Shared,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    item: &Proposal,
    mut result: Value,
) -> Result<Value, ApiError> {
    let (action, binding) = saved(item).ok_or_else(conflict)?;
    let settings = c.gateway.settings.read().await;
    if !settings.mcp_enabled
        || !credential.still_authorized(&settings, origin, "mcp")
        || !credential.still_authorized(&settings, origin, "portainer")
        || owner(credential, &item.id).as_ref() != Some(&binding)
    {
        return Err(conflict());
    }
    result["action"] = json!(action);
    result["retryAllowed"] = json!(false);
    result["causationVerified"] = json!(false);
    Ok(result)
}

#[cfg(test)]
#[path = "approval_container_tests.rs"]
mod tests;
