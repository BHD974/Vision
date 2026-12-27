//! Fixed, non-authorizing next steps for assistant-facing proposal tracking.
use super::*;

/// Validates immutable review metadata without authorizing ARR writes.
pub(super) fn arr_review_target(item: &Proposal, now: u64) -> Option<&ProposalTarget> {
    if !matches!(
        item.input.kind,
        ProposalKind::FilmAdd | ProposalKind::SeriesAdd
    ) || item.status != ProposalStatus::Approved
        || item.execution_attempted_at.is_some()
        || item.execution_request_id.is_some()
        || now >= item.expires_at
        || !item
            .decided_at
            .is_some_and(|at| at >= item.created_at && at <= now)
    {
        return None;
    }
    item.input
        .target
        .as_ref()
        .filter(|target| match item.input.kind {
            ProposalKind::FilmAdd => {
                target.media_type == "movie" && target.source == "tmdb" && target.external_id > 0
            }
            ProposalKind::SeriesAdd => {
                target.media_type == "series" && target.source == "tvdb" && target.external_id > 0
            }
            _ => false,
        })
}

/// A human decision is distinct from an authorized service dispatch.
pub(super) fn review_phase(item: &Proposal, now: u64) -> &'static str {
    if release::submitted(item)
        || item.execution_request_id.is_some()
        || portainer_review::accepted(item)
    {
        "submitted"
    } else if item.execution_attempted_at.is_some() {
        "outcome_unknown"
    } else if item.status == ProposalStatus::Refused {
        "refused"
    } else if item.status == ProposalStatus::Cancelled {
        "cancelled"
    } else if item.status == ProposalStatus::Expired || now >= item.expires_at {
        "expired"
    } else if item.status == ProposalStatus::Approved {
        "approved_not_executed"
    } else {
        "pending"
    }
}

/// Reports the next safe assistant workflow, never authorization to execute.
pub(super) fn next_step(item: &Proposal, now: u64) -> &'static str {
    if portainer_review::resolved(item) {
        "portainer_review_closed"
    } else if portainer_review::accepted(item) {
        if portainer_review::delegated::kind(item) == "portainer_start" {
            "inspect_portainer_start"
        } else {
            "inspect_portainer_restart"
        }
    } else if release::submitted(item) {
        "inspect_arr_queue_and_import"
    } else if item.execution_request_id.is_some() {
        "inspect_submitted_request"
    } else if item.execution_attempted_at.is_some() {
        "investigate_unknown_outcome"
    } else if item.input.kind == ProposalKind::PortainerRestart {
        "portainer_read_only"
    } else if item.status == ProposalStatus::Refused
        || item.status == ProposalStatus::Cancelled
        || item.status == ProposalStatus::Expired
        || now >= item.expires_at
    {
        "closed"
    } else if item.status == ProposalStatus::Pending {
        "await_human_review"
    } else if item.input.kind == ProposalKind::SeerrRequest && item.execution_target(now).is_some()
    {
        "open_vision_human_confirmation"
    } else if release::eligible(item, now) {
        "open_vision_release_confirmation"
    } else if arr_review_target(item, now).is_some() {
        "open_vision_arr_readonly_preflight"
    } else {
        "review_only_no_dispatch"
    }
}
