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
mod tests {
    use super::*;

    #[test]
    fn source_activation_resets_on_disable_and_preserves_active_boundary() {
        assert_eq!(activation(true, 0, 100), 100);
        assert_eq!(activation(true, 100, 200), 100);
        assert_eq!(activation(false, 100, 200), 0);
        assert_eq!(activation(true, 0, 300), 300);
    }

    #[test]
    fn settings_start_disabled_and_reject_unsafe_intervals() {
        let defaults = NotificationPreferences::default();
        assert!(!defaults.enabled);
        assert!(!defaults.delivery_enabled);
        assert_eq!(defaults.delivery_enabled_since, 0);
        assert_eq!(defaults.delivery_revision, 0);
        assert!(!defaults.group_notifications);
        assert_eq!(defaults.interval_minutes, 1);
        assert!(defaults.validate().is_ok());
        assert_eq!(defaults.priority, 5);
        assert!(defaults.include_artwork);
        assert_eq!(defaults.sources, NotificationSources::default());
        assert!(NotificationPreferences {
            priority: 11,
            ..defaults.clone()
        }
        .validate()
        .is_err());
        assert!(NotificationPreferences {
            enabled: false,
            delivery_enabled: true,
            ..defaults.clone()
        }
        .validate()
        .is_err());
        for interval_minutes in [0, 1441, u32::MAX] {
            let invalid = NotificationPreferences {
                interval_minutes,
                ..defaults.clone()
            };
            assert!(invalid.validate().is_err());
        }
        for allowed in [1, 2, 5, 15, 60, 1440] {
            let valid = NotificationPreferences {
                interval_minutes: allowed,
                ..defaults.clone()
            };
            assert!(valid.validate().is_ok());
        }
        for summary_items in [0, 21, u8::MAX] {
            let invalid = NotificationPreferences {
                summary_items,
                ..defaults.clone()
            };
            assert!(invalid.validate().is_err());
        }
        assert!(serde_json::from_value::<NotificationPreferences>(json!({
            "enabled":false,"intervalMinutes":60,"groupNotifications":true,
            "summaryItems":10,"token":"must-never-be-accepted"
        }))
        .is_err());
    }

    #[tokio::test]
    async fn preferences_survive_restarts_and_require_gotify_before_enable() {
        let dir = std::env::temp_dir().join(format!(
            "arrmanager-notification-preferences-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let state = crate::router_tests::test_state(&dir);
        assert!(!status(State(state.clone())).await.unwrap().0.enabled);
        let wanted = NotificationPreferences {
            interval_minutes: 90,
            summary_items: 5,
            ..NotificationPreferences::default()
        };
        assert_eq!(
            save(State(state.clone()), Json(wanted.clone()))
                .await
                .unwrap()
                .0["saved"],
            true
        );
        let restarted = crate::router_tests::test_state(&dir);
        assert_eq!(status(State(restarted.clone())).await.unwrap().0, wanted);
        let enabled = NotificationPreferences {
            enabled: true,
            ..wanted.clone()
        };
        assert_eq!(
            save(State(restarted.clone()), Json(enabled.clone()))
                .await
                .unwrap_err()
                .0,
            StatusCode::CONFLICT
        );
        *restarted.gotify.write().await = Some(crate::models::RadarrSettings {
            url: "http://127.0.0.1:1".into(),
            api_key: "test".into(),
        });
        assert_eq!(
            save(State(restarted.clone()), Json(enabled.clone()))
                .await
                .unwrap()
                .0["enabled"],
            true
        );
        assert_eq!(status(State(restarted.clone())).await.unwrap().0, enabled);
        let delivery = NotificationPreferences {
            delivery_enabled: true,
            delivery_enabled_since: u64::MAX,
            ..enabled
        };
        assert_eq!(
            save(State(restarted.clone()), Json(delivery))
                .await
                .unwrap()
                .0["deliveryEnabled"],
            true
        );
        let armed = status(State(restarted.clone())).await.unwrap().0;
        assert!(armed.delivery_enabled_since > 0);
        assert_ne!(armed.delivery_enabled_since, u64::MAX);
        assert_eq!(armed.delivery_revision, 1);
        assert_eq!(status(State(restarted.clone())).await.unwrap().0, armed);
        let paused = NotificationPreferences {
            delivery_enabled: false,
            ..armed.clone()
        };
        assert_eq!(
            save(State(restarted.clone()), Json(paused))
                .await
                .unwrap()
                .0["deliveryEnabled"],
            false
        );
        let disabled = status(State(restarted.clone())).await.unwrap().0;
        assert_eq!(disabled.delivery_revision, 1);
        let reenabled = NotificationPreferences {
            delivery_enabled: true,
            ..disabled
        };
        assert_eq!(
            save(State(restarted.clone()), Json(reenabled))
                .await
                .unwrap()
                .0["deliveryEnabled"],
            true
        );
        let rearmed = status(State(restarted)).await.unwrap().0;
        assert_eq!(rearmed.delivery_revision, 2);
        assert!(rearmed.delivery_enabled_since > 0);
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}
