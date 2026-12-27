use super::{scan_source, settings_for, NotificationPreferences, Shared, Source};

/// Polls enabled ARR sources without allowing either Plex or Quven to emit additions.
pub(in super::super) async fn scan(
    c: &Shared,
    preferences: &NotificationPreferences,
) -> Result<(), &'static str> {
    if !preferences.enabled || !preferences.delivery_enabled {
        return Ok(());
    }
    let mut failed = false;
    for source in [Source::Radarr, Source::Sonarr, Source::Lidarr] {
        if source.activation(preferences) == 0 {
            super::super::telemetry::source_record(c, source.name(), "disabled", None).await;
            continue;
        }
        if settings_for(c, source).read().await.is_none() {
            super::super::telemetry::source_record(c, source.name(), "unconfigured", None).await;
            continue;
        }
        let result = scan_source(c, preferences, source).await;
        super::super::telemetry::source_record(
            c,
            source.name(),
            if result.is_ok() { "completed" } else { "error" },
            result.as_ref().err().copied(),
        )
        .await;
        if let Err(reason) = result {
            failed = true;
            tracing::warn!(
                source = source.name(),
                reason,
                "ARR notification source skipped"
            );
        }
    }
    if let Err(reason) = super::super::sentinel::scan(c, preferences).await {
        failed = true;
        tracing::warn!(reason, "Sentinel notification scan skipped");
    }
    if failed {
        super::super::telemetry::record(c, "partial_failure").await;
    }
    Ok(())
}
