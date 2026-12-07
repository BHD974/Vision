use super::super::{
    post_message,
    preferences::{preferences_file, NotificationPreferences},
};
use crate::{
    arr_client::{ArrClient, ReadErrors},
    models::RadarrSettings,
    notification_delivery::{DeliveryLedger, DeliveryOutcome},
    recent_media::RecentItem,
    storage::json_file::JsonFile,
    Shared,
};
use serde::Deserialize;
use std::collections::BTreeMap;

#[path = "arr_batches.rs"]
mod arr_batches;
#[path = "arr_classify.rs"]
mod arr_classify;
#[path = "arr_dispatch.rs"]
mod arr_dispatch;
#[path = "arr_history.rs"]
mod arr_history;
#[path = "arr_metadata.rs"]
mod arr_metadata;
#[path = "arr_preview.rs"]
mod arr_preview;
pub(crate) use arr_preview::test_import;
#[path = "arr_time.rs"]
mod arr_time;
use arr_time::event_timestamp;

const MAX_HISTORY_RECORDS: usize = 100;
const ARR_LEDGER_FILE: &str = "gotify-arr-delivery-ledger.json";
const ARR_BASELINE_FILE: &str = "gotify-arr-baselines.json";
const MAX_BATCH: usize = 20;
const ERRORS: ReadErrors = ReadErrors {
    transport: "Historique ARR inaccessible",
    status: "Historique ARR refusé",
    json: "Historique ARR invalide",
};

#[derive(Clone, Debug, Default, serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Baselines {
    sources: BTreeMap<String, Baseline>,
}

#[derive(Clone, Debug, Default, serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Baseline {
    activation: u64,
    initialized: bool,
    last_event: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HistoryPage {
    records: Vec<HistoryEvent>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HistoryEvent {
    id: u64,
    date: Option<String>,
    event_type: Option<String>,
    movie_id: Option<u64>,
    artist_id: Option<u64>,
    album_id: Option<u64>,
    track_id: Option<u64>,
    series_id: Option<u64>,
    episode_id: Option<u64>,
    download_id: Option<String>,
    source_title: Option<String>,
    quality: Option<serde_json::Value>,
    #[serde(default)]
    data: Option<serde_json::Value>,
}

#[derive(Clone, Copy)]
enum Source {
    Radarr,
    Sonarr,
    Lidarr,
}

impl Source {
    fn name(self) -> &'static str {
        match self {
            Self::Radarr => "radarr",
            Self::Sonarr => "sonarr",
            Self::Lidarr => "lidarr",
        }
    }

    fn path(self) -> &'static str {
        match self {
            Self::Radarr | Self::Sonarr => "/api/v3/history",
            Self::Lidarr => "/api/v1/history",
        }
    }

    fn activation(self, settings: &NotificationPreferences) -> u64 {
        match self {
            Self::Radarr => settings.source_activation.radarr,
            Self::Sonarr => settings.source_activation.sonarr,
            Self::Lidarr => settings.source_activation.lidarr,
        }
    }
}

#[path = "arr_diagnostics.rs"]
mod arr_diagnostics;
pub(super) use arr_diagnostics::read_baselines;

/// Reads the delivery ledger used by the active ARR collector.
pub(super) async fn read_ledger(c: &Shared) -> Result<DeliveryLedger, &'static str> {
    ledger_file(c)
        .load_or_default()
        .await
        .map_err(|_| "ARR ledger unavailable")
}

fn ledger_file(c: &Shared) -> JsonFile<DeliveryLedger> {
    JsonFile::new(c.gotify_file.with_file_name(ARR_LEDGER_FILE))
}

fn baseline_file(c: &Shared) -> JsonFile<Baselines> {
    JsonFile::new(c.gotify_file.with_file_name(ARR_BASELINE_FILE))
}

fn settings_for(c: &Shared, source: Source) -> &tokio::sync::RwLock<Option<RadarrSettings>> {
    match source {
        Source::Radarr => &c.settings,
        Source::Sonarr => &c.sonarr,
        Source::Lidarr => &c.lidarr,
    }
}

fn import_identity(source: Source, event: &HistoryEvent) -> Option<String> {
    if event.id == 0 {
        return None;
    }
    let download = event
        .download_id
        .as_deref()
        .is_some_and(|id| !id.trim().is_empty());
    let imported = match source {
        Source::Radarr => {
            event.movie_id.is_some_and(|id| id > 0)
                && (event.event_type.as_deref() == Some("movieFolderImported")
                    || ((download || arr_classify::file_id(event))
                        && event.event_type.as_deref() == Some("downloadFolderImported")))
        }
        Source::Sonarr => {
            event.series_id.is_some_and(|id| id > 0)
                && event.episode_id.is_some_and(|id| id > 0)
                && (download || arr_classify::file_id(event))
                && event.event_type.as_deref() == Some("downloadFolderImported")
        }
        Source::Lidarr => {
            event.artist_id.is_some_and(|id| id > 0)
                && event.album_id.is_some_and(|id| id > 0)
                && download
                && event.event_type.as_deref() == Some("downloadImported")
        }
    };
    if imported && matches!(source, Source::Lidarr) {
        return Some(format!(
            "lidarr:{}:{}",
            event.album_id?,
            event.download_id.as_deref()?
        ));
    }
    imported.then(|| format!("{}:{}", source.name(), event.id))
}

async fn ensure_data(c: &Shared) -> Result<(), &'static str> {
    if let Some(parent) = c.gotify_file.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|_| "Notification directory unavailable")?;
    }
    Ok(())
}

async fn scan_source(
    c: &Shared,
    preferences: &NotificationPreferences,
    source: Source,
) -> Result<(), &'static str> {
    let activation = source.activation(preferences);
    if activation == 0 {
        return Ok(());
    }
    let settings = settings_for(c, source).read().await.clone();
    let Some(settings) = settings else {
        return Ok(());
    };
    let client = ArrClient::new(&settings, c.network_policy)
        .await
        .map_err(|_| "ARR client unavailable")?;
    let name = source.name();
    let mut baseline = {
        let _guard = c.recent_plex_lock.lock().await;
        baseline_file(c)
            .load_or_default()
            .await
            .map_err(|_| "ARR baseline unavailable")?
    };
    let current = baseline.sources.entry(name.to_owned()).or_default();
    let initialized = current.activation == activation && current.initialized;
    let records =
        arr_history::history(&client, source, initialized.then_some(current.last_event)).await?;
    let highest = records.iter().map(|event| event.id).max().unwrap_or(0);
    if !initialized {
        *current = Baseline {
            activation,
            initialized: true,
            last_event: highest,
        };
        ensure_data(c).await?;
        let _guard = c.recent_plex_lock.lock().await;
        baseline_file(c)
            .save(&baseline)
            .await
            .map_err(|_| "ARR baseline save failed")?;
        return Ok(());
    }
    let previous_id = current.last_event;
    let language = crate::i18n::notification_language(c).await;
    let mut candidates = Vec::new();
    let mut deferred: Option<(u64, &'static str)> = None;
    let mut series_ids = BTreeMap::new();
    let mut sonarr_types = std::collections::BTreeMap::new();
    for event in &records {
        if event.id <= previous_id
            || event_timestamp(event.date.as_deref()).is_none_or(|t| t <= activation)
        {
            continue;
        }
        let Some(key) = import_identity(source, event) else {
            continue;
        };
        let entity_history = match arr_history::entity_history(&client, source, event).await {
            Ok(Some(history)) => history,
            Ok(None) => continue,
            Err(reason) => {
                if deferred.is_none_or(|(id, _)| event.id < id) {
                    deferred = Some((event.id, reason));
                }
                continue;
            }
        };
        let Some(classification) =
            arr_classify::classify(source, event, &entity_history, preferences.notify_upgrades)
        else {
            continue;
        };
        let kind = if matches!(source, Source::Sonarr) {
            let Some(series_id) = event.series_id else {
                continue;
            };
            let series_type = if let Some(known) = sonarr_types.get(&series_id) {
                *known
            } else {
                let found = match arr_classify::series_type(&client, series_id).await {
                    Ok(found) => found,
                    Err(reason) => {
                        if deferred.is_none_or(|(id, _)| event.id < id) {
                            deferred = Some((event.id, reason));
                        }
                        continue;
                    }
                };
                sonarr_types.insert(series_id, found);
                found
            };
            let Some(kind) = series_type.map(|t| classification.sonarr_kind(t)) else {
                continue;
            };
            kind
        } else {
            classification.kind(source)
        };
        let title = event
            .source_title
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or("Média importé");
        if let Some(series_id) = event.series_id.filter(|_| matches!(source, Source::Sonarr)) {
            series_ids.insert(event.id, series_id);
        }
        candidates.push(RecentItem {
            id: key,
            title: arr_metadata::describe(
                &client,
                source,
                event,
                title,
                preferences.include_artwork,
                &language,
            )
            .await,
            kind: kind.to_owned(),
            added_at: event.id,
        });
    }
    candidates.sort_by_key(|event| event.added_at);
    let mut processed = previous_id;
    let mut sent = 0;
    let mut complete = true;
    let batch_size = if preferences.group_notifications {
        usize::from(preferences.summary_items).clamp(1, MAX_BATCH)
    } else {
        1
    };
    for batch in arr_batches::batches(&candidates, batch_size, &series_ids) {
        if sent + batch.len() > MAX_BATCH {
            complete = false;
            break;
        }
        let active = {
            let _guard = c.notification_preferences_lock.lock().await;
            preferences_file(c)
                .load_or_default()
                .await
                .map_err(|_| "ARR preferences unavailable")?
        };
        if !active.enabled || !active.delivery_enabled || active != *preferences {
            complete = false;
            break;
        }
        let selected = arr_dispatch::reserve(c, &batch).await?;
        let last = batch.last().map_or(processed, |event| event.added_at);
        if selected.is_empty() {
            processed = last;
            continue;
        }
        sent += selected.len();
        let (title, message) = arr_dispatch::localized_message(&selected, &language);
        let outcome = if post_message(c, &title, &message, preferences.priority)
            .await
            .is_ok()
        {
            DeliveryOutcome::Confirmed
        } else {
            DeliveryOutcome::Uncertain
        };
        arr_dispatch::finish(c, &selected, outcome).await?;
        processed = last;
        if outcome == DeliveryOutcome::Uncertain {
            complete = false;
            break;
        }
    }
    let _guard = c.recent_plex_lock.lock().await;
    let mut latest = baseline_file(c)
        .load_or_default()
        .await
        .map_err(|_| "ARR baseline unavailable")?;
    let entry = latest.sources.entry(name.to_owned()).or_default();
    if entry.activation == activation && entry.initialized {
        entry.last_event = entry.last_event.max({
            let next = if complete { highest } else { processed };
            deferred.map_or(next, |(id, _)| next.min(id.saturating_sub(1)))
        });
        baseline_file(c)
            .save(&latest)
            .await
            .map_err(|_| "ARR baseline save failed")?;
    }
    deferred.map_or(Ok(()), |(_, reason)| Err(reason))
}

#[path = "arr_scan.rs"]
mod arr_scan;
pub(super) use arr_scan::scan;

#[cfg(test)]
#[path = "arr_tests.rs"]
mod tests;
