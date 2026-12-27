use crate::{error, storage::json_file::JsonFile, ApiError, Shared};
use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub(super) const PREFERENCES_FILE: &str = "gotify-notification-preferences.json";
const MIN_INTERVAL_MINUTES: u32 = 1;
const MAX_INTERVAL_MINUTES: u32 = 1440;
const DEFAULT_INTERVAL_MINUTES: u32 = 1;
const MAX_SUMMARY_ITEMS: u8 = 20;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct NotificationPreferences {
    pub(crate) enabled: bool,
    #[serde(default)]
    pub(crate) delivery_enabled: bool,
    #[serde(default)]
    pub(crate) delivery_enabled_since: u64,
    #[serde(default)]
    pub(crate) delivery_revision: u64,
    pub(crate) interval_minutes: u32,
    pub(crate) group_notifications: bool,
    pub(crate) summary_items: u8,
    #[serde(default)]
    pub(crate) detailed_notifications: bool,
    #[serde(default = "default_priority")]
    pub(crate) priority: u8,
    #[serde(default)]
    pub(crate) sources: NotificationSources,
    #[serde(default)]
    pub(crate) notify_upgrades: bool,
    /// Explicit administrator opt-in for Sentinel alerts; legacy settings stay disabled.
    #[serde(default)]
    pub(crate) sentinel_alerts: bool,
    #[serde(default = "default_artwork")]
    pub(crate) include_artwork: bool,
    #[serde(default)]
    pub(crate) source_activation: SourceActivation,
}

/// Independent opt-in switches for Arr notification sources.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub(crate) struct NotificationSources {
    pub(crate) radarr: bool,
    pub(crate) sonarr: bool,
    pub(crate) lidarr: bool,
}

/// Server-controlled activation boundaries for each source.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub(crate) struct SourceActivation {
    pub(crate) radarr: u64,
    pub(crate) sonarr: u64,
    pub(crate) lidarr: u64,
}

fn activation(enabled: bool, previous: u64, now: u64) -> u64 {
    if !enabled {
        0
    } else if previous > 0 {
        previous
    } else {
        now
    }
}

fn default_artwork() -> bool {
    true
}

fn default_priority() -> u8 {
    5
}

impl Default for NotificationPreferences {
    fn default() -> Self {
        Self {
            enabled: false,
            delivery_enabled: false,
            delivery_enabled_since: 0,
            delivery_revision: 0,
            interval_minutes: DEFAULT_INTERVAL_MINUTES,
            group_notifications: false,
            summary_items: 10,
            detailed_notifications: false,
            priority: default_priority(),
            sources: NotificationSources::default(),
            notify_upgrades: false,
            sentinel_alerts: false,
            include_artwork: true,
            source_activation: SourceActivation::default(),
        }
    }
}

impl NotificationPreferences {
    pub(super) fn validate(&self) -> Result<(), ApiError> {
        if self.priority > 10 {
            return Err(error(StatusCode::BAD_REQUEST, "Priorité Gotify invalide"));
        }
        if self.delivery_enabled && !self.enabled {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "Activer la surveillance avant les envois",
            ));
        }
        if !(MIN_INTERVAL_MINUTES..=MAX_INTERVAL_MINUTES).contains(&self.interval_minutes)
            || self.summary_items == 0
            || self.summary_items > MAX_SUMMARY_ITEMS
        {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "Fréquence ou limite de résumé invalide",
            ));
        }
        Ok(())
    }
}

pub(super) fn preferences_file(c: &Shared) -> JsonFile<NotificationPreferences> {
    JsonFile::new(c.gotify_file.with_file_name(PREFERENCES_FILE))
}

pub(super) fn storage_error() -> ApiError {
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Préférences de notifications indisponibles",
    )
}

/// Returns the server-side automation preferences without any application token.
pub(crate) async fn status(
    State(c): State<Shared>,
) -> Result<Json<NotificationPreferences>, ApiError> {
    let _lock = c.notification_preferences_lock.lock().await;
    let preferences = preferences_file(&c)
        .load_or_default()
        .await
        .map_err(|_| storage_error())?;
    Ok(Json(preferences))
}

/// Persists validated preferences with a monotonic server-controlled delivery revision.
pub(crate) async fn save(
    State(c): State<Shared>,
    Json(mut preferences): Json<NotificationPreferences>,
) -> Result<Json<Value>, ApiError> {
    preferences.validate()?;
    if preferences.enabled && c.gotify.read().await.is_none() {
        return Err(error(
            StatusCode::CONFLICT,
            "Configurer Gotify avant activation",
        ));
    }
    let _lock = c.notification_preferences_lock.lock().await;
    let previous = preferences_file(&c)
        .load_or_default()
        .await
        .map_err(|_| storage_error())?;
    preferences.delivery_revision = if preferences.delivery_enabled && !previous.delivery_enabled {
        previous
            .delivery_revision
            .checked_add(1)
            .ok_or_else(|| error(StatusCode::CONFLICT, "Révision des notifications épuisée"))?
    } else {
        previous.delivery_revision
    };
    preferences.delivery_enabled_since = if preferences.delivery_enabled {
        if previous.delivery_enabled && previous.delivery_enabled_since > 0 {
            previous.delivery_enabled_since
        } else {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
                .max(1)
        }
    } else {
        0
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .max(1);
    let active = preferences.enabled && preferences.delivery_enabled;
    preferences.source_activation = SourceActivation {
        radarr: activation(
            active && preferences.sources.radarr,
            previous.source_activation.radarr,
            now,
        ),
        sonarr: activation(
            active && preferences.sources.sonarr,
            previous.source_activation.sonarr,
            now,
        ),
        lidarr: activation(
            active && preferences.sources.lidarr,
            previous.source_activation.lidarr,
            now,
        ),
    };
    let path = c.gotify_file.with_file_name(PREFERENCES_FILE);
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|_| storage_error())?;
    }
    preferences_file(&c)
        .save(&preferences)
        .await
        .map_err(|_| storage_error())?;
    Ok(Json(
        json!({"saved":true,"enabled":preferences.enabled,"deliveryEnabled":preferences.delivery_enabled}),
    ))
}

#[cfg(test)]
#[path = "preferences_tests.rs"]
mod tests;
