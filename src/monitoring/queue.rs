use super::*;
use crate::arr_client::{ArrClient, ReadErrors};
use crate::models::RadarrSettings;
use sha2::{Digest, Sha256};

const ERRORS: ReadErrors = ReadErrors {
    transport: "File de téléchargement inaccessible",
    status: "Accès à la file refusé",
    json: "Données de file invalides",
};
const RETENTION: u64 = 30 * 86400;
const MAX_COUNT: u64 = 1_000_000;

pub(super) fn fingerprint(source: &str, settings: &RadarrSettings) -> String {
    crate::security::crypto::lower_hex(&Sha256::digest(
        format!("{source}:{}", settings.url).as_bytes(),
    ))
}

async fn count(c: &Shared, settings: &RadarrSettings) -> Option<u64> {
    let get = async {
        let client = ArrClient::new(settings, c.network_policy).await.ok()?;
        let data: Value = client
            .get_json_with_text_query("/api/v3/queue", &[("page", "1"), ("pageSize", "1")], ERRORS)
            .await
            .ok()?;
        if data.get("page").and_then(Value::as_u64) != Some(1) {
            return None;
        }
        let total = data.get("totalRecords").and_then(Value::as_u64)?;
        let records = data.get("records").and_then(Value::as_array)?;
        (total <= MAX_COUNT && records.len() <= 1 && (total == 0) == records.is_empty())
            .then_some(total)
    };
    tokio::time::timeout(std::time::Duration::from_secs(8), get)
        .await
        .ok()
        .flatten()
}

fn persist(
    file: &std::path::Path,
    time: u64,
    observations: &[(&str, String, u64)],
) -> rusqlite::Result<()> {
    let mut db = database(file)?;
    let tx = db.transaction()?;
    for (source, identity, queued) in observations {
        tx.execute(
            "INSERT OR REPLACE INTO queue_samples(time,source,fingerprint,queued)
             VALUES (?1,?2,?3,?4)",
            rusqlite::params![time, source, identity, queued],
        )?;
    }
    tx.execute(
        "DELETE FROM queue_samples WHERE time < ?1",
        [time.saturating_sub(RETENTION)],
    )?;
    tx.commit()
}

/// Collects only service-local aggregate queue counts, never download titles.
pub(super) async fn observe(c: &Shared, now: u64) {
    let radarr = c.settings.read().await.clone();
    let sonarr = c.sonarr.read().await.clone();
    let (radarr_count, sonarr_count) = tokio::join!(
        async {
            if let Some(ref settings) = radarr {
                count(c, settings).await
            } else {
                None
            }
        },
        async {
            if let Some(ref settings) = sonarr {
                count(c, settings).await
            } else {
                None
            }
        }
    );
    let mut rows = Vec::new();
    if let (Some(settings), Some(count)) = (radarr.as_ref(), radarr_count) {
        rows.push(("radarr", fingerprint("radarr", settings), count));
    }
    if let (Some(settings), Some(count)) = (sonarr.as_ref(), sonarr_count) {
        rows.push(("sonarr", fingerprint("sonarr", settings), count));
    }
    let file = path(c);
    if !matches!(
        tokio::task::spawn_blocking(move || persist(&file, now, &rows)).await,
        Ok(Ok(()))
    ) {
        tracing::warn!("Queue history could not be persisted");
    }
}

/// Loads the last two weeks, excluding history from a reconfigured server URL.
pub(super) async fn history(
    c: &Shared,
    now: u64,
) -> Option<Vec<crate::domain::predictive::QueueSignal>> {
    let radarr = c.settings.read().await.clone();
    let sonarr = c.sonarr.read().await.clone();
    let sources = [
        (
            "radarr",
            radarr
                .as_ref()
                .map(|settings| fingerprint("radarr", settings)),
        ),
        (
            "sonarr",
            sonarr
                .as_ref()
                .map(|settings| fingerprint("sonarr", settings)),
        ),
    ];
    let file = path(c);
    tokio::task::spawn_blocking(move || -> rusqlite::Result<_> {
        let db = database(&file)?;
        let mut output = Vec::new();
        for (source, identity) in sources {
            let mut rows = Vec::new();
            if let Some(identity) = identity {
                let mut statement = db.prepare(
                    "SELECT time,queued FROM queue_samples
                     WHERE source=?1 AND fingerprint=?2 AND time>=?3
                     ORDER BY time LIMIT 500",
                )?;
                let data = statement.query_map(
                    rusqlite::params![source, identity, now.saturating_sub(14 * 86400)],
                    |row| Ok((row.get::<_, u64>(0)?, row.get::<_, u64>(1)?)),
                )?;
                rows = data.collect::<rusqlite::Result<Vec<_>>>()?;
            }
            output.push(crate::domain::predictive::queue_signal(source, &rows, now));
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
    fn fingerprint_is_server_scoped_without_serializing_settings() {
        let first = RadarrSettings {
            url: "http://localhost:7878".into(),
            api_key: "secret".into(),
        };
        let second = RadarrSettings {
            url: "http://localhost:8989".into(),
            api_key: "secret".into(),
        };
        let a = fingerprint("radarr", &first);
        assert_ne!(a, fingerprint("radarr", &second));
        assert_ne!(a, fingerprint("sonarr", &first));
        assert!(!a.contains("localhost"));
        assert!(!a.contains("secret"));
    }
}
