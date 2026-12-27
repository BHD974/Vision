//! Independent, read-only Plex catalogue and playback aggregation.
use super::{client, history_ids, Shared};
use crate::gateway::digest_token;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::time::Duration;

#[path = "global_coverage.rs"]
mod coverage;
#[path = "global_query.rs"]
mod query;
#[cfg(test)]
#[path = "global_query_tests.rs"]
mod query_tests;
#[cfg(target_os = "linux")]
#[path = "global_recovery.rs"]
pub(crate) mod recovery;
#[cfg(test)]
#[path = "global_schedule_tests.rs"]
mod schedule_tests;
#[path = "global_snapshot.rs"]
mod snapshot;
#[path = "global_store.rs"]
mod store;
#[cfg(test)]
#[path = "global_tests.rs"]
mod tests;

#[path = "global_collector.rs"]
pub(crate) mod collector;
pub(crate) use collector::indexed;
pub(crate) use query::schema;

const PAGE: u64 = 50;
const STEPS: usize = 8;
const LARGE_PASS_STEPS: usize = 48;
const LARGE_SOURCE_ROWS: u64 = 2_000;
const PASS: Duration = Duration::from_secs(10);
const PAGE_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Movie,
    Series,
    Episode,
    History,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Movie => "movie",
            Self::Series => "series",
            Self::Episode => "episode",
            Self::History => "history",
        }
    }
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
struct Task {
    library: i64,
    kind: Kind,
    #[serde(default)]
    cursor: Cursor,
    #[serde(default)]
    coverage_incomplete: bool,
}

#[derive(Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
struct Cursor {
    previous: Option<String>,
    offset: u64,
    total: Option<u64>,
}

#[derive(Default, Deserialize, Serialize, PartialEq, Eq)]
struct Scan {
    #[serde(default)]
    generation: String,
    tasks: Vec<Task>,
    #[serde(default)]
    last_was_history: bool,
    // Legacy single-task cursor, migrated on load.
    previous: Option<String>,
    offset: u64,
    total: Option<u64>,
    started: u64,
    updated: u64,
    skipped: u64,
    uncertain: bool,
    events: u64,
    titles: u64,
    #[serde(default)]
    catalogue_updated: Option<u64>,
    #[serde(default)]
    history_updated: Option<u64>,
    #[serde(default)]
    history_tail_rows: Option<u64>,
    #[serde(default)]
    catalogue_refresh: bool,
    #[serde(default)]
    catalogue_refresh_tracked: bool,
    #[serde(default)]
    source_tracking: bool,
    #[serde(default)]
    completed_sources: Vec<Task>,
    #[serde(default)]
    failed_sources: Vec<(i64, Kind)>,
}

impl Scan {
    fn migrate_cursor(&mut self) {
        if let Some(task) = self.tasks.last_mut() {
            if self.offset > 0 || self.previous.is_some() || self.total.is_some() {
                task.cursor = Cursor {
                    previous: self.previous.take(),
                    offset: std::mem::take(&mut self.offset),
                    total: self.total.take(),
                };
            }
        }
    }

    fn next_task(&self, failed: &[(i64, Kind)]) -> Option<usize> {
        let eligible = |task: &Task| !failed.contains(&(task.library, task.kind));
        let history = self
            .tasks
            .iter()
            .rposition(|task| task.kind == Kind::History && eligible(task));
        let catalogue = self
            .tasks
            .iter()
            .rposition(|task| task.kind != Kind::History && eligible(task));
        if self.last_was_history {
            catalogue.or(history)
        } else {
            history.or(catalogue)
        }
    }
}

fn positive(v: &Value) -> Option<i64> {
    v.as_i64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| *n > 0)
}

fn sections(data: &Value) -> Option<Scan> {
    let container = &data["MediaContainer"];
    let rows = match container["Directory"].as_array() {
        Some(rows) => rows.as_slice(),
        None if container["size"] == 0 && container["Directory"].is_null() => &[],
        None => return None,
    };
    if rows.len() > 256 {
        return None;
    }
    let mut scan = Scan {
        last_was_history: true,
        source_tracking: true,
        ..Scan::default()
    };
    let mut seen = std::collections::HashSet::new();
    for row in rows {
        let kinds: &[Kind] = match row["type"].as_str()? {
            "movie" => &[Kind::Movie],
            "show" => &[Kind::Series, Kind::Episode],
            _ => continue,
        };
        let library = positive(&row["key"])?;
        if !seen.insert(library) {
            return None;
        }
        for &kind in kinds {
            scan.tasks.push(Task {
                library,
                kind,
                cursor: Cursor::default(),
                coverage_incomplete: false,
            });
        }
    }
    scan.tasks.push(Task {
        library: 0,
        kind: Kind::History,
        cursor: Cursor::default(),
        coverage_incomplete: false,
    });
    scan.tasks.reverse();
    scan.uncertain = container["size"].as_u64() != Some(rows.len() as u64)
        || (!container["totalSize"].is_null() && container["totalSize"].as_u64().is_none())
        || container["totalSize"]
            .as_u64()
            .is_some_and(|n| n != rows.len() as u64);
    scan.started = crate::security::session::now();
    Some(scan)
}

fn page_path(task: &Task, offset: u64) -> String {
    let section = task.library;
    let base = match task.kind {
        Kind::Movie => format!("/library/sections/{section}/all?type=1"),
        Kind::Series => format!("/library/sections/{section}/all?type=2"),
        Kind::Episode => format!("/library/sections/{section}/all?type=4"),
        Kind::History => "/status/sessions/history/all?sort=viewedAt%3Aasc".to_owned(),
    };
    format!("{base}&X-Plex-Container-Start={offset}&X-Plex-Container-Size={PAGE}")
}

fn unavailable(reason: &str) -> Value {
    let state = match reason {
        "indexNotStarted" => "notStarted",
        "indexBusy" => "busy",
        _ => "error",
    };
    json!({"availability":"unavailable","reason":reason,"coverage":"unknown",
        "scanState":state,"scanTraversalFinished":false,"coverageComplete":false,
        "queryCoverageComplete":false,"progressPercent":null,
        "absenceProvesUnwatched":false,"items":[]})
}

async fn open_index(path: std::path::PathBuf) -> Option<Connection> {
    tokio::task::spawn_blocking(move || {
        let db = Connection::open(path).ok()?;
        db.busy_timeout(Duration::from_secs(2)).ok()?;
        db.pragma_update(None, "journal_mode", "WAL").ok()?;
        Some(db)
    })
    .await
    .ok()?
}

async fn database<T, F>(mut db: Connection, work: F) -> Option<(Connection, T)>
where
    T: Send + 'static,
    F: FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
{
    tokio::task::spawn_blocking(move || {
        let value = work(&mut db).ok()?;
        Some((db, value))
    })
    .await
    .ok()?
}

/// Validates the scope and query before touching the local index or Plex.
pub(crate) async fn report(c: Shared, input: Value, personal: bool) -> Option<Value> {
    let args = query::parse(input, personal)?;
    let result = run(&c, args).await;
    Some(result.unwrap_or_else(|| unavailable("indexUnavailable")))
}

#[path = "global_reconcile.rs"]
mod reconcile;

#[path = "global_traversal.rs"]
mod traversal;
use traversal::run;
