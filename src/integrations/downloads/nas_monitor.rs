//! Opt-in, local-only NAS capacity schedule with connection revision binding.
use super::{download_station, remote::SettingsFile, truenas, unraid};
use crate::{error, storage::json_file::JsonFile, ApiError, Shared};
use axum::{extract::State, http::StatusCode, routing::get, Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::Duration;

const MIN_INTERVAL: u64 = 300;
const MAX_INTERVAL: u64 = 86_400;
const DEFAULT_INTERVAL: u64 = 900;
const DEFAULT_THRESHOLD: u64 = 10;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct AlertPolicy {
    enabled: bool,
    threshold_percent: u64,
}

impl Default for AlertPolicy {
    fn default() -> Self {
        Self {
            enabled: false,
            threshold_percent: DEFAULT_THRESHOLD,
        }
    }
}

impl AlertPolicy {
    fn valid(self) -> bool {
        (1..=99).contains(&self.threshold_percent)
    }
}

#[path = "nas_capacity_alerts.rs"]
mod alerts;
pub(crate) use alerts::{capacity_evidence, CapacityEvidence};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Input {
    dsm: bool,
    unraid: bool,
    #[serde(default)]
    truenas: bool,
    interval_seconds: u64,
    #[serde(default)]
    alerts: Option<AlertPolicy>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Slot {
    binding: Option<String>,
    next_due: u64,
    last_attempt: Option<u64>,
    report: Option<Value>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Plan {
    revision: u64,
    interval_seconds: u64,
    #[serde(default)]
    alerts: AlertPolicy,
    dsm: Slot,
    unraid: Slot,
    #[serde(default)]
    truenas: Slot,
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            revision: 0,
            interval_seconds: DEFAULT_INTERVAL,
            alerts: AlertPolicy::default(),
            dsm: Slot::default(),
            unraid: Slot::default(),
            truenas: Slot::default(),
        }
    }
}

#[derive(Clone, Copy)]
enum Source {
    Dsm,
    Unraid,
    Truenas,
}

impl Source {
    const ALL: [Self; 3] = [Self::Dsm, Self::Unraid, Self::Truenas];

    fn settings(self) -> &'static SettingsFile {
        match self {
            Self::Dsm => &download_station::DSM_SETTINGS,
            Self::Unraid => &unraid::SETTINGS,
            Self::Truenas => &truenas::SETTINGS,
        }
    }

    fn slot(self, plan: &mut Plan) -> &mut Slot {
        match self {
            Self::Dsm => &mut plan.dsm,
            Self::Unraid => &mut plan.unraid,
            Self::Truenas => &mut plan.truenas,
        }
    }
}

fn file(c: &Shared) -> JsonFile<Plan> {
    JsonFile::new(c.file.with_file_name("nas-monitoring.json"))
}

fn unavailable() -> ApiError {
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Planification NAS indisponible",
    )
}

async fn load(c: &Shared) -> Result<Plan, ApiError> {
    let plan = file(c).load_or_default().await.map_err(|_| unavailable())?;
    if !(MIN_INTERVAL..=MAX_INTERVAL).contains(&plan.interval_seconds) || !plan.alerts.valid() {
        return Err(unavailable());
    }
    Ok(plan)
}

async fn binding(c: &Shared, settings: &SettingsFile) -> Result<Option<String>, ApiError> {
    match tokio::fs::read(c.file.with_file_name(settings.filename)).await {
        Ok(bytes) => {
            let digest = Sha256::digest(bytes);
            Ok(Some(crate::security::crypto::lower_hex(&digest)))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(unavailable()),
    }
}

// Compares encrypted settings revisions without exposing the binding.
async fn matches_binding(
    c: &Shared,
    settings: &SettingsFile,
    expected: &str,
) -> Result<bool, ApiError> {
    Ok(binding(c, settings).await?.as_deref() == Some(expected))
}

/// Rechecks the scheduled consent after provider admission and before network access.
pub(crate) async fn admitted(
    c: &Shared,
    settings: &SettingsFile,
    revision: u64,
    expected: &str,
) -> Result<bool, ApiError> {
    let _guard = c.nas_monitor_lock.lock().await;
    let plan = load(c).await?;
    let slot = if settings.filename == download_station::DSM_SETTINGS.filename {
        &plan.dsm
    } else if settings.filename == unraid::SETTINGS.filename {
        &plan.unraid
    } else if settings.filename == truenas::SETTINGS.filename {
        &plan.truenas
    } else {
        return Ok(false);
    };
    if plan.revision != revision || slot.binding.as_deref() != Some(expected) {
        return Ok(false);
    }
    matches_binding(c, settings, expected).await
}

async fn new_slot(c: &Shared, source: Source, enabled: bool) -> Result<Slot, ApiError> {
    if !enabled {
        return Ok(Slot::default());
    }
    let binding = binding(c, source.settings()).await?.ok_or_else(|| {
        error(
            StatusCode::CONFLICT,
            "Configurer le NAS avant la surveillance",
        )
    })?;
    Ok(Slot {
        binding: Some(binding),
        ..Slot::default()
    })
}

async fn project(c: &Shared, slot: &Slot, source: Source) -> Result<Value, ApiError> {
    let Some(expected) = slot.binding.as_deref() else {
        return Ok(json!({"enabled":false,"state":"disabled","report":null}));
    };
    if !matches_binding(c, source.settings(), expected).await? {
        return Ok(json!({"enabled":false,"state":"connectionChanged","report":null}));
    }
    Ok(
        json!({"enabled":true,"state":"scheduled","nextDue":slot.next_due,
        "lastAttempt":slot.last_attempt,"report":slot.report}),
    )
}

async fn view(c: &Shared, plan: &Plan) -> Result<Json<Value>, ApiError> {
    Ok(Json(
        json!({"intervalSeconds":plan.interval_seconds,"readOnly":true,"alerts":plan.alerts,
        "dsm":project(c,&plan.dsm,Source::Dsm).await?,
        "truenas":project(c,&plan.truenas,Source::Truenas).await?,
        "unraid":project(c,&plan.unraid,Source::Unraid).await?}),
    ))
}

async fn status(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let _guard = c.nas_monitor_lock.lock().await;
    view(&c, &load(&c).await?).await
}

async fn save(State(c): State<Shared>, Json(input): Json<Input>) -> Result<Json<Value>, ApiError> {
    if !(MIN_INTERVAL..=MAX_INTERVAL).contains(&input.interval_seconds) {
        return Err(error(StatusCode::BAD_REQUEST, "Intervalle NAS invalide"));
    }
    if input.alerts.is_some_and(|policy| !policy.valid()) {
        return Err(error(StatusCode::BAD_REQUEST, "Seuil NAS invalide"));
    }
    let _guard = c.nas_monitor_lock.lock().await;
    let mut previous = load(&c).await?;
    let mut plan = Plan {
        revision: previous.revision,
        interval_seconds: input.interval_seconds,
        alerts: input.alerts.unwrap_or(previous.alerts),
        dsm: new_slot(&c, Source::Dsm, input.dsm).await?,
        truenas: new_slot(&c, Source::Truenas, input.truenas).await?,
        unraid: new_slot(&c, Source::Unraid, input.unraid).await?,
    };
    let interval = plan.interval_seconds;
    let mut changed = interval != previous.interval_seconds;
    for source in Source::ALL {
        let old = source.slot(&mut previous);
        let next = source.slot(&mut plan);
        if next.binding != old.binding {
            changed = true;
        } else if next.binding.is_some() {
            *next = std::mem::take(old);
            if let Some(attempt) = next.last_attempt {
                next.next_due = attempt.saturating_add(interval);
            }
        }
    }
    if changed {
        plan.revision = plan.revision.checked_add(1).ok_or_else(unavailable)?;
    }
    file(&c).save(&plan).await.map_err(|_| unavailable())?;
    view(&c, &plan).await
}

async fn claim(c: &Shared, source: Source, now: u64) -> Result<Option<(u64, String)>, ApiError> {
    let _guard = c.nas_monitor_lock.lock().await;
    let mut plan = load(c).await?;
    let revision = plan.revision;
    let interval = plan.interval_seconds;
    let slot = source.slot(&mut plan);
    let Some(expected) = slot.binding.clone() else {
        return Ok(None);
    };
    if now < slot.next_due || !matches_binding(c, source.settings(), &expected).await? {
        return Ok(None);
    }
    slot.next_due = now.saturating_add(interval);
    slot.last_attempt = Some(now);
    slot.report = None;
    file(c).save(&plan).await.map_err(|_| unavailable())?;
    Ok(Some((revision, expected)))
}

async fn finish(
    c: &Shared,
    source: Source,
    revision: u64,
    expected: &str,
    report: Value,
) -> Result<(), ApiError> {
    let _guard = c.nas_monitor_lock.lock().await;
    let mut plan = load(c).await?;
    if plan.revision != revision || !matches_binding(c, source.settings(), expected).await? {
        return Ok(());
    }
    let slot = source.slot(&mut plan);
    if slot.binding.as_deref() != Some(expected) {
        return Ok(());
    }
    slot.report = Some(report);
    file(c).save(&plan).await.map_err(|_| unavailable())
}

async fn pass(c: &Shared, source: Source, now: u64) -> Result<(), ApiError> {
    let Some((revision, expected)) = claim(c, source, now).await? else {
        return Ok(());
    };
    let result = match source {
        Source::Dsm => {
            download_station::scheduled_capacity(c.clone(), revision, expected.clone()).await
        }
        Source::Truenas => truenas::scheduled_capacity(c.clone(), revision, expected.clone()).await,
        Source::Unraid => unraid::scheduled_capacity(c.clone(), revision, expected.clone()).await,
    };
    let report = match result {
        Ok(Json(value)) => value,
        Err((StatusCode::CONFLICT, _)) => json!({"state":"busy"}),
        Err(_) => json!({"state":"unavailable"}),
    };
    finish(c, source, revision, &expected, report).await
}

/// Runs one bounded, independent read per due source without a browser.
pub(crate) async fn collect(c: Shared) {
    let mut ticker = tokio::time::interval(Duration::from_secs(60));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        ticker.tick().await;
        for source in Source::ALL {
            if pass(&c, source, crate::now()).await.is_err() {
                tracing::warn!("NAS monitoring pass unavailable");
            }
        }
    }
}

/// Mounts administrator-only schedule and local status.
pub(crate) fn routes() -> Router<Shared> {
    Router::new().route("/api/settings/nas/monitoring", get(status).post(save))
}

#[cfg(test)]
#[path = "nas_monitor_tests.rs"]
mod tests;
