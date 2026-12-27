//! Historical Portainer receipts and administrator reconciliation only.
use super::*;
use crate::app::diagnostics::portainer::{
    approved_restart::{self, Prepared},
    operational::{start_stamp, NEVER_STARTED_STAMP},
};
use axum::{
    routing::{get, post},
    Router,
};

#[path = "approval_container.rs"]
pub(in crate::gateway) mod delegated;

fn valid_binding(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn canonical_stamp(value: &str) -> bool {
    start_stamp(value).as_deref() == Some(value)
}

fn valid_health(value: &str) -> bool {
    matches!(value, "healthy" | "unhealthy" | "starting" | "unknown")
}

/// Rejects malformed persisted evidence without granting authority to legacy records.
pub(super) fn valid_record(item: &Proposal) -> bool {
    let Some(record) = &item.portainer_record else {
        return item.input.kind != ProposalKind::PortainerRestart
            || item.execution_attempted_at.is_none() && item.execution_request_id.is_none();
    };
    item.input.kind == ProposalKind::PortainerRestart
        && item
            .input
            .target
            .as_ref()
            .is_some_and(|target| target.portainer_id().is_some())
        && item.input.release.is_none()
        && item.input.constraints.is_none()
        && item.input.seasons.is_none()
        && item.release_attempt.is_none()
        && item.execution_request_id.is_none()
        && valid_binding(&record.binding)
        && record
            .baseline_started_at
            .as_deref()
            .is_none_or(|stamp| item.execution_attempted_at.is_some() && canonical_stamp(stamp))
        && record.receipt.as_ref().is_none_or(|receipt| {
            item.execution_attempted_at.is_some()
                && receipt.health.as_deref().is_none_or(valid_health)
                && receipt.started_at.as_deref().is_none_or(canonical_stamp)
                && (receipt.command != PortainerCommand::NotSent
                    || receipt.running.is_none()
                        && receipt.health.is_none()
                        && receipt.started_at.is_none())
        })
        && record.resolution.as_ref().is_none_or(|resolution| {
            item.execution_attempted_at
                .is_some_and(|at| resolution.reviewed_at >= at)
                && (canonical_stamp(&resolution.started_at)
                    || resolution.started_at == NEVER_STARTED_STAMP
                        && record.baseline_started_at.is_none()
                        && item.status == ProposalStatus::Attested
                        && delegated::action(item)
                            == Some(crate::app::diagnostics::portainer::Action::Start))
                && valid_health(&resolution.health)
        })
}

/// Reports a positive command receipt, not a verified restart.
pub(super) fn accepted(item: &Proposal) -> bool {
    item.portainer_record
        .as_ref()
        .and_then(|record| record.receipt.as_ref())
        .is_some_and(|receipt| receipt.command == PortainerCommand::Accepted)
}

/// Closure is historical administrative evidence, not proof of command completion.
pub(super) fn resolved(item: &Proposal) -> bool {
    item.portainer_record
        .as_ref()
        .is_some_and(|record| record.resolution.is_some())
}

/// Only a new proposal created after explicit closure may pass the prior-attempt guard.
pub(super) fn closed_before(other: &Proposal, current: Option<&Proposal>) -> bool {
    other.input.kind == ProposalKind::PortainerRestart
        && current.is_some_and(|item| {
            item.input.kind == ProposalKind::PortainerRestart
                && other.portainer_record.as_ref().is_some_and(|record| {
                    record
                        .resolution
                        .as_ref()
                        .is_some_and(|resolution| item.created_at > resolution.reviewed_at)
                })
        })
}

/// A later Docker start timestamp is evidence of a new runtime, not causation.
pub(super) fn restart_observed(item: &Proposal) -> bool {
    let Some(record) = &item.portainer_record else {
        return false;
    };
    let Some(before) = record.baseline_started_at.as_deref() else {
        return false;
    };
    let immediate = record.receipt.as_ref().is_some_and(|receipt| {
        receipt.command != PortainerCommand::NotSent
            && receipt.running == Some(true)
            && receipt
                .started_at
                .as_deref()
                .is_some_and(|after| after > before)
    });
    immediate
        || record.resolution.as_ref().is_some_and(|resolution| {
            record
                .receipt
                .as_ref()
                .is_none_or(|receipt| receipt.command != PortainerCommand::NotSent)
                && canonical_stamp(&resolution.started_at)
                && resolution.started_at.as_str() > before
        })
}

pub(in crate::gateway) fn retired() -> ApiError {
    (
        StatusCode::GONE,
        Json(
            json!({"error":"Portainer en lecture seule","capabilityRetired":true,
            "executionAllowed":false,"retryAllowed":false}),
        ),
    )
}

async fn disabled() -> ApiError {
    retired()
}

fn conflict() -> ApiError {
    error(StatusCode::CONFLICT, "Proposition Portainer non éligible")
}

fn reference(item: &Proposal, prepared: &Prepared) -> String {
    digest_token(&json!([item, prepared.binding, prepared.view]).to_string())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Confirmation {
    confirm: bool,
    review_ref: String,
}

#[path = "approval_portainer_resolution.rs"]
mod resolution;

/// Protected administrator routes; no assistant execution tool.
pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/approvals/:id/preflight-portainer", get(disabled))
        .route("/api/approvals/:id/execute-portainer", post(disabled))
        .route(
            "/api/approvals/:id/review-portainer",
            get(resolution::inspect).post(resolution::confirm),
        )
}

#[cfg(test)]
#[path = "approval_portainer_review_tests.rs"]
mod tests;
