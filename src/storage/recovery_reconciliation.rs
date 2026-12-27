//! Administrator reconciliation and non-destructive administrative closure.
use super::{
    authorized, conflict, invalid, journal, unavailable, CloseRequest, Journal, Phase,
    ReconcileRequest, Shared,
};
use crate::storage::recovery_transport::{discover_snapshot, ready, verify_snapshot};
use crate::ApiError;
use axum::{extract::State, http::HeaderMap, Json};
use serde_json::{json, Value};

/// Reconciles an uncertain job only with exact independently read snapshot evidence.
pub(crate) async fn reconcile(
    State(c): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<ReconcileRequest>,
) -> Result<Json<Value>, ApiError> {
    if !input.confirm
        || !journal::valid_id(&input.request_id, 32)
        || input
            .snapshot_id
            .as_ref()
            .is_some_and(|id| !journal::valid_id(id, 64))
    {
        return Err(invalid());
    }
    let state = &c.gateway.recovery;
    if !state.enabled() || !authorized(&c, &headers).await {
        return Err(unavailable());
    }
    let (job, _permit) = {
        let _guard = state.lock.lock().await;
        let mut journal = Journal::load(&c).await.map_err(|_| unavailable())?;
        if !state.idle() {
            return Err(conflict());
        }
        if journal.interrupted() {
            journal.save(&c).await.map_err(|_| unavailable())?;
        }
        let job = journal
            .find(&input.request_id)
            .ok_or_else(conflict)?
            .clone();
        if job.reconciliation_binding().is_none() {
            return Err(conflict());
        }
        let permit = state
            .slot
            .clone()
            .try_acquire_owned()
            .map_err(|_| conflict())?;
        (job, permit)
    };
    let destination = job.destination();
    if !ready(destination) {
        return Err(unavailable());
    }
    let (repository, digest, bytes) = job.reconciliation_binding().ok_or_else(conflict)?;
    let snapshot_id = match input.snapshot_id {
        Some(id) => id,
        None => {
            if !job.request_tagged() {
                return Err(conflict());
            }
            let discovery = discover_snapshot(destination, repository, &job.id)
                .await
                .map_err(|_| unavailable())?;
            if !state.enabled() || !authorized(&c, &headers).await {
                return Err(unavailable());
            }
            match discovery.snapshot_id.clone() {
                Some(id) => id,
                None => return Ok(Json(json!({"discovery":discovery,"job":job}))),
            }
        }
    };
    let receipt = verify_snapshot(destination, repository, &snapshot_id, digest, bytes)
        .await
        .map_err(|_| unavailable())?;
    let _guard = state.lock.lock().await;
    if !state.enabled() || !authorized(&c, &headers).await {
        return Err(unavailable());
    }
    let mut journal = Journal::load(&c).await.map_err(|_| unavailable())?;
    journal
        .transition(&job.id, Phase::Uncertain, Phase::Verified, Some(receipt))
        .map_err(|_| conflict())?;
    journal.save(&c).await.map_err(|_| unavailable())?;
    Ok(Json(json!(journal.find(&job.id).ok_or_else(conflict)?)))
}

/// Records an explicit local administrative closure; never contacts Restic.
pub(crate) async fn close(
    State(c): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<CloseRequest>,
) -> Result<Json<Value>, ApiError> {
    if !input.confirm || !journal::valid_id(&input.request_id, 32) {
        return Err(invalid());
    }
    let state = &c.gateway.recovery;
    let _guard = state.lock.lock().await;
    if !state.enabled() || !authorized(&c, &headers).await {
        return Err(unavailable());
    }
    let _permit = state
        .slot
        .clone()
        .try_acquire_owned()
        .map_err(|_| conflict())?;
    let mut journal = Journal::load(&c).await.map_err(|_| unavailable())?;
    journal.interrupted();
    journal
        .close(&input.request_id, input.reason)
        .map_err(|_| conflict())?;
    if !authorized(&c, &headers).await {
        return Err(unavailable());
    }
    journal.save(&c).await.map_err(|_| unavailable())?;
    Ok(Json(json!(journal
        .find(&input.request_id)
        .ok_or_else(conflict)?)))
}
