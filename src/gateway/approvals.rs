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
    for item in &mut records {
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

/// Duplicate detection treats a caller-provided catalogue ID as an identity clue,
/// not as a verified title or proof that the action is executable.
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
    match (&item.input.target, &input.target) {
        (Some(existing), Some(proposed)) => existing == proposed,
        (None, None) => {
            normalized_title_key(&item.input.title) == normalized_title_key(&input.title)
        }
        _ => false,
    }
}

/// A human decision is distinct from an authorized service dispatch.
fn review_phase(item: &Proposal, now: u64) -> &'static str {
    if item.execution_request_id.is_some() {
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

/// Stable assistant-facing execution contract: human review is not an action dispatch.
fn execution_state(item: &Proposal) -> Value {
    json!({
        "state": if item.execution_request_id.is_some() { "submitted" } else if item.execution_attempted_at.is_some() { "outcome_unknown" } else { "not_executed" },
        "reviewPhase": review_phase(item, crate::security::session::now()),
        "executionAllowed": false,
        "executionAttempted": item.execution_attempted_at.is_some(),
        "requestId": item.execution_request_id,
        "requiresSeparateExecutionAuthorization": true,
        "humanDecision": item.status,
        "hasFreshApprovedTarget": item.execution_target(crate::security::session::now()).is_some() || arr_review_target(item, crate::security::session::now()).is_some(),
        "actionKind": item.input.kind,
        "target": item.input.target,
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
    let input = input
        .normalize()
        .ok_or_else(|| error(StatusCode::BAD_REQUEST, "Proposition invalide"))?;
    let _guard = c.gateway.approval_lock.lock().await;
    // A queued proposal must not survive revocation while waiting for the inbox.
    let settings = c.gateway.settings.read().await;
    if !origin_can_execute(&settings, &origin.0) {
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
    OsRng.fill_bytes(&mut random);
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
    };
    records.push(item.clone());
    file(&c).save(&records).await.map_err(|_| storage_error())?;
    drop(settings);
    Ok(Json(
        json!({"execution":execution_state(&item),"proposal":item,"executionAllowed":false}),
    ))
}

/// Read-only status scoped to the exact key that created the proposal.
/// Never exposes other Gateway origins or enables decision/dispatch.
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
        .find(|item| item.id == id && item.origin == origin)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Proposition introuvable"))?;
    Ok(json!({"proposalId":item.id,"status":item.status,
        "createdAt":item.created_at,"expiresAt":item.expires_at,
        "execution":execution_state(item),
        "nextStep":next_step(item, crate::security::session::now())}))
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
                && status.is_none_or(|value| item.status == value)
                && kind.is_none_or(|value| item.input.kind == value)
        })
        .collect()
}

/// Lists only sanitized status records owned by this active Gateway key.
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
    let results: Vec<_> = owned
        .iter()
        .skip(offset)
        .take(limit)
        .map(|item| {
            json!({"proposalId":item.id, "status":item.status,
            "createdAt":item.created_at, "expiresAt":item.expires_at,
            "execution":execution_state(item),
            "nextStep":next_step(item, crate::security::session::now())})
        })
        .collect();
    Ok(
        json!({"proposals":results,"total":owned.len(),"offset":offset,
        "limit":limit,"hasMore":offset.saturating_add(results.len()) < owned.len(),
        "executionAllowed":false}),
    )
}

/// Lists the durable inbox for an authenticated human.
pub(crate) async fn list(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let records = load(&c, crate::security::session::now()).await?;
    Ok(Json(json!({
        "proposals": records.into_iter().rev().collect::<Vec<_>>(),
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

/// An attempted dispatch is never replayed, including across Gateway origins.
fn prior_execution_exists(records: &[Proposal], id: &str, target: &ProposalTarget) -> bool {
    records.iter().any(|other| {
        other.id != id
            && (other.execution_attempted_at.is_some() || other.execution_request_id.is_some())
            && other.input.target.as_ref() == Some(target)
    })
}

#[path = "approval_seerr_dispatch.rs"]
mod seerr_dispatch;
pub(crate) use seerr_dispatch::execute_seerr;

#[path = "approval_next_step.rs"]
mod next_steps;
use next_steps::{arr_review_target, next_step};

#[path = "approval_arr.rs"]
mod arr_preflight;
pub(crate) use arr_preflight::{execute_arr, preflight_arr, validate_arr_draft};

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
