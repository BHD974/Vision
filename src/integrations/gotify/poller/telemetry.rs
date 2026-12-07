use crate::{storage::json_file::JsonFile, Shared};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Default, Deserialize, Serialize)]
struct Collection {
    timestamp: u64,
    status: String,
}

fn file(c: &Shared) -> JsonFile<Collection> {
    JsonFile::new(c.gotify_file.with_file_name("gotify-collector-status.json"))
}

pub(super) async fn record(c: &Shared, status: &str) {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    if let Some(parent) = c.gotify_file.parent() {
        if tokio::fs::create_dir_all(parent).await.is_err() {
            return;
        }
    }
    if file(c)
        .save(&Collection {
            timestamp,
            status: status.to_owned(),
        })
        .await
        .is_err()
    {
        tracing::warn!("Collector diagnostic status unavailable");
    }
}

pub(super) async fn finish(c: &Shared, status: &str) {
    if status == "completed"
        && file(c)
            .load_or_default()
            .await
            .is_ok_and(|entry| entry.status == "partial_failure")
    {
        return;
    }
    record(c, status).await;
}

pub(super) async fn report(c: &Shared) -> Value {
    match file(c).load_or_default().await {
        Ok(entry) if entry.timestamp > 0 => {
            let status = match entry.status.as_str() {
                "running" => "running_or_interrupted",
                "completed" => "completed",
                "partial_failure" => "partial_failure",
                "disabled" => "disabled",
                _ => "unknown",
            };
            json!({"lastUpdateUnix": entry.timestamp, "status": status})
        }
        Ok(_) => json!({"status":"not_started","lastUpdateUnix":null}),
        Err(_) => json!({"status":"unavailable","lastUpdateUnix":null}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn collector_status_is_persisted_and_sanitized() {
        let name = format!("vision-collector-status-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = tokio::fs::remove_dir_all(&dir).await;
        let state = crate::router_tests::test_state(&dir);
        assert_eq!(report(&state).await["status"], "not_started");
        record(&state, "running").await;
        assert_eq!(report(&state).await["status"], "running_or_interrupted");
        record(&state, "partial_failure").await;
        finish(&state, "completed").await;
        let reopened = crate::router_tests::test_state(&dir);
        assert_eq!(report(&reopened).await["status"], "partial_failure");
        record(&reopened, "running").await;
        finish(&reopened, "completed").await;
        let result = report(&reopened).await;
        assert_eq!(result["status"], "completed");
        assert!(result["lastUpdateUnix"].as_u64().unwrap() > 0);
        record(&reopened, "private-value").await;
        assert_eq!(report(&reopened).await["status"], "unknown");
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct SourceStatus {
    status: String,
    last_attempt_unix: u64,
    last_success_unix: Option<u64>,
    last_error: Option<String>,
    consecutive_errors: u64,
}

fn source_file(c: &Shared, source: &str) -> JsonFile<SourceStatus> {
    JsonFile::new(
        c.gotify_file
            .with_file_name(format!("gotify-collector-{source}.json")),
    )
}

pub(super) async fn source_record(c: &Shared, source: &str, status: &str, reason: Option<&str>) {
    let file = source_file(c, source);
    let mut entry = file.load_or_default().await.unwrap_or_default();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    entry.status = status.to_owned();
    entry.last_attempt_unix = now;
    if status == "completed" {
        entry.last_success_unix = Some(now);
        entry.consecutive_errors = 0;
    } else if status == "error" {
        entry.last_error = reason.map(str::to_owned);
        entry.consecutive_errors = entry.consecutive_errors.saturating_add(1);
    } else {
        entry.consecutive_errors = 0;
    }
    if file.save(&entry).await.is_err() {
        tracing::warn!(source, "Source diagnostic status unavailable");
    }
}

pub(super) async fn source_report(
    c: &Shared,
    preferences: &super::super::preferences::NotificationPreferences,
) -> Value {
    let mut result = serde_json::Map::new();
    for (source, enabled) in [
        ("radarr", preferences.sources.radarr),
        ("sonarr", preferences.sources.sonarr),
        ("lidarr", preferences.sources.lidarr),
    ] {
        let mut entry = match source_file(c, source).load_or_default().await {
            Ok(entry) => entry,
            Err(_) => SourceStatus {
                status: "unavailable".into(),
                ..Default::default()
            },
        };
        if !enabled || !preferences.enabled || !preferences.delivery_enabled {
            entry.status = "disabled".into();
        } else if entry.status.is_empty() || entry.status == "disabled" {
            entry.status = "not_started".into();
        }
        result.insert(source.to_owned(), json!(entry));
    }
    Value::Object(result)
}
