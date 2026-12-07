use super::*;

/// Retention is deliberately longer than the 30-day observation window.
const RETENTION: u64 = 60 * 86400;
const WINDOW: u64 = 30 * 86400;

fn record(
    file: &std::path::Path,
    at: u64,
    values: &[(&str, String, Option<u64>)],
) -> rusqlite::Result<()> {
    let mut connection = database(file)?;
    let tx = connection.transaction()?;
    for (source, fingerprint, complete_bytes) in values {
        let bytes = complete_bytes.and_then(|value| i64::try_from(value).ok());
        tx.execute(
            "INSERT OR REPLACE INTO storage_samples(time,source,fingerprint,complete_bytes)
             VALUES (?1,?2,?3,?4)",
            rusqlite::params![at, source, fingerprint, bytes],
        )?;
    }
    tx.execute(
        "DELETE FROM storage_samples WHERE time < ?1",
        [at.saturating_sub(RETENTION)],
    )?;
    tx.commit()
}

/// Takes daily complete logical inventories; never inspects NAS disks.
pub(super) async fn observe(c: &Shared, now: u64) {
    let radarr = c.settings.read().await.clone();
    let sonarr = c.sonarr.read().await.clone();
    let (radarr_result, sonarr_result) = tokio::join!(
        tokio::time::timeout(
            std::time::Duration::from_secs(30),
            crate::radarr_catalog::radarr_movies(State(c.clone()))
        ),
        tokio::time::timeout(
            std::time::Duration::from_secs(135),
            crate::sonarr_catalog::sonarr_storage(State(c.clone()))
        )
    );
    let current_radarr = c.settings.read().await.clone();
    let current_sonarr = c.sonarr.read().await.clone();
    let mut values = Vec::new();
    if let (Some(before), Some(after), Ok(Ok(Json(value)))) =
        (radarr.as_ref(), current_radarr.as_ref(), radarr_result)
    {
        if before.url == after.url && before.api_key == after.api_key {
            values.push((
                "radarr",
                super::queue::fingerprint("radarr", before),
                value
                    .pointer("/storage/completeBytes")
                    .and_then(Value::as_u64),
            ));
        }
    }
    if let (Some(before), Some(after), Ok(Ok(Json(value)))) =
        (sonarr.as_ref(), current_sonarr.as_ref(), sonarr_result)
    {
        if before.url == after.url && before.api_key == after.api_key {
            values.push((
                "sonarr",
                super::queue::fingerprint("sonarr", before),
                value
                    .pointer("/storage/completeBytes")
                    .and_then(Value::as_u64),
            ));
        }
    }
    let file = path(c);
    if !matches!(
        tokio::task::spawn_blocking(move || record(&file, now, &values)).await,
        Ok(Ok(()))
    ) {
        tracing::warn!("Storage monitoring snapshot could not be persisted");
    }
}

/// Loads source-local complete inventories without returning paths or file names.
pub(super) async fn history(
    c: &Shared,
    now: u64,
) -> Option<Vec<crate::domain::predictive_storage::StorageSignal>> {
    let radarr = c.settings.read().await.clone();
    let sonarr = c.sonarr.read().await.clone();
    let sources = [
        (
            "radarr",
            radarr
                .as_ref()
                .map(|settings| super::queue::fingerprint("radarr", settings)),
        ),
        (
            "sonarr",
            sonarr
                .as_ref()
                .map(|settings| super::queue::fingerprint("sonarr", settings)),
        ),
    ];
    let file = path(c);
    tokio::task::spawn_blocking(move || -> rusqlite::Result<_> {
        let db = database(&file)?;
        let mut output = Vec::new();
        for (source, fingerprint) in sources {
            let mut rows = Vec::new();
            if let Some(fingerprint) = fingerprint {
                let mut statement = db.prepare(
                    "SELECT time,complete_bytes FROM storage_samples
                     WHERE source=?1 AND fingerprint=?2 AND time>=?3
                     ORDER BY time LIMIT 80",
                )?;
                let entries = statement.query_map(
                    rusqlite::params![source, fingerprint, now.saturating_sub(WINDOW)],
                    |row| Ok((row.get::<_, u64>(0)?, row.get::<_, Option<u64>>(1)?)),
                )?;
                rows = entries.collect::<rusqlite::Result<Vec<_>>>()?;
            }
            output.push(crate::domain::predictive_storage::summarize(
                source, &rows, now,
            ));
        }
        Ok(output)
    })
    .await
    .ok()
    .and_then(Result::ok)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn database_accepts_missing_sizes_without_promoting_them_to_zero() {
        let path = std::env::temp_dir().join(format!(
            "arrmanager-predictive-storage-{}.sqlite3",
            std::process::id()
        ));
        record(&path, 1_000_000, &[("radarr", "test".into(), None)]).unwrap();
        let db = database(&path).unwrap();
        let missing: Option<u64> = db
            .query_row("SELECT complete_bytes FROM storage_samples", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(missing, None);
        drop(db);
        let _ = std::fs::remove_file(path);
    }
}
