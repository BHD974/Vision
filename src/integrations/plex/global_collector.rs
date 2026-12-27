//! Administrator-controlled, resumable Plex traversal.
use super::*;
use crate::security::session::{error, now, ApiError};
use crate::storage::json_file::JsonFile;
use axum::{extract::State, http::StatusCode, Json};

const POLL: u64 = 5;
const MAX_INTERVAL: u64 = 3600;
const MIN_BACKOFF: u64 = 60;
const MAX_FAILURES: u32 = 6;

pub(super) struct Pass {
    pub(super) revision: u64,
    pub(super) time: u64,
    pages: usize,
}

pub(super) fn budget(args: &query::Args, scan: &Scan) -> usize {
    if let Some(pass) = &args.worker {
        return pass.pages;
    }
    if scan
        .tasks
        .iter()
        .any(|task| task.cursor.total.is_some_and(|n| n >= LARGE_SOURCE_ROWS))
    {
        LARGE_PASS_STEPS
    } else {
        STEPS
    }
}

pub(super) fn throttled(result: &mut Value, throttle: Option<Value>) {
    if let Some(detail) = throttle {
        result["rateLimited"] = json!(true);
        result["retryAfter"] = detail["retryAfter"].clone();
        result["manualRetry"] = detail["manualRetry"].clone();
    }
}

pub(super) fn metrics(
    result: &mut Value,
    requests: usize,
    budget: usize,
    throttle: Option<Value>,
) -> Option<Value> {
    if result["scope"] != "global" {
        return None;
    }
    result["pageRequests"] = json!(requests);
    result["pageBudget"] = json!(budget);
    throttle
}

/// Retains provider throttling if a local diagnostics write cannot be committed.
pub(super) fn interrupted_throttle(throttle: Option<Value>) -> Value {
    let mut result = unavailable("indexUnavailable");
    throttled(&mut result, throttle);
    result
}

pub(super) fn failure(e: ApiError, reason: &str) -> Value {
    let mut result = unavailable(reason);
    if e.0 == StatusCode::TOO_MANY_REQUESTS {
        let (_, Json(detail)) = e;
        throttled(&mut result, Some(detail));
    }
    result
}

pub(super) async fn finish(
    db: Connection,
    args: query::Args,
    account: Option<String>,
    scan: Scan,
    interrupted: bool,
) -> Option<Value> {
    if args.worker.is_none() {
        let read = move |db: &mut Connection| query::result(db, args, account, scan, interrupted);
        return Some(database(db, read).await?.1);
    }
    let complete = scan.tasks.is_empty() && !scan.uncertain && scan.skipped == 0;
    let mut result = json!({
        "scope":"global","interrupted":interrupted,"startedAtUnix":scan.started,
        "lastPageAtUnix":scan.updated,"observedHistoryRows":scan.events,
        "observedCatalogueRows":scan.titles,
        "coverage":if complete {"availablePagesScanned"} else {"partial"}
    });
    coverage::annotate(&mut result, &scan, false);
    Some(result)
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Phase {
    #[default]
    Disabled,
    Scheduled,
    Running,
    Backoff,
    Paused,
    Cancelled,
    Finished,
    Failed,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Schedule {
    phase: Phase,
    scope: Option<String>,
    machine: Option<String>,
    interval_seconds: u64,
    pages: usize,
    next: u64,
    failures: u32,
    last_success: Option<u64>,
    last_error: Option<String>,
    progress: Value,
}

impl Schedule {
    fn active(&self) -> bool {
        matches!(
            self.phase,
            Phase::Scheduled | Phase::Running | Phase::Backoff | Phase::Finished
        )
    }

    fn view(&self) -> Value {
        json!({
            "phase":self.phase,"intervalSeconds":self.interval_seconds,"pages":self.pages,
            "nextAtUnix":self.active().then_some(self.next),"lastSuccessAtUnix":self.last_success,
            "lastError":self.last_error,"progress":self.progress,"failures":self.failures
        })
    }

    fn record_late_throttle(&mut self, data: &Value, time: u64) {
        let phase = self.phase;
        let active = self.active();
        let next = self.next;
        // Keep only the provider restriction, never stale progress or a stopped phase change.
        self.record(
            json!({"rateLimited":true,"retryAfter":data["retryAfter"],"manualRetry":data["manualRetry"]}),
            time,
        );
        self.next = self.next.max(next);
        if !active {
            self.phase = phase;
        }
    }

    fn record(&mut self, data: Value, time: u64) {
        let limited = data["rateLimited"] == true;
        let failed = limited || data["interrupted"] == true || data["reason"].is_string();
        let finished = data["scanTraversalFinished"] == true;
        if failed {
            self.failures = self.failures.saturating_add(1);
            let delay = MIN_BACKOFF * (1 << self.failures.min(MAX_FAILURES).saturating_sub(1));
            let retry = data["retryAfter"].as_u64().unwrap_or_default();
            self.next = time.saturating_add(delay.max(retry).max(self.interval_seconds));
            self.phase = if self.failures >= MAX_FAILURES || data["manualRetry"] == true {
                Phase::Failed
            } else {
                Phase::Backoff
            };
            let reason = data["reason"].as_str().unwrap_or("sourceInterrupted");
            self.last_error = Some(if limited { "rateLimited" } else { reason }.into());
        } else {
            self.failures = 0;
            self.last_error = None;
            self.last_success = Some(time);
            self.next = time.saturating_add(self.interval_seconds);
            self.phase = if finished {
                Phase::Finished
            } else {
                Phase::Scheduled
            };
        }
        if data["sourceCoverage"].is_array() {
            self.progress = data;
        }
    }
}

fn file(c: &Shared) -> JsonFile<Schedule> {
    JsonFile::new(c.plex_file.with_file_name("plex-global-schedule.json"))
}

fn storage_error(_: std::io::Error) -> ApiError {
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Planification indisponible",
    )
}

/// Disables the old plan before replacing Plex settings, preserving indexed evidence.
/// The caller holds the schedule lock; settings replacement also holds the settings write lock.
pub(crate) async fn invalidate_locked(c: &Shared) -> Result<(), ApiError> {
    file(c)
        .save(&Schedule::default())
        .await
        .map_err(storage_error)?;
    c.gateway.playback_revision.fetch_add(1, Ordering::SeqCst);
    Ok(())
}

async fn scope(c: &Shared) -> Option<String> {
    let guard = c.plex.read().await;
    let settings = guard.as_ref()?;
    let source = format!("{}\0{}", settings.url, settings.api_key);
    Some(digest_token(&source))
}

fn valid(seconds: u64, pages: usize) -> bool {
    (POLL..=MAX_INTERVAL).contains(&seconds) && (1..=LARGE_PASS_STEPS).contains(&pages)
}

async fn load(c: &Shared) -> Result<Schedule, ApiError> {
    let plan = file(c).load_or_default().await.map_err(storage_error)?;
    if plan.scope != scope(c).await || (plan.machine.is_none() && !plan.progress.is_null()) {
        return Ok(Schedule::default());
    }
    if plan.active() && !valid(plan.interval_seconds, plan.pages) {
        return Err(error(StatusCode::CONFLICT, "Planification invalide"));
    }
    Ok(plan)
}

/// Returns only local scheduler diagnostics to the protected admin router.
pub(crate) async fn status(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let _guard = c.gateway.playback_schedule.lock().await;
    Ok(Json(load(&c).await?.view()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Command {
    Start {
        #[serde(rename = "intervalSeconds")]
        interval_seconds: u64,
        pages: usize,
    },
    Pause,
    Resume,
    Cancel,
}

/// Updates the durable plan without deleting indexed evidence.
pub(crate) async fn configure(
    State(c): State<Shared>,
    Json(command): Json<Command>,
) -> Result<Json<Value>, ApiError> {
    let _guard = c.gateway.playback_schedule.lock().await;
    let mut plan = load(&c).await?;
    let invalid = || error(StatusCode::BAD_REQUEST, "Commande de collecte invalide");
    match command {
        Command::Start {
            interval_seconds,
            pages,
        } => {
            if !valid(interval_seconds, pages) {
                return Err(invalid());
            }
            if plan.active() {
                return Ok(Json(plan.view()));
            }
            plan.scope = Some(scope(&c).await.ok_or_else(invalid)?);
            plan.interval_seconds = interval_seconds;
            plan.pages = pages;
            plan.failures = 0;
            plan.phase = Phase::Scheduled;
        }
        Command::Resume if matches!(plan.phase, Phase::Paused | Phase::Failed) => {
            plan.failures = 0;
            plan.phase = Phase::Scheduled;
        }
        Command::Pause if plan.active() => plan.phase = Phase::Paused,
        Command::Cancel if plan.active() || plan.phase == Phase::Paused => {
            plan.phase = Phase::Cancelled;
        }
        Command::Cancel | Command::Pause | Command::Resume => return Err(invalid()),
    }
    file(&c).save(&plan).await.map_err(storage_error)?;
    c.gateway.playback_revision.fetch_add(1, Ordering::SeqCst);
    Ok(Json(plan.view()))
}

pub(super) async fn tick(c: &Shared, time: u64) -> Result<(), ApiError> {
    let (pass, pass_scope) = {
        let _guard = c.gateway.playback_schedule.lock().await;
        let revision = c.gateway.playback_revision.load(Ordering::SeqCst);
        let mut plan = load(c).await?;
        if !plan.active() || plan.next > time {
            return Ok(());
        }
        // Persist a lease before I/O so a crash cannot cause a retry loop.
        plan.phase = Phase::Running;
        plan.next = time.saturating_add(PASS.as_secs() + plan.interval_seconds);
        file(c).save(&plan).await.map_err(storage_error)?;
        (
            Pass {
                revision,
                time,
                pages: plan.pages,
            },
            plan.scope,
        )
    };
    let revision = pass.revision;
    let Some(mut args) = query::parse(json!({}), false) else {
        return Err(error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Collecte invalide",
        ));
    };
    args.worker = Some(pass);
    let data = run(c, args)
        .await
        .unwrap_or_else(|| unavailable("indexUnavailable"));
    let _guard = c.gateway.playback_schedule.lock().await;
    let mut plan = load(c).await?;
    let current = c.gateway.playback_revision.load(Ordering::SeqCst);
    if current == revision && plan.phase == Phase::Running {
        plan.record(data, now().max(time));
    } else if data["rateLimited"] == true && pass_scope.is_some() && plan.scope == pass_scope {
        plan.record_late_throttle(&data, now().max(time));
    } else {
        return Ok(());
    }
    file(c).save(&plan).await.map_err(storage_error)?;
    Ok(())
}

/// Polls the local plan only. No configured plan means no network activity.
pub(crate) async fn start(c: Shared) {
    loop {
        if tick(&c, now()).await.is_err() {
            tracing::warn!("Global playback schedule unavailable");
            tokio::time::sleep(Duration::from_secs(MIN_BACKOFF)).await;
        }
        tokio::time::sleep(Duration::from_secs(POLL)).await;
    }
}

/// Keeps assistant requests read-only even for legacy advance=true clients.
pub(crate) async fn indexed(c: Shared, mut input: Value, personal: bool) -> Option<Value> {
    let args = query::parse(input.clone(), personal)?;
    if args.restart_scan || args.refresh {
        return None;
    }
    let Ok(plan) = load(&c).await else {
        return Some(unavailable("scheduleUnavailable"));
    };
    if plan.last_error.as_deref() == Some("rateLimited") && plan.next > now() {
        return Some(unavailable("rateLimited"));
    }
    input["advance"] = json!(false);
    report(c, input, personal).await
}

#[path = "global_collector_binding.rs"]
mod binding;
pub(super) use binding::bind_machine;
#[cfg(target_os = "linux")]
pub(super) use binding::recovery_binding;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_respects_provider_delay_and_bounds_automatic_retries() {
        let mut plan = Schedule::default();
        plan.record(json!({"rateLimited":true,"retryAfter":900}), 100);
        assert_eq!(plan.next, 1000);
        assert!(plan.phase == Phase::Backoff);
        for _ in 1..MAX_FAILURES {
            plan.record(unavailable("plexUnavailable"), plan.next);
        }
        assert!(plan.phase == Phase::Failed);
        assert!(!plan.active());
        assert!(!valid(0, 1));
        assert!(!valid(5, 0));
        assert!(!valid(5, LARGE_PASS_STEPS + 1));
    }
}

#[cfg(test)]
#[path = "global_collector_tests.rs"]
mod concurrency_tests;

#[cfg(test)]
#[path = "global_reconcile_tests.rs"]
mod reconcile_tests;
