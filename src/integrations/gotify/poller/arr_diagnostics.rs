use super::{baseline_file, NotificationPreferences, Shared, Source};
use serde_json::{json, Value};

pub(in super::super) struct BaselineStatus {
    pub(in super::super) radarr: bool,
    pub(in super::super) sonarr: bool,
    pub(in super::super) lidarr: bool,
    pub(in super::super) cursors: Value,
}

/// Only current-activation baselines count as ready.
pub(in super::super) async fn read_baselines(
    c: &Shared,
    preferences: &NotificationPreferences,
) -> Result<BaselineStatus, &'static str> {
    let baseline = baseline_file(c)
        .load_or_default()
        .await
        .map_err(|_| "ARR baselines unavailable")?;
    let cursor = |source: Source| {
        baseline
            .sources
            .get(source.name())
            .filter(|entry| {
                entry.initialized
                    && entry.activation != 0
                    && entry.activation == source.activation(preferences)
            })
            .map(|entry| entry.last_event)
    };
    let radarr = cursor(Source::Radarr);
    let sonarr = cursor(Source::Sonarr);
    let lidarr = cursor(Source::Lidarr);
    Ok(BaselineStatus {
        radarr: radarr.is_some(),
        sonarr: sonarr.is_some(),
        lidarr: lidarr.is_some(),
        cursors: json!({"radarr": radarr, "sonarr": sonarr, "lidarr": lidarr}),
    })
}
