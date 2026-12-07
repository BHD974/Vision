use super::*;

const RETENTION: u64 = 30 * 86400;
const WINDOW: u64 = 14 * 86400;

fn metric(metrics: &[Value]) -> Option<u64> {
    let entry = metrics.iter().find(|value| value["id"] == "live.staged")?;
    if entry["status"] != "ok" {
        return None;
    }
    entry["value"]
        .as_f64()
        .filter(|value| {
            value.is_finite() && *value >= 0.0 && *value <= 1_000_000.0 && value.fract() == 0.0
        })
        .map(|value| value as u64)
}

fn persist(
    file: &std::path::Path,
    time: u64,
    fingerprint: &str,
    staged: Option<u64>,
) -> rusqlite::Result<()> {
    let mut connection = database(file)?;
    let tx = connection.transaction()?;
    tx.execute(
        "INSERT OR REPLACE INTO tdarr_samples(time,fingerprint,staged) VALUES (?1,?2,?3)",
        rusqlite::params![time, fingerprint, staged],
    )?;
    tx.execute(
        "DELETE FROM tdarr_samples WHERE time < ?1",
        [time.saturating_sub(RETENTION)],
    )?;
    tx.commit()
}

/// Collects Tdarr Free counters without retaining worker names or file identities.
pub(super) async fn observe(c: &Shared, now: u64) {
    let settings = c.tdarr.read().await.clone();
    let Some(settings) = settings else {
        return;
    };
    let stats = tokio::time::timeout(
        std::time::Duration::from_secs(8),
        crate::tdarr::statistics(State(c.clone())),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .and_then(|Json(metrics)| serde_json::to_value(metrics).ok());
    let staged = stats
        .as_ref()
        .and_then(Value::as_array)
        .and_then(|items| metric(items));
    let current = c.tdarr.read().await.clone();
    if !current
        .as_ref()
        .is_some_and(|now| now.url == settings.url && now.api_key == settings.api_key)
    {
        return;
    }
    let fingerprint = super::queue::fingerprint("tdarr", &settings);
    let file = path(c);
    if !matches!(
        tokio::task::spawn_blocking(move || persist(&file, now, &fingerprint, staged)).await,
        Ok(Ok(()))
    ) {
        tracing::warn!("Tdarr monitoring snapshot could not be persisted");
    }
}

/// Retrieves 14-day staged counts only for the current Tdarr endpoint.
pub(super) async fn history(
    c: &Shared,
    now: u64,
) -> Option<crate::domain::predictive_tdarr::TdarrSignal> {
    let settings = c.tdarr.read().await.clone();
    let fingerprint = settings
        .as_ref()
        .map(|settings| super::queue::fingerprint("tdarr", settings));
    let file = path(c);
    tokio::task::spawn_blocking(move || -> rusqlite::Result<_> {
        let db = database(&file)?;
        let mut rows = Vec::new();
        if let Some(fingerprint) = fingerprint {
            let mut query = db.prepare(
                "SELECT time,staged FROM tdarr_samples
                 WHERE fingerprint=?1 AND time>=?2 ORDER BY time LIMIT 500",
            )?;
            let entries = query.query_map(
                rusqlite::params![fingerprint, now.saturating_sub(WINDOW)],
                |row| Ok((row.get::<_, u64>(0)?, row.get::<_, Option<u64>>(1)?)),
            )?;
            rows = entries.collect::<rusqlite::Result<Vec<_>>>()?;
        }
        Ok(crate::domain::predictive_tdarr::summarize(&rows, now))
    })
    .await
    .ok()
    .and_then(Result::ok)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pro_only_metric_and_fractional_staged_are_unknown() {
        assert_eq!(
            metric(&[json!({"id":"live.staged","status":"pro_required","value":12.0})]),
            None
        );
        assert_eq!(
            metric(&[json!({"id":"live.staged","status":"ok","value":2.5})]),
            None
        );
        assert_eq!(
            metric(&[json!({"id":"live.staged","status":"ok","value":0.0})]),
            Some(0)
        );
    }
}
