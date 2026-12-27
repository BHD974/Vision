//! Global Playback ownership checks for Recovery. No API route.
use super::*;
use std::io;

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Playback binding unavailable")
}

/// A server-derived binding, never accepted from an HTTP request.
pub(crate) struct Binding {
    key: String,
    settings: super::super::RadarrSettings,
    revision: u64,
}

impl Binding {
    /// Fresh guarded provider identity probe; no schedule lock across network.
    pub(crate) async fn verify(c: &Shared) -> io::Result<Self> {
        let revision = c.gateway.playback_revision.load(Ordering::SeqCst);
        let settings = c.plex.read().await.clone().ok_or_else(invalid)?;
        let mut access = snapshot::Access::Verify;
        let key = tokio::time::timeout(PAGE_TIMEOUT, access.key(c, &settings, revision))
            .await
            .map_err(|_| invalid())?
            .map_err(|_| invalid())?;
        Ok(Self {
            key,
            settings,
            revision,
        })
    }

    /// Caller holds schedule lock. Revalidate generation and durable binding.
    pub(crate) async fn current_path(&self, c: &Shared) -> io::Result<std::path::PathBuf> {
        if !snapshot::current(c, &self.settings, self.revision).await
            || !collector::recovery_binding(c, &self.key).await
        {
            return Err(invalid());
        }
        Ok(c.gateway.playback_path(&self.key))
    }
}

/// Validate schema and existing collection progress without migrations or writes.
pub(crate) fn validate_database(db: &Connection) -> io::Result<()> {
    for table in [
        "progress",
        "media",
        "catalogue_seen",
        "plays",
        "play_conflicts",
    ] {
        let exists: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name=? AND type='table')",
                [table],
                |row| row.get(0),
            )
            .map_err(|_| invalid())?;
        if !exists {
            return Err(invalid());
        }
    }
    let scan = store::progress(db)
        .map_err(|_| invalid())?
        .ok_or_else(invalid)?;
    if scan.generation.len() != 32
        || !scan.generation.bytes().all(|byte| byte.is_ascii_hexdigit())
        || scan.started == 0
    {
        return Err(invalid());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Json, Router};

    #[tokio::test]
    async fn fresh_identity_requires_matching_schedule_and_revision() {
        let fixture = Router::new().route(
            "/",
            get(|| async { Json(json!({"MediaContainer":{"machineIdentifier":"fixture"}})) }),
        );
        let (url, task) = crate::router_tests::test_server(fixture).await;
        let dir = std::env::temp_dir().join(format!(
            "vision-playback-binding-{}-{}",
            std::process::id(),
            crate::security::session::now()
        ));
        tokio::fs::create_dir(&dir).await.unwrap();
        let c = crate::router_tests::test_state(&dir);
        *c.plex.write().await = Some(crate::models::RadarrSettings {
            url: url.clone(),
            api_key: "fixture".into(),
        });
        let binding = Binding::verify(&c).await.unwrap();
        let guard = c.gateway.playback_schedule.lock().await;
        assert!(binding.current_path(&c).await.is_err());
        let scope = digest_token(&format!("{url}\0fixture"));
        let key = digest_token(&format!("fixture\0{url}\0fixture"));
        let mut plan = json!({
            "phase":"paused","scope":scope,"machine":"stale",
            "intervalSeconds":60,"pages":1,"next":0,"failures":0,
            "lastSuccess":null,"lastError":null,"progress":null
        });
        let path = dir.join("plex-global-schedule.json");
        tokio::fs::write(&path, serde_json::to_vec(&plan).unwrap())
            .await
            .unwrap();
        assert!(binding.current_path(&c).await.is_err());
        plan["machine"] = json!(key);
        tokio::fs::write(&path, serde_json::to_vec(&plan).unwrap())
            .await
            .unwrap();
        let db_path = c.gateway.playback_path(&key);
        assert_eq!(binding.current_path(&c).await.unwrap(), db_path);
        drop(guard);

        let mut db = Connection::open(&db_path).unwrap();
        db.pragma_update(None, "journal_mode", "WAL").unwrap();
        store::load(&mut db).unwrap();
        let scan = Scan {
            started: 1,
            ..Scan::default()
        };
        store::reset(&mut db, scan).unwrap();
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let capture = crate::storage::recovery_playback::capture_playback(&c, cancelled)
            .await
            .unwrap();
        assert!(capture.bytes().starts_with(b"SQLite format 3\0"));
        crate::storage::recovery_sqlite::validate_snapshot(
            capture.bytes(),
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            validate_database,
        )
        .unwrap();
        drop(db);

        let _guard = c.gateway.playback_schedule.lock().await;
        c.gateway.playback_revision.fetch_add(1, Ordering::SeqCst);
        assert!(binding.current_path(&c).await.is_err());
        task.abort();
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[test]
    fn only_initialized_global_schema_is_accepted() {
        let mut db = Connection::open_in_memory().unwrap();
        assert!(validate_database(&db).is_err());
        store::load(&mut db).unwrap();
        assert!(validate_database(&db).is_err());
        let scan = Scan {
            started: 1,
            ..Scan::default()
        };
        store::reset(&mut db, scan).unwrap();
        assert!(validate_database(&db).is_ok());
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let capture = crate::storage::recovery_sqlite::capture_sqlite(&mut db, &cancelled).unwrap();
        crate::storage::recovery_sqlite::validate_snapshot(
            capture.bytes(),
            cancelled.clone(),
            validate_database,
        )
        .unwrap();
        db.execute_batch("DROP TABLE plays").unwrap();
        let capture = crate::storage::recovery_sqlite::capture_sqlite(&mut db, &cancelled).unwrap();
        assert!(crate::storage::recovery_sqlite::validate_snapshot(
            capture.bytes(),
            cancelled,
            validate_database,
        )
        .is_err());
    }
}
