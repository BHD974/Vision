//! Explicit administrator-only, non-persistent restore drill.
use super::{authorized, conflict, invalid, journal, unavailable, Journal, Shared};
use crate::{
    storage::{recovery_bundle::admit_isolated_restore, recovery_transport::readback},
    ApiError,
};
use axum::{extract::State, http::HeaderMap, Json};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

const BUDGET_ENV: &str = "VISION_RECOVERY_RESTORE_BUDGET_MIB";
const MIB: usize = 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Request {
    request_id: String,
    confirm: bool,
}

struct CancelOnDrop(Arc<AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

pub(super) fn budget() -> Option<usize> {
    let mib: usize = std::env::var(BUDGET_ENV).ok()?.parse().ok()?;
    (64..=4096).contains(&mib).then_some(mib * MIB)
}

/// Runs a read-only drill for a verified durable backup; never restores live state.
pub(crate) async fn run(
    State(c): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<Request>,
) -> Result<Json<Value>, ApiError> {
    if !input.confirm || !journal::valid_id(&input.request_id, 32) {
        return Err(invalid());
    }
    let state = &c.gateway.recovery;
    if !state.enabled() || !authorized(&c, &headers).await {
        return Err(unavailable());
    }
    let budget = budget().ok_or_else(unavailable)?;
    let (job, permit) = {
        let _guard = state.lock.lock().await;
        let journal = Journal::load(&c).await.map_err(|_| unavailable())?;
        if journal.blocked() {
            return Err(conflict());
        }
        let job = journal
            .find(&input.request_id)
            .ok_or_else(conflict)?
            .clone();
        let permit = state
            .slot
            .clone()
            .try_acquire_owned()
            .map_err(|_| conflict())?;
        (job, permit)
    };
    let (repository, snapshot, sha256, size) = job.restore_binding().ok_or_else(conflict)?;
    let admission = admit_isolated_restore(size, budget).map_err(|_| unavailable())?;
    if !authorized(&c, &headers).await || !state.enabled() {
        return Err(unavailable());
    }
    let bytes = readback::read(job.destination(), repository, snapshot, sha256, size)
        .await
        .map_err(|_| unavailable())?;
    if !authorized(&c, &headers).await || !state.enabled() {
        return Err(unavailable());
    }
    let mut digest = [0_u8; 32];
    for (index, byte) in digest.iter_mut().enumerate() {
        *byte =
            u8::from_str_radix(&sha256[index * 2..index * 2 + 2], 16).map_err(|_| unavailable())?;
    }
    let key = c.access_token.clone();
    let sources = job.sources.clone();
    let reserve = admission.estimated_bytes();
    let cancelled = Arc::new(AtomicBool::new(false));
    let _cancel_on_drop = CancelOnDrop(cancelled.clone());
    let (result, _permit) = tokio::task::spawn_blocking(move || {
        let result =
            admission.validate_bound(&bytes, &digest, Some(&sources), key.as_deref(), cancelled);
        (result, permit)
    })
    .await
    .map_err(|_| unavailable())?;
    let evidence = result.map_err(|_| unavailable())?;
    if !authorized(&c, &headers).await || !state.enabled() {
        return Err(unavailable());
    }
    Ok(Json(json!({
        "requestId":job.id,"repositoryId":repository,"snapshotId":snapshot,
        "estimatedWorkingBytes":reserve,"evidence":evidence,"persistentRestore":false
    })))
}
