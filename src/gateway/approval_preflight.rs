//! Trusted human-session read-only Seerr eligibility check.
use super::*;

#[cfg(test)]
#[path = "approval_preflight_tests.rs"]
mod tests;

/// Shared, side-effect-free check for both the HTTP preflight and its regression tests.
fn eligible_for_confirmation<'a>(
    records: &'a [Proposal],
    item: &'a Proposal,
    settings: &GatewaySettings,
    now: u64,
) -> Option<&'a ProposalTarget> {
    let target = item.execution_target(now)?;
    if item.input.kind != ProposalKind::SeerrRequest
        || !origin_can_execute(settings, &item.origin)
        || prior_execution_exists(records, &item.id, target)
    {
        return None;
    }
    Some(target)
}

/// Read-only human-session preflight; never dispatches an integration action.
pub(crate) async fn preflight_seerr(
    State(c): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let now = crate::security::session::now();
    let records = load(&c, now).await?;
    let item = records
        .iter()
        .find(|item| item.id == id)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Proposition introuvable"))?;
    let settings = c.gateway.settings.read().await;
    let origin_active = origin_can_execute(&settings, &item.origin);
    let target = eligible_for_confirmation(&records, item, &settings, now);
    let duplicate = item
        .execution_target(now)
        .is_some_and(|target| prior_execution_exists(&records, &id, target));
    let ready = target.is_some();
    Ok(Json(json!({
        "proposalId":item.id,
        "reviewPhase":review_phase(item, now),
        "readyForHumanConfirmation":ready,
        "humanSessionRequired":true,
        "requiresSeparateExecutionAuthorization":true,
        "gatewayExecutionAllowed":false,
        "executionAttempted":item.execution_attempted_at.is_some(),
        "target":target.filter(|_| ready),
        "seasons":item.input.seasons,
        "reason": if !origin_active { "origin_inactive" }
            else if duplicate { "prior_dispatch" }
            else if target.is_none() { "not_approved_or_ineligible" }
            else { "ready" },
    })))
}
