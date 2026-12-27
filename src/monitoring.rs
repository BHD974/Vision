use super::*;

#[path = "monitoring/queue.rs"]
mod queue;
#[path = "monitoring/storage.rs"]
mod storage;
#[path = "monitoring/tdarr.rs"]
mod tdarr_history;

#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Sample {
    time: u64,
    plex: Option<Counts>,
    quven: Option<Counts>,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Counts {
    sessions: usize,
    playing: Option<usize>,
    paused: Option<usize>,
    transcodes: Option<usize>,
    bandwidth_kbps: Option<u64>,
}

fn counts(items: &[Value], plex: bool) -> Counts {
    let count_state = |state: &str| {
        items
            .iter()
            .filter(|v| v["state"].as_str() == Some(state))
            .count()
    };
    let bandwidth = if plex {
        items
            .iter()
            .try_fold(0u64, |sum, v| sum.checked_add(v["bandwidthKbps"].as_u64()?))
    } else {
        items
            .iter()
            .try_fold(0u64, |sum, v| sum.checked_add(v["bitrateKbps"].as_u64()?))
    };
    Counts {
        sessions: items.len(),
        playing: (plex && items.iter().all(|v| v["state"].is_string()))
            .then(|| count_state("playing")),
        paused: (plex && items.iter().all(|v| v["state"].is_string()))
            .then(|| count_state("paused")),
        transcodes: items
            .iter()
            .all(|v| {
                if plex {
                    matches!(
                        v["mode"].as_str(),
                        Some("transcode" | "direct_play" | "direct_stream")
                    )
                } else {
                    match v["playbackMethod"].as_str() {
                        Some(method) => {
                            matches!(method, "DirectPlay" | "DirectStream" | "Transcode")
                        }
                        None => v["playbackMethod"].is_null() && v["isTranscoding"].is_boolean(),
                    }
                }
            })
            .then(|| {
                items
                    .iter()
                    .filter(|v| {
                        if plex {
                            v["mode"] == "transcode"
                        } else if v["playbackMethod"].is_string() {
                            v["playbackMethod"] == "Transcode"
                        } else {
                            v["isTranscoding"] == true
                        }
                    })
                    .count()
            }),
        bandwidth_kbps: bandwidth,
    }
}

fn path(c: &Config) -> PathBuf {
    c.plex_file.with_file_name("monitoring.sqlite3")
}

const RETENTION_SECONDS: u64 = 366 * 86400;

fn database(path: &std::path::Path) -> rusqlite::Result<rusqlite::Connection> {
    let db = rusqlite::Connection::open(path)?;
    db.busy_timeout(std::time::Duration::from_secs(5))?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS samples (
            time INTEGER PRIMARY KEY, payload TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS playback_history (
            source TEXT NOT NULL, server TEXT NOT NULL, event TEXT NOT NULL,
            payload TEXT NOT NULL, observed INTEGER NOT NULL,
            PRIMARY KEY(source, server, event)
        );
        CREATE TABLE IF NOT EXISTS queue_samples (
            time INTEGER NOT NULL, source TEXT NOT NULL,
            fingerprint TEXT NOT NULL, queued INTEGER NOT NULL,
            PRIMARY KEY(time,source)
        );
        CREATE TABLE IF NOT EXISTS storage_samples (
            time INTEGER NOT NULL, source TEXT NOT NULL,
            fingerprint TEXT NOT NULL, complete_bytes INTEGER,
            PRIMARY KEY(time,source)
        );
        CREATE TABLE IF NOT EXISTS tdarr_samples (
            time INTEGER PRIMARY KEY,
            fingerprint TEXT NOT NULL,
            staged INTEGER
        );",
    )?;
    Ok(db)
}

fn persist(path: &std::path::Path, sample: &Sample) -> rusqlite::Result<()> {
    let mut db = database(path)?;
    let tx = db.transaction()?;
    let payload = serde_json::to_string(sample)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    tx.execute(
        "INSERT OR REPLACE INTO samples(time,payload) VALUES (?1,?2)",
        rusqlite::params![sample.time, payload],
    )?;
    tx.execute(
        "DELETE FROM samples WHERE time < ?1",
        [sample.time.saturating_sub(RETENTION_SECONDS)],
    )?;
    tx.commit()
}

fn read_samples(path: &std::path::Path, since: u64, stride: u64) -> rusqlite::Result<Vec<Sample>> {
    let db = database(path)?;
    let mut stmt = db.prepare(
        "SELECT payload FROM samples WHERE time IN (SELECT MAX(time) FROM samples WHERE time >= ?1 GROUP BY time / ?2) ORDER BY time",
    )?;
    let rows = stmt.query_map([since, stride], |row| {
        let payload: String = row.get(0)?;
        serde_json::from_str(&payload).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })
    })?;
    rows.collect()
}

fn history_key(source: &str, item: &Value) -> Option<String> {
    if source == "plex" {
        return item["historyId"]
            .as_str()
            .filter(|id| !id.is_empty() && id.len() <= 256)
            .map(str::to_owned);
    }
    // Quven does not expose a native event identifier yet.
    let parts = ["mediaId", "startedUtc", "endedUtc"];
    let values: Option<Vec<_>> = parts
        .iter()
        .map(|key| {
            item[*key]
                .as_str()
                .filter(|v| !v.is_empty() && v.len() <= 256)
        })
        .collect();
    Some(crate::security::crypto::lower_hex(&Sha256::digest(
        serde_json::to_vec(&values?).ok()?,
    )))
}

fn persist_history(
    path: &std::path::Path,
    source: &str,
    server: &str,
    items: &[Value],
    now: u64,
) -> rusqlite::Result<()> {
    let mut db = database(path)?;
    let tx = db.transaction()?;
    for item in items {
        let Some(key) = history_key(source, item) else {
            continue;
        };
        tx.execute(
            "INSERT INTO playback_history(source,server,event,payload,observed)
             VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(source,server,event) DO UPDATE SET
             payload = json_patch(playback_history.payload, excluded.payload)
             WHERE excluded.observed >= playback_history.observed",
            rusqlite::params![source, server, key, item.to_string(), now],
        )?;
    }
    tx.execute(
        "DELETE FROM playback_history WHERE observed < ?1",
        [now.saturating_sub(RETENTION_SECONDS)],
    )?;
    tx.commit()
}

async fn history_snapshot(c: Shared, source: &str, now: u64, offset: u64) -> bool {
    let (server, page) = if source == "plex" {
        let Ok(Json(before)) = plex::overview(State(c.clone())).await else {
            return false;
        };
        let Ok(Json(page)) = plex::playback_history(State(c.clone()), Path(offset)).await else {
            return false;
        };
        let Ok(Json(after)) = plex::overview(State(c.clone())).await else {
            return false;
        };
        let id = &before["server"]["machineIdentifier"];
        if id != &after["server"]["machineIdentifier"] {
            return false;
        }
        (id.as_str().map(str::to_owned), page)
    } else {
        let Ok(Json(before)) = quven::server(State(c.clone())).await else {
            return false;
        };
        let Ok(Json(page)) = quven::history(State(c.clone()), Path(offset)).await else {
            return false;
        };
        let Ok(Json(after)) = quven::server(State(c.clone())).await else {
            return false;
        };
        if before.server_id != after.server_id {
            return false;
        }
        let Ok(page) = serde_json::to_value(page) else {
            return false;
        };
        (Some(before.server_id), page)
    };
    let (Some(server), Some(items)) = (server, page["items"].as_array()) else {
        return false;
    };
    let more = if source == "plex" {
        page["nextOffset"].as_u64().is_some()
    } else {
        page["totalCount"].as_u64().is_some_and(|n| offset + 50 < n)
    };
    let file = path(&c);
    let source = source.to_owned();
    let items = items.clone();
    if !matches!(
        tokio::task::spawn_blocking(move || persist_history(&file, &source, &server, &items, now))
            .await,
        Ok(Ok(()))
    ) {
        tracing::warn!("Monitoring history could not be persisted");
        return false;
    }
    more
}

pub(crate) async fn collect(c: Shared) {
    let mut last_history = 0u64;
    let mut last_queues = 0u64;
    let mut last_storage = 0u64;
    let mut storage_task: Option<tokio::task::JoinHandle<()>> = None;
    let mut offsets = [50u64; 2];
    let mut interval = tokio::time::interval(std::time::Duration::from_secs(60));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        let (p, q) = tokio::join!(
            plex::active_sessions(State(c.clone())),
            quven::sessions(State(c.clone()))
        );
        let plex = p
            .ok()
            .and_then(|Json(v)| v["sessions"].as_array().map(|items| counts(items, true)));
        let quven = q
            .ok()
            .and_then(|Json(v)| serde_json::to_value(v).ok())
            .and_then(|v| v["items"].as_array().map(|items| counts(items, false)));
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        if time.saturating_sub(last_history) >= 300 {
            last_history = time;
            tokio::join!(
                history_snapshot(c.clone(), "plex", time, 0),
                history_snapshot(c.clone(), "quven", time, 0)
            );
            let (p, q) = tokio::join!(
                history_snapshot(c.clone(), "plex", time, offsets[0]),
                history_snapshot(c.clone(), "quven", time, offsets[1])
            );
            for (offset, more) in offsets.iter_mut().zip([p, q]) {
                *offset = if more && *offset < 10_000 {
                    *offset + 50
                } else {
                    50
                };
            }
        }
        if time.saturating_sub(last_queues) >= 3600 {
            last_queues = time;
            tokio::join!(queue::observe(&c, time), tdarr_history::observe(&c, time));
        }
        if time.saturating_sub(last_storage) >= 86400
            && storage_task
                .as_ref()
                .is_none_or(tokio::task::JoinHandle::is_finished)
        {
            last_storage = time;
            let state = c.clone();
            storage_task = Some(tokio::spawn(async move {
                storage::observe(&state, time).await;
            }));
        }
        let file = path(&c);
        let sample = Sample { time, plex, quven };
        if !matches!(
            tokio::task::spawn_blocking(move || persist(&file, &sample)).await,
            Ok(Ok(()))
        ) {
            tracing::warn!("Monitoring samples could not be persisted");
        }
    }
}

#[path = "monitoring/samples.rs"]
mod samples_api;
pub(crate) use samples_api::samples;

#[path = "monitoring/analytics.rs"]
mod analytics_api;
pub(crate) use analytics_api::analytics;

#[path = "monitoring/predictive.rs"]
mod predictive;
pub(crate) use predictive::predictive_summary;

pub(crate) async fn archived_history(
    State(c): State<Shared>,
    Path(source): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let server = match source.as_str() {
        "plex" => {
            let Json(info) = plex::overview(State(c.clone())).await?;
            info["server"]["machineIdentifier"]
                .as_str()
                .map(str::to_owned)
        }
        "quven" => {
            let Json(info) = quven::server(State(c.clone())).await?;
            Some(info.server_id)
        }
        _ => return Err(error(StatusCode::BAD_REQUEST, "Source inconnue")),
    }
    .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Serveur non identifié"))?;
    let is_plex = source == "plex";
    let file = path(&c);
    let items = tokio::task::spawn_blocking(move || -> rusqlite::Result<Vec<Value>> {
        let db = database(&file)?;
        let mut stmt = db.prepare(
            "SELECT payload FROM playback_history WHERE source = ?1 AND server = ?2
             ORDER BY CASE WHEN source = 'plex' THEN json_extract(payload,'$.viewedAt')
             ELSE unixepoch(json_extract(payload,'$.endedUtc')) END DESC LIMIT 1000",
        )?;
        let rows = stmt.query_map(rusqlite::params![source, server], |row| {
            let payload: String = row.get(0)?;
            serde_json::from_str(&payload).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })
        })?;
        rows.collect()
    })
    .await
    .ok()
    .and_then(Result::ok)
    .ok_or_else(|| error(StatusCode::INTERNAL_SERVER_ERROR, "Historique indisponible"))?;
    let mut archive = json!({"items":items,"limit":1000});
    if is_plex {
        plex::enrich_archive_history(&c, &mut archive).await;
    }
    Ok(Json(archive))
}

#[cfg(test)]
#[path = "monitoring/tests.rs"]
mod tests;
