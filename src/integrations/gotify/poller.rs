use super::preferences::preferences_file;
#[cfg(test)]
use super::preferences::NotificationPreferences;
#[path = "poller/arr.rs"]
mod arr;
pub(crate) use arr::test_import;
#[path = "poller/overview.rs"]
mod overview;
pub(crate) use overview::gateway_delivery;
#[path = "poller/sentinel.rs"]
mod sentinel;
#[path = "poller/telemetry.rs"]
mod telemetry;
#[cfg(test)]
use crate::{notification_delivery::DeliveryLedger, recent_media, storage::json_file::JsonFile};
use crate::{notification_delivery::DeliveryOutcome, ApiError, Shared};
use axum::{extract::State, Json};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

#[cfg(test)]
const SNAPSHOT_FILE: &str = "gotify-plex-snapshot.json";
const TICK_SECONDS: u64 = 60;
#[cfg(test)]
const DELIVERY_FILE: &str = "gotify-delivery-ledger.json";

#[cfg(test)]
fn snapshot_file(c: &Shared) -> JsonFile<recent_media::RecentSnapshot> {
    JsonFile::new(c.gotify_file.with_file_name(SNAPSHOT_FILE))
}

#[cfg(test)]
fn delivery_file(c: &Shared) -> JsonFile<DeliveryLedger> {
    JsonFile::new(c.gotify_file.with_file_name(DELIVERY_FILE))
}

/// Watches an explicitly enabled integration at a bounded interval.
pub(crate) async fn collect(c: Shared) {
    let mut ticker = tokio::time::interval(Duration::from_secs(TICK_SECONDS));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut previous_enabled = false;
    let mut next_check = Instant::now();
    loop {
        ticker.tick().await;
        let preferences = {
            let _guard = c.notification_preferences_lock.lock().await;
            preferences_file(&c).load_or_default().await
        };
        let settings = match preferences {
            Ok(settings) => settings,
            Err(_) => {
                tracing::warn!("Notification preferences unreadable; polling disabled");
                previous_enabled = false;
                continue;
            }
        };
        if settings.validate().is_err() {
            tracing::warn!("Invalid notification preferences; polling disabled");
            previous_enabled = false;
            continue;
        }
        if !settings.enabled {
            previous_enabled = false;
            continue;
        }
        if !previous_enabled {
            previous_enabled = true;
            next_check = Instant::now();
        }
        if Instant::now() < next_check {
            continue;
        }
        next_check =
            Instant::now() + Duration::from_secs(u64::from(settings.interval_minutes) * 60);
        telemetry::record(&c, "running").await;
        let result = arr::scan(&c, &settings).await;
        let status = match result {
            Err(error) => {
                tracing::warn!(reason = error, "Notification scan skipped");
                "partial_failure"
            }
            Ok(()) if !settings.delivery_enabled => "disabled",
            Ok(()) => "completed",
        };
        telemetry::finish(&c, status).await;
    }
}

#[cfg(test)]
const MAX_BATCH_ITEMS: usize = 20;

/// Returns persisted delivery counts without exposing media identities or credentials.
pub(crate) async fn delivery_status(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let (report, _, _) = delivery_snapshot(c).await?;
    Ok(Json(report))
}

async fn delivery_snapshot(
    c: Shared,
) -> Result<(Value, crate::notification_delivery::DeliveryLedger, bool), ApiError> {
    let preferences = preferences_file(&c)
        .load_or_default()
        .await
        .map_err(|_| super::preferences::storage_error())?;
    let sentinel = sentinel::report(&c, &preferences).await;
    let collector = telemetry::report(&c).await;
    let _guard = c.recent_plex_lock.lock().await;
    let baselines = arr::read_baselines(&c, &preferences)
        .await
        .map_err(|_| super::preferences::storage_error())?;
    let mut ledger = arr::read_ledger(&c)
        .await
        .map_err(|_| super::preferences::storage_error())?;
    // Conservatively report unconfirmed persisted sends as uncertain.
    ledger.mark_interrupted();
    let mut pending = 0;
    let mut sending = 0;
    let mut confirmed = 0;
    let mut failed = 0;
    let mut uncertain = 0;
    for record in ledger.records.values() {
        match record.outcome {
            DeliveryOutcome::Pending => pending += 1,
            DeliveryOutcome::Sending => sending += 1,
            DeliveryOutcome::Confirmed => confirmed += 1,
            DeliveryOutcome::Failed => failed += 1,
            DeliveryOutcome::Uncertain => uncertain += 1,
        }
    }
    let report = json!({
        "baselineInitialized": (preferences.sources.radarr || preferences.sources.sonarr || preferences.sources.lidarr) && (!preferences.sources.radarr || baselines.radarr) && (!preferences.sources.sonarr || baselines.sonarr) && (!preferences.sources.lidarr || baselines.lidarr),
        "sources": {"radarr": baselines.radarr, "sonarr": baselines.sonarr, "lidarr": baselines.lidarr},
        "cursors": baselines.cursors,
        "collector": collector,
        "sentinel": sentinel,
        "collectorSources": telemetry::source_report(&c, &preferences).await,
        "pending": pending,
        "sending": sending,
        "confirmed": confirmed,
        "failed": failed,
        "uncertain": uncertain
    });
    let enabled = preferences.enabled && preferences.delivery_enabled;
    Ok((report, ledger, enabled))
}

#[cfg(test)]
async fn scan_once(c: &Shared, preferences: &NotificationPreferences) -> Result<(), &'static str> {
    if c.gotify.read().await.is_none() {
        return Err("Gotify not configured");
    }
    if preferences.delivery_enabled && preferences.delivery_enabled_since == 0 {
        return Err("Delivery activation timestamp unavailable");
    }
    let page = crate::plex::recently_added(State(c.clone()))
        .await
        .map_err(|_| "Plex feed unavailable")?
        .0;
    let recent = recent_media::parse_recent(&page).map_err(|_| "Plex feed invalid")?;
    // Ungrouped mode sends one notification per item within the same poll.
    // The limit bounds outbound requests if Plex reports a large batch.
    for _ in 0..MAX_BATCH_ITEMS {
        let selected = reserve(c, &recent, preferences).await?;
        if selected.is_empty() {
            break;
        }
        // Recheck before each send; disabling during a batch stops later messages.
        let still_enabled = {
            let _guard = c.notification_preferences_lock.lock().await;
            preferences_file(c).load_or_default().await
        }
        .map_err(|_| "Notification preferences unreadable")?;
        if !still_enabled.enabled
            || !still_enabled.delivery_enabled
            || still_enabled != *preferences
        {
            finish(c, &selected, DeliveryOutcome::Failed).await?;
            break;
        }
        let (title, mut message) = format_message(&selected, preferences);
        if preferences.detailed_notifications
            && !preferences.group_notifications
            && selected.len() == 1
        {
            if let Some(detail) = templates::detailed(&selected[0], &page) {
                message = detail;
            }
        }
        let outcome = if super::post_message(c, &title, &message, preferences.priority)
            .await
            .is_ok()
        {
            DeliveryOutcome::Confirmed
        } else {
            // An uncertain receipt must not trigger an automatic duplicate retry.
            DeliveryOutcome::Uncertain
        };
        finish(c, &selected, outcome).await?;
        if outcome == DeliveryOutcome::Uncertain {
            return Err("Gotify receipt uncertain; automatic retry suppressed");
        }
        if preferences.group_notifications {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
async fn reserve(
    c: &Shared,
    recent: &[recent_media::RecentItem],
    preferences: &NotificationPreferences,
) -> Result<Vec<recent_media::RecentItem>, &'static str> {
    let _guard = c.recent_plex_lock.lock().await;
    let file = snapshot_file(c);
    let previous = file
        .load_or_default()
        .await
        .map_err(|_| "Plex snapshot unreadable")?;
    if !previous.initialized {
        let next = recent_media::compare_recent(&previous, recent).next;
        let path = c.gotify_file.with_file_name(SNAPSHOT_FILE);
        ensure_directory(&path).await?;
        file.save(&next)
            .await
            .map_err(|_| "Could not save silent baseline")?;
        return Ok(Vec::new());
    }
    if !preferences.delivery_enabled {
        // Monitoring alone must never reserve an unsent notification.
        return Ok(Vec::new());
    }
    let pending = recent_media::candidate_notifications(&previous, recent);
    let ledger_file = delivery_file(c);
    let mut ledger = ledger_file
        .load_or_default()
        .await
        .map_err(|_| "Notification ledger unreadable")?;
    ledger.mark_interrupted();
    let limit = if preferences.group_notifications {
        MAX_BATCH_ITEMS
    } else {
        1
    };
    let candidates: Vec<_> = pending
        .into_iter()
        .filter(|item| item.added_at > preferences.delivery_enabled_since)
        .collect();
    let selected = ledger.plan_limited(&candidates, limit);
    ledger.mark(&selected, DeliveryOutcome::Sending);
    let path = c.gotify_file.with_file_name(DELIVERY_FILE);
    ensure_directory(&path).await?;
    ledger_file
        .save(&ledger)
        .await
        .map_err(|_| "Notification ledger save failed")?;
    Ok(selected)
}

#[cfg(test)]
async fn finish(
    c: &Shared,
    selected: &[recent_media::RecentItem],
    outcome: DeliveryOutcome,
) -> Result<(), &'static str> {
    let _guard = c.recent_plex_lock.lock().await;
    let ledger_file = delivery_file(c);
    let mut ledger = ledger_file
        .load_or_default()
        .await
        .map_err(|_| "Notification ledger unreadable")?;
    ledger.mark(selected, outcome);
    ledger_file
        .save(&ledger)
        .await
        .map_err(|_| "Notification outcome save failed")?;
    if outcome == DeliveryOutcome::Confirmed {
        let file = snapshot_file(c);
        let previous = file
            .load_or_default()
            .await
            .map_err(|_| "Plex snapshot unreadable")?;
        file.save(&recent_media::compare_recent(&previous, selected).next)
            .await
            .map_err(|_| "Confirmed notifications snapshot save failed")?;
    }
    Ok(())
}

#[cfg(test)]
async fn ensure_directory(path: &std::path::Path) -> Result<(), &'static str> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|_| "Notification directory unavailable")?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "poller/templates.rs"]
mod templates;
#[cfg(test)]
use templates::render_line;

#[cfg(test)]
fn format_message(
    items: &[recent_media::RecentItem],
    preferences: &NotificationPreferences,
) -> (String, String) {
    let title = if items.len() == 1 {
        "Vision · Nouveau média Plex".to_owned()
    } else {
        format!("Vision · {} nouveautés Plex", items.len())
    };
    let names: Vec<_> = items
        .iter()
        .take(usize::from(preferences.summary_items))
        .map(|item| {
            let kind = match item.kind.as_str() {
                "movie" => "Film",
                "show" => "Série",
                "episode" => "Épisode",
                _ => "Média",
            };
            render_line(
                "{kind} · {title}",
                &[("kind", kind), ("title", &item.title)],
            )
            .ok()
            .flatten()
            .unwrap_or_else(|| format!("{kind} · {}", item.title))
        })
        .collect();
    let mut message = names.join("\n");
    let remaining = items.len().saturating_sub(names.len());
    if remaining > 0 {
        message.push_str(&format!("\nEt {remaining} autre(s) ajout(s)"));
    }
    (title, message)
}

#[cfg(test)]
#[path = "poller/poller_delivery_tests.rs"]
mod delivery_tests;

#[cfg(test)]
#[path = "poller/legacy_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "poller/test_modules.rs"]
mod arr_integration_tests;
