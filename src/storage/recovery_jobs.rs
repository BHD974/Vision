//! Explicit admin-only recovery jobs. No scheduler or automatic retries.
use super::{
    recovery::{valid_selection, Source},
    recovery_bundle::prepare_bundle,
    recovery_transport::{probe_repository, ready, send_package, Destination, Receipt},
};
use crate::{error, models::Shared, security::session, ApiError};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore};

#[path = "recovery_journal.rs"]
mod journal;
use journal::{CloseReason, Job, Journal, Phase, MAX_JOBS};

#[path = "recovery_reconciliation.rs"]
mod reconciliation;
pub(crate) use reconciliation::{close, reconcile};

#[path = "recovery_retention.rs"]
mod retention;
pub(crate) use retention::preview as retention_preview;

#[path = "recovery_drill.rs"]
mod drill;
pub(crate) use drill::run as restore_drill;

/// Single active attempt per Vision process; durable history survives restart.
pub(crate) struct JobState {
    enabled: AtomicBool,
    lock: Mutex<()>,
    slot: Arc<Semaphore>,
}

impl Default for JobState {
    fn default() -> Self {
        Self {
            enabled: AtomicBool::new(false),
            lock: Mutex::new(()),
            slot: Arc::new(Semaphore::new(1)),
        }
    }
}

impl JobState {
    /// Called only from explicit deployment configuration.
    pub(crate) fn enable(&self) {
        self.enabled.store(true, Ordering::Release);
    }

    fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    fn idle(&self) -> bool {
        self.slot.available_permits() != 0
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Request {
    request_id: String,
    sources: Vec<Source>,
    confirm: bool,
    #[serde(default)]
    destination: Destination,
    expected_repository_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProbeRequest {
    destination: Destination,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct ReconcileRequest {
    request_id: String,
    snapshot_id: Option<String>,
    confirm: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct CloseRequest {
    request_id: String,
    reason: CloseReason,
    confirm: bool,
}

fn unavailable() -> ApiError {
    error(StatusCode::SERVICE_UNAVAILABLE, "Sauvegarde indisponible")
}

fn conflict() -> ApiError {
    error(StatusCode::CONFLICT, "Sauvegarde en cours ou à réconcilier")
}

fn invalid() -> ApiError {
    error(StatusCode::BAD_REQUEST, "Demande de sauvegarde invalide")
}

async fn authorized(c: &Shared, headers: &HeaderMap) -> bool {
    c.admin
        .read()
        .await
        .as_ref()
        .is_some_and(|admin| session::session_ok(headers, c, admin))
}

/// Reports persisted job evidence, not archive contents. No writes on GET.
pub(crate) async fn status(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let state = &c.gateway.recovery;
    let _guard = state.lock.lock().await;
    let mut journal = Journal::load(&c).await.map_err(|_| unavailable())?;
    if state.idle() {
        journal.interrupted();
    }
    let destinations: Vec<_> = Destination::ALL
        .into_iter()
        .map(|destination| {
            json!({
                "id":destination,"type":destination,
                "runnerAvailable":state.enabled() && ready(destination),
                "repositoryVerified":false,"repositoryStatus":"unknown"
            })
        })
        .collect();
    let restore_budget = drill::budget().filter(|_| state.enabled());
    let drill_eligible_ids: Vec<_> = journal
        .jobs
        .iter()
        .filter(|job| {
            job.restore_binding().is_some_and(|(_, _, _, bytes)| {
                restore_budget.is_some_and(|budget| {
                    super::recovery_bundle::admit_isolated_restore(bytes, budget).is_ok()
                })
            })
        })
        .map(|job| &job.id)
        .collect();
    Ok(Json(json!({
        "restoreDrillEnabled":restore_budget.is_some(),
        "restoreDrillEligibleIds":drill_eligible_ids,
        "executionEnabled":state.enabled(),
        "runnerAvailable":state.enabled() && ready(Destination::Local),
        "destinations":destinations,
        "reconciliationRequired":journal.reconciliation_required(),
        "jobActive":!state.idle(),
        "journalCapacity":MAX_JOBS,
        "journalUsed":journal.jobs.len(),
        "journalFull":journal.full(),
        "jobs":journal.jobs,
        "liveRestoreAllowed":false
    })))
}

/// Authenticates the selected repository on explicit administrator request.
pub(crate) async fn probe(
    State(c): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<ProbeRequest>,
) -> Result<Json<Value>, ApiError> {
    let state = &c.gateway.recovery;
    if !state.enabled() || !ready(input.destination) || !authorized(&c, &headers).await {
        return Err(unavailable());
    }
    let _permit = state
        .slot
        .clone()
        .try_acquire_owned()
        .map_err(|_| conflict())?;
    let identity = probe_repository(input.destination)
        .await
        .map_err(|_| unavailable())?;
    if !state.enabled() || !authorized(&c, &headers).await {
        return Err(unavailable());
    }
    Ok(Json(json!({
        "destination":input.destination,
        "repositoryVerified":true,
        "identity":identity,
        "backupCreated":false
    })))
}

/// Reserves an explicit idempotent administrator request before starting work.
pub(crate) async fn start(
    State(c): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<Request>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    if !input.confirm
        || !journal::valid_id(&input.request_id, 32)
        || !valid_selection(&input.sources)
        || input
            .expected_repository_id
            .as_ref()
            .is_some_and(|id| !journal::valid_id(id, 64))
    {
        return Err(invalid());
    }
    if !authorized(&c, &headers).await {
        return Err(error(
            StatusCode::UNAUTHORIZED,
            "Connexion administrateur requise",
        ));
    }
    let state = &c.gateway.recovery;
    let _guard = state.lock.lock().await;
    let mut journal = Journal::load(&c).await.map_err(|_| unavailable())?;
    if state.idle() && journal.interrupted() {
        journal.save(&c).await.map_err(|_| unavailable())?;
    }
    if let Some(job) = journal.find(&input.request_id) {
        if job.sources != input.sources
            || job.destination() != input.destination
            || job.expected_repository_id != input.expected_repository_id
        {
            return Err(conflict());
        }
        return Ok((StatusCode::OK, Json(json!(job))));
    }
    if journal.blocked() || journal.full() {
        return Err(conflict());
    }
    if !state.enabled() || !ready(input.destination) {
        return Err(unavailable());
    }
    let expected = input.expected_repository_id.ok_or_else(invalid)?;
    let permit = state
        .slot
        .clone()
        .try_acquire_owned()
        .map_err(|_| conflict())?;
    let job = Job::new(
        input.request_id,
        input.sources,
        input.destination,
        Some(expected),
    );
    journal.jobs.push(job.clone());
    journal.save(&c).await.map_err(|_| unavailable())?;
    let accepted = json!(job);
    tokio::spawn(run(c.clone(), headers, job, permit));
    Ok((StatusCode::ACCEPTED, Json(accepted)))
}

async fn transition(
    c: &Shared,
    id: &str,
    expected: Phase,
    next: Phase,
    receipt: Option<Receipt>,
) -> std::io::Result<()> {
    let _guard = c.gateway.recovery.lock.lock().await;
    let mut journal = Journal::load(c).await?;
    journal.transition(id, expected, next, receipt)?;
    journal.save(c).await
}

async fn begin_transfer(
    c: &Shared,
    id: &str,
    sha256: String,
    bytes: usize,
    repository_id: String,
) -> std::io::Result<()> {
    let _guard = c.gateway.recovery.lock.lock().await;
    let mut journal = Journal::load(c).await?;
    journal.begin_transfer(id, sha256, bytes, repository_id)?;
    journal.save(c).await
}

async fn run(c: Shared, headers: HeaderMap, job: Job, _permit: OwnedSemaphorePermit) {
    let package = prepare_bundle(&c, &job.sources, Arc::new(AtomicBool::new(false))).await;
    let Ok(package) = package else {
        let _ = transition(&c, &job.id, Phase::Accepted, Phase::Failed, None).await;
        return;
    };
    if !c.gateway.recovery.enabled() || !authorized(&c, &headers).await || !ready(job.destination())
    {
        let _ = transition(&c, &job.id, Phase::Accepted, Phase::Failed, None).await;
        return;
    }
    let Ok(identity) = probe_repository(job.destination()).await else {
        let _ = transition(&c, &job.id, Phase::Accepted, Phase::Failed, None).await;
        return;
    };
    if job.expected_repository_id.as_deref() != Some(identity.id())
        || !authorized(&c, &headers).await
        || !c.gateway.recovery.enabled()
    {
        let _ = transition(&c, &job.id, Phase::Accepted, Phase::Failed, None).await;
        return;
    }
    // A durable pre-dispatch transition is required even if saving later fails.
    if begin_transfer(
        &c,
        &job.id,
        crate::security::crypto::lower_hex(&package.digest()),
        package.bytes().len(),
        identity.id().to_owned(),
    )
    .await
    .is_err()
    {
        return;
    }
    // Revalidate after the durable transition; no credential is persisted.
    if !authorized(&c, &headers).await || !c.gateway.recovery.enabled() {
        let _ = transition(&c, &job.id, Phase::Transferring, Phase::Uncertain, None).await;
        return;
    }
    let (phase, receipt) =
        match send_package(job.destination(), &package, identity.id(), &job.id).await {
            Ok(receipt) => (Phase::Verified, Some(receipt)),
            Err(_) => (Phase::Uncertain, None),
        };
    let _ = transition(&c, &job.id, Phase::Transferring, phase, receipt).await;
}

#[cfg(test)]
#[path = "recovery_jobs_tests.rs"]
mod tests;
