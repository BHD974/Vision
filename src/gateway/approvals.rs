//! Persistent approval inbox; decisions are inert until separate human dispatch.
use super::{auth::GrantedOrigin, proposal::*, *};
use crate::storage::json_file::JsonFile;
use aes_gcm::aead::{rand_core::RngCore, OsRng};
use axum::Extension;

const TTL: u64 = 86_400;
const MAX_RECORDS: usize = 2000;
const MAX_PENDING_PER_ORIGIN: usize = 40;
fn file(c: &Shared) -> JsonFile<Vec<Proposal>> {
    JsonFile::new(c.gateway.file.with_file_name("human-approvals.json"))
}
fn storage_error() -> ApiError {
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Historique des approbations indisponible",
    )
}

async fn load(c: &Shared, now: u64) -> Result<Vec<Proposal>, ApiError> {
    let mut records: Vec<Proposal> = file(c)
        .load_or_default()
        .await
        .map_err(|_| storage_error())?;
    validate_attempt_records(&records)?;
    for item in &mut records {
        if item.input.kind == ProposalKind::PortainerRestart
            && item.execution_attempted_at.is_none()
            && matches!(
                item.status,
                ProposalStatus::Pending | ProposalStatus::Approved
            )
        {
            item.status = ProposalStatus::Cancelled;
        }
        item.expire(now);
    }
    Ok(records)
}
fn can_evict(item: &Proposal, now: u64) -> bool {
    item.status != ProposalStatus::Pending
        && item.execution_attempted_at.is_none()
        && item.execution_request_id.is_none()
        && item.execution_target(now).is_none()
        && arr_review_target(item, now).is_none()
        && !release::eligible(item, now)
}

// Discard oldest non-actionable terminal records only when necessary.
fn make_room(records: &mut Vec<Proposal>, limit: usize, now: u64) -> bool {
    if records.len() < limit {
        return true;
    }
    let needed = records.len() - limit + 1;
    if records.iter().filter(|item| can_evict(item, now)).count() < needed {
        return false;
    }
    let mut remaining = needed;
    records.retain(|item| {
        if remaining > 0 && can_evict(item, now) {
            remaining -= 1;
            false
        } else {
            true
        }
    });
    true
}
/// Prevents one Gateway identity from exhausting the shared approval inbox.
fn origin_has_capacity(records: &[Proposal], origin: &str) -> bool {
    records
        .iter()
        .filter(|item| item.status == ProposalStatus::Pending && item.origin == origin)
        .count()
        < MAX_PENDING_PER_ORIGIN
}

// A caller-provided catalogue ID is an identity clue, not proof of executability.
fn normalized_title_key(title: &str) -> String {
    title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn origin_has_pending_intent(records: &[Proposal], origin: &str, input: &ProposalInput) -> bool {
    records
        .iter()
        .any(|item| item.origin == origin && same_pending_intent(item, input))
}
fn same_pending_intent(item: &Proposal, input: &ProposalInput) -> bool {
    if item.status != ProposalStatus::Pending || item.input.kind != input.kind {
        return false;
    }
    if item.input.release.is_some() || input.release.is_some() {
        return item.input.release == input.release;
    }
    match (&item.input.target, &input.target) {
        (Some(existing), Some(proposed)) => existing == proposed && overlap(&item.input, input),
        (None, None) => {
            normalized_title_key(&item.input.title) == normalized_title_key(&input.title)
        }
        _ => false,
    }
}
/// Stable assistant-facing execution contract: human review is not an action dispatch.
fn execution_state(item: &Proposal) -> Value {
    json!({
        "state": if release::submitted(item) || item.execution_request_id.is_some() || portainer_review::accepted(item) { "submitted" } else if item.execution_attempted_at.is_some() { "outcome_unknown" } else { "not_executed" },
        "reviewPhase": review_phase(item, crate::security::session::now()),
        "executionAllowed": false,
        "executionAttempted": item.execution_attempted_at.is_some(),
        "requestId": item.execution_request_id,
        "transferRef": item.release_attempt.as_ref().and_then(|a| a.transfer_ref.as_deref()),
        "attemptedAt": item.execution_attempted_at,
        "queueObserved": item.release_attempt.as_ref().and_then(|a| a.queue_observed),
        "portainerReceipt": item.portainer_record.as_ref().and_then(|r| r.receipt.as_ref()),
        "portainerResolution": item.portainer_record.as_ref().and_then(|r| r.resolution.as_ref()),
        "restartObserved": portainer_review::restart_observed(item),
        "requiresSeparateExecutionAuthorization": item.status != ProposalStatus::Attested,
        "humanDecision": if item.status == ProposalStatus::Attested { Value::Null } else { json!(item.status) },
        "hasFreshApprovedTarget": item.execution_target(crate::security::session::now()).is_some() || arr_review_target(item, crate::security::session::now()).is_some(),
        "actionKind": portainer_review::delegated::kind(item),
        "seasons": item.input.seasons,
        "target": item.input.target,
        "authorizationSource": if item.status == ProposalStatus::Attested { "assistant_attestation" } else if item.status == ProposalStatus::Approved { "vision_session" } else { "none" },
        "humanAuthorizationSource": if item.decided_at.is_some() && item.status == ProposalStatus::Approved { "vision_session" } else { "none" },
        "approvalStillFresh": item.status == ProposalStatus::Approved && item.decided_at.is_some_and(|at| at >= item.created_at && at <= crate::security::session::now()) && crate::security::session::now() < item.expires_at,
    })
}
/// Accepts an authenticated external proposal, not an integration action.
pub(super) async fn propose(
    State(c): State<Shared>,
    Extension(origin): Extension<GrantedOrigin>,
    Json(input): Json<ProposalInput>,
) -> Result<Json<Value>, ApiError> {
    let mut input = input
        .normalize()
        .ok_or_else(|| error(StatusCode::BAD_REQUEST, "Proposition invalide"))?;
    if input.kind == ProposalKind::PortainerRestart {
        return Err(portainer_review::retired());
    }
    if let Some(selection) = &input.release {
        let settings = c.gateway.settings.read().await;
        if !origin_can_execute(&settings, &origin.0) || !selection.allowed(&settings, &origin.0) {
            return Err(error(StatusCode::FORBIDDEN, "Lecture ARR non autorisée"));
        }
        drop(settings);
        let row = mcp::review(c.clone(), origin.clone(), json!(selection)).await;
        release_review::bind(&mut input, row)?;
    }
    let _guard = c.gateway.approval_lock.lock().await;
    // A queued proposal must not survive revocation while waiting for the inbox.
    let settings = c.gateway.settings.read().await;
    let allowed = input
        .release
        .as_ref()
        .is_none_or(|selection| selection.allowed(&settings, &origin.0));
    if !allowed || !origin_can_execute(&settings, &origin.0) {
        return Err(error(StatusCode::FORBIDDEN, "Origine Gateway inactive"));
    }
    let now = crate::security::session::now();
    let mut records = load(&c, now).await?;
    if origin_has_pending_intent(&records, &origin.0, &input) {
        return Err(error(StatusCode::CONFLICT, "Proposition déjà en attente"));
    }
    if !origin_has_capacity(&records, &origin.0) {
        return Err(error(
            StatusCode::TOO_MANY_REQUESTS,
            "Trop de propositions en attente pour cette clé",
        ));
    }
    if !make_room(&mut records, MAX_RECORDS, now) {
        return Err(error(
            StatusCode::CONFLICT,
            "Historique des propositions plein",
        ));
    }
    let mut random = [0u8; 16];
    OsRng
        .try_fill_bytes(&mut random)
        .map_err(|_| storage_error())?;
    let item = Proposal {
        id: format!("{:032x}", u128::from_le_bytes(random)),
        origin: origin.0,
        input,
        created_at: now,
        expires_at: now.saturating_add(TTL),
        status: ProposalStatus::Pending,
        decided_at: None,
        execution_attempted_at: None,
        execution_request_id: None,
        release_attempt: None,
        portainer_record: None,
    };
    records.push(item.clone());
    validate_attempt_records(&records)?;
    file(&c).save(&records).await.map_err(|_| storage_error())?;
    drop(settings);
    Ok(Json(
        json!({"execution":execution_state(&item),"proposal":item,"executionAllowed":false}),
    ))
}
/// Read-only human proposal status, excluding delegated attempts and other origins.
pub(super) async fn status_for_origin(
    c: &Shared,
    origin: &str,
    id: &str,
) -> Result<Value, ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let settings = c.gateway.settings.read().await;
    if !origin_can_execute(&settings, origin) {
        return Err(error(StatusCode::FORBIDDEN, "Origine Gateway inactive"));
    }
    let records = load(c, crate::security::session::now()).await?;
    let item = records
        .iter()
        .find(|item| {
            item.id == id && item.origin == origin && item.status != ProposalStatus::Attested
        })
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Proposition introuvable"))?;
    let reviews = observation::review::load_reviews(c).await?;
    Ok(tracking(item, &reviews))
}
/// Apply caller identity before filtering and pagination.
fn scoped_proposals<'a>(
    records: &'a [Proposal],
    origin: &str,
    status: Option<ProposalStatus>,
    kind: Option<ProposalKind>,
) -> Vec<&'a Proposal> {
    records
        .iter()
        .rev()
        .filter(|item| {
            item.origin == origin
                && item.status != ProposalStatus::Attested
                && status.is_none_or(|value| item.status == value)
                && kind.is_none_or(|value| item.input.kind == value)
        })
        .collect()
}
/// Lists sanitized human proposal status records owned by this active Gateway key.
pub(super) async fn list_for_origin(
    c: &Shared,
    origin: &str,
    offset: usize,
    limit: usize,
    status: Option<ProposalStatus>,
    kind: Option<ProposalKind>,
) -> Result<Value, ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let settings = c.gateway.settings.read().await;
    if !origin_can_execute(&settings, origin) {
        return Err(error(StatusCode::FORBIDDEN, "Origine Gateway inactive"));
    }
    let records = load(c, crate::security::session::now()).await?;
    let owned = scoped_proposals(&records, origin, status, kind);
    let reviews = observation::review::load_reviews(c).await?;
    let results: Vec<_> = owned
        .iter()
        .skip(offset)
        .take(limit)
        .map(|item| tracking(item, &reviews))
        .collect();
    Ok(
        json!({"proposals":results,"total":owned.len(),"offset":offset,
        "limit":limit,"hasMore":offset.saturating_add(results.len()) < owned.len(),
        "executionAllowed":false}),
    )
}
fn tracking(item: &Proposal, reviews: &observation::review::Reviews) -> Value {
    json!({"proposalId":item.id,"status":item.status,"createdAt":item.created_at,"expiresAt":item.expires_at,
        "execution":execution_state(item),"nextStep":next_step(item, crate::security::session::now()),
        "administratorReview":observation::review::project(item, reviews)})
}
/// Lists the durable inbox for an authenticated human.
pub(crate) async fn list(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let snapshot_at = crate::security::session::now();
    let records = load(&c, snapshot_at).await?;
    let reviews = observation::review::load_reviews(&c).await?;
    let tracking: serde_json::Map<String, Value> = records
        .iter()
        .map(|item| (item.id.clone(), tracking(item, &reviews)))
        .collect();
    Ok(Json(json!({
        "proposals": records.into_iter().rev().collect::<Vec<_>>(),
        "tracking":tracking, "snapshotAt":snapshot_at,
        "executionSupported": false, "humanSeerrDispatchSupported": true,
        "humanArrDispatchSupported": true,
        "gatewayExecutionSupported": false, "approvalDoesNotExecute": true,
        "assistantExecutionRequiresTrustedHumanChannel": true,
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Decision {
    status: ProposalStatus,
}
/// Records a terminal human decision without invoking any integration.
pub(crate) async fn decide(
    State(c): State<Shared>,
    Path(id): Path<String>,
    Json(input): Json<Decision>,
) -> Result<Json<Value>, ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let now = crate::security::session::now();
    let mut records = load(&c, now).await?;
    let item = records
        .iter_mut()
        .find(|item| item.id == id)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Proposition introuvable"))?;
    if item.input.kind == ProposalKind::PortainerRestart {
        return Err(portainer_review::retired());
    }
    if input.status == ProposalStatus::Approved {
        let settings = c.gateway.settings.read().await;
        if !origin_can_execute(&settings, &item.origin) {
            return Err(error(StatusCode::FORBIDDEN, "Origine Gateway inactive"));
        }
    }
    if !item.decide(input.status, now) {
        return Err(error(StatusCode::CONFLICT, "Décision impossible"));
    }
    let result = item.clone();
    file(&c).save(&records).await.map_err(|_| storage_error())?;
    Ok(Json(
        json!({"execution":execution_state(&result),"proposal":result,"executionAllowed":false}),
    ))
}
fn origin_can_execute(settings: &GatewaySettings, origin: &str) -> bool {
    settings.enabled
        && settings.keys.iter().any(|key| {
            key.id == origin && !key.revoked && key.scopes.iter().any(|s| s == "propose")
        })
}
fn overlap(a: &ProposalInput, b: &ProposalInput) -> bool {
    match (&a.seasons, &b.seasons) {
        (Some(left), Some(right)) => left.iter().any(|n| right.contains(n)),
        _ => true,
    }
}
/// An attempted dispatch is never replayed, including across Gateway origins.
fn prior_execution_exists(records: &[Proposal], id: &str, target: &ProposalTarget) -> bool {
    let current = records.iter().find(|r| r.id == id);
    records.iter().any(|other| {
        other.id != id
            && current.is_none_or(|item| {
                item.input.kind == other.input.kind && overlap(&item.input, &other.input)
            })
            && (other.execution_attempted_at.is_some() || other.execution_request_id.is_some())
            && other.input.target.as_ref() == Some(target)
            && !portainer_review::closed_before(other, current)
    })
}
#[path = "approval_attempt.rs"]
mod attempt;
#[path = "approval_observation.rs"]
pub(crate) mod observation;
#[path = "approval_release.rs"]
pub(crate) mod release;
pub(super) use attempt::{delegated_status, record_receipt, reserve_delegated};
use attempt::{reserve_attempt, validate_attempt_records};

#[path = "approval_seerr_dispatch.rs"]
mod seerr_dispatch;
pub(crate) use seerr_dispatch::execute_seerr;

#[path = "approval_next_step.rs"]
mod next_steps;
use next_steps::{arr_review_target, next_step, review_phase};

#[path = "approval_arr.rs"]
mod arr_preflight;
pub(super) use arr_preflight::review_options;
pub(crate) use arr_preflight::{execute_arr, preflight_arr, validate_arr_draft};
pub(super) use arr_preflight::{
    execute_delegated_film, validate_operation, ArrEvidence, FilmConfirmation,
};

#[path = "approval_portainer_review.rs"]
pub(super) mod portainer_review;

#[path = "approval_preflight.rs"]
mod preflight;
pub(crate) use preflight::preflight_seerr;

#[cfg(test)]
#[path = "approval_origin_tests.rs"]
mod origin_tests;

#[cfg(test)]
#[path = "approvals_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "approvals_arr_state_tests.rs"]
mod arr_state_tests;
