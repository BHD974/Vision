//! Explicit administrator closure after a fresh bound read; no restart.
use super::*;

async fn snapshot(c: &Shared, id: &str) -> Result<(Proposal, Prepared), ApiError> {
    let item = {
        let _guard = c.gateway.approval_lock.lock().await;
        load(c, crate::security::session::now())
            .await?
            .into_iter()
            .find(|item| item.id == id && item.execution_attempted_at.is_some())
            .filter(|item| valid_record(item) && !resolved(item))
            .ok_or_else(conflict)?
    };
    let record = item.portainer_record.as_ref().ok_or_else(conflict)?;
    let target = item.input.target.as_ref().ok_or_else(conflict)?;
    let id = target.portainer_id().ok_or_else(conflict)?;
    let prepared = if item.status == ProposalStatus::Attested {
        let action = delegated::action(&item).ok_or_else(conflict)?;
        approved_restart::prepare_for(c, target.external_id, id, Some(action)).await?
    } else {
        approved_restart::prepare(c, target.external_id, id).await?
    };
    if record.binding != prepared.binding {
        return Err(conflict());
    }
    Ok((item, prepared))
}

async fn review(
    c: &Shared,
    id: &str,
    confirmed: Option<Confirmation>,
) -> Result<Json<Value>, ApiError> {
    let _operation = c.gateway.portainer_permit()?;
    let (item, prepared) = snapshot(c, id).await?;
    let review_ref = reference(&item, &prepared);
    let _guard = c.gateway.approval_lock.lock().await;
    let mut records = load(c, crate::security::session::now()).await?;
    if !prepared.still_current(c).await {
        return Err(conflict());
    }
    let current = records
        .iter_mut()
        .find(|current| **current == item)
        .ok_or_else(conflict)?;
    if let Some(input) = confirmed {
        if !input.confirm || input.review_ref != review_ref {
            return Err(conflict());
        }
        let start = delegated::action(current)
            == Some(crate::app::diagnostics::portainer::Action::Start)
            && current.status == ProposalStatus::Attested;
        let record = current.portainer_record.as_mut().ok_or_else(conflict)?;
        let started_at = match prepared.view["startedAt"].as_str() {
            Some(stamp) => stamp,
            None if start
                && record.baseline_started_at.is_none()
                && prepared.view["neverStarted"] == true =>
            {
                NEVER_STARTED_STAMP
            }
            None => return Err(conflict()),
        };
        record.resolution = Some(PortainerResolution {
            reviewed_at: crate::security::session::now(),
            started_at: started_at.to_owned(),
            health: prepared.view["container"]["health"]
                .as_str()
                .ok_or_else(conflict)?
                .to_owned(),
        });
    }
    let output = json!({
        "proposalId":id,"reviewRef":review_ref,"observation":prepared.view,
        "resolved":resolved(current),"execution":execution_state(current),
        "restartObserved":restart_observed(current),"causationVerified":false,
        "restartOutcomeVerified":false,"retryAllowed":false,"executionAllowed":false
    });
    if resolved(current) {
        validate_attempt_records(&records)?;
        file(c).save(&records).await.map_err(|_| storage_error())?;
    }
    Ok(Json(output))
}

pub(super) async fn inspect(
    State(c): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    review(&c, &id, None).await
}

pub(super) async fn confirm(
    State(c): State<Shared>,
    Path(id): Path<String>,
    Json(input): Json<Confirmation>,
) -> Result<Json<Value>, ApiError> {
    review(&c, &id, Some(input)).await
}
