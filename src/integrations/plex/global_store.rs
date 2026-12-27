use super::*;

/// Serializes a local write with schedule and settings changes until SQLite settles.
/// The blocking task owns the lock even if its async caller is dropped.
pub(super) async fn commit<T, F>(
    c: &Shared,
    revision: u64,
    db: Connection,
    work: F,
) -> Option<(Connection, T)>
where
    T: Send + 'static,
    F: FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
{
    let c = c.clone();
    database(db, move |db| {
        let _guard = c.gateway.playback_schedule.blocking_lock();
        if c.gateway.playback_revision.load(Ordering::SeqCst) != revision {
            return Err(rusqlite::Error::InvalidQuery);
        }
        work(db)
    })
    .await
}

/// Allows already queued administrator controls to settle before the next page.
pub(super) async fn current_revision(c: &Shared, revision: u64) -> bool {
    let _guard = c.gateway.playback_schedule.lock().await;
    c.gateway.playback_revision.load(Ordering::SeqCst) == revision
}

pub(super) fn load(db: &mut Connection) -> rusqlite::Result<Option<Scan>> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS progress(id INTEGER PRIMARY KEY, body TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS media(
           id INTEGER PRIMARY KEY, library INTEGER, kind TEXT, title TEXT, year INTEGER,
           parent INTEGER, genres TEXT, bytes INTEGER, season INTEGER, episode INTEGER);
         CREATE INDEX IF NOT EXISTS by_parent ON media(parent);
         CREATE TABLE IF NOT EXISTS catalogue_seen(id INTEGER PRIMARY KEY);
         CREATE TABLE IF NOT EXISTS plays(
           event TEXT PRIMARY KEY, media INTEGER, viewer TEXT, stamp INTEGER);
         CREATE INDEX IF NOT EXISTS by_media ON plays(media,viewer,stamp);
         CREATE TABLE IF NOT EXISTS play_conflicts(
           event TEXT NOT NULL, media INTEGER NOT NULL, PRIMARY KEY(event,media));
         CREATE INDEX IF NOT EXISTS conflict_media ON play_conflicts(media);",
    )?;
    progress(db)
}

pub(super) fn progress(db: &Connection) -> rusqlite::Result<Option<Scan>> {
    let body: Option<String> = db
        .query_row("SELECT body FROM progress WHERE id=1", [], |r| r.get(0))
        .optional()?;
    body.map(|s| {
        let mut scan: Scan = serde_json::from_str(&s).map_err(|_| rusqlite::Error::InvalidQuery)?;
        scan.migrate_cursor();
        if scan.tasks.is_empty() && reconcile::boundary(&scan).is_none() {
            scan.uncertain = true;
        }
        Ok(scan)
    })
    .transpose()
}

pub(super) fn save(db: &Connection, scan: &Scan) -> rusqlite::Result<()> {
    let body = serde_json::to_string(scan).map_err(|_| rusqlite::Error::InvalidQuery)?;
    db.execute("REPLACE INTO progress VALUES(1,?)", [body])?;
    Ok(())
}

pub(super) fn reset(db: &mut Connection, mut scan: Scan) -> rusqlite::Result<Scan> {
    let tx = db.transaction()?;
    scan.generation = tx.query_row("SELECT hex(randomblob(16))", [], |row| row.get(0))?;
    tx.execute_batch(
        "DELETE FROM media; DELETE FROM plays; DELETE FROM play_conflicts; DELETE FROM catalogue_seen;",
    )?;
    save(&tx, &scan)?;
    tx.commit()?;
    Ok(scan)
}

pub(super) fn viewer(salt: &str, id: u64) -> String {
    digest_token(&format!("{salt}:viewer:{id}"))
}

fn logical_bytes(row: &Value) -> Option<i64> {
    let mut total = 0_i64;
    let mut seen = std::collections::HashMap::new();
    for version in row["Media"].as_array()? {
        let parts = version["Part"].as_array()?;
        if parts.is_empty() {
            return None;
        }
        for part in parts {
            let id = positive(&part["id"])?;
            let bytes = positive(&part["size"])?;
            match seen.insert(id, bytes) {
                Some(previous) if previous != bytes => return None,
                Some(_) => {}
                None => total = total.checked_add(bytes)?,
            }
        }
    }
    (total > 0).then_some(total)
}

fn insert_media(
    db: &Connection,
    task: &Task,
    row: &Value,
    refresh: bool,
) -> rusqlite::Result<bool> {
    let Some(id) = positive(&row["ratingKey"]) else {
        return Ok(false);
    };
    let expected = match task.kind {
        Kind::Movie => "movie",
        Kind::Series => "show",
        Kind::Episode => "episode",
        Kind::History => return Ok(false),
    };
    let Some(title) = row["title"].as_str().filter(|s| !s.trim().is_empty()) else {
        return Ok(false);
    };
    if row["type"] != expected || title.len() > 1024 || title.chars().any(char::is_control) {
        return Ok(false);
    }
    let parent = positive(&row["grandparentRatingKey"]);
    if task.kind == Kind::Episode && parent.is_none() {
        return Ok(false);
    }
    let genres: Vec<_> = row["Genre"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| g["tag"].as_str())
        .filter(|s| s.len() <= 120 && !s.chars().any(char::is_control))
        .take(64)
        .map(str::to_lowercase)
        .collect();
    let sql = if refresh {
        "INSERT INTO media VALUES(?,?,?,?,?,?,?,?,?,?)
         ON CONFLICT(id) DO UPDATE SET title=excluded.title,year=excluded.year,
         genres=excluded.genres,bytes=excluded.bytes,season=excluded.season,episode=excluded.episode
         WHERE media.library=excluded.library AND media.kind=excluded.kind
         AND media.parent IS excluded.parent"
    } else {
        "INSERT OR IGNORE INTO media VALUES(?,?,?,?,?,?,?,?,?,?)"
    };
    let mut insert = db.prepare_cached(sql)?;
    let inserted = insert.execute(params![
        id,
        task.library,
        task.kind.name(),
        title,
        positive(&row["year"]),
        parent,
        json!(genres).to_string(),
        logical_bytes(row),
        row["parentIndex"].as_i64(),
        row["index"].as_i64()
    ])?;
    if refresh && inserted == 1 {
        let seen = db.execute("INSERT OR IGNORE INTO catalogue_seen VALUES(?)", [id])?;
        return Ok(seen == 1);
    }
    Ok(inserted == 1)
}

fn insert_play(db: &Connection, row: &Value, salt: &str) -> rusqlite::Result<bool> {
    if matches!(row["type"].as_str(), Some("track" | "clip" | "photo")) {
        return Ok(true);
    }
    let Some(event) = history_ids::event_id(row) else {
        return Ok(false);
    };
    let Some(id) = positive(&row["ratingKey"]) else {
        return Ok(false);
    };
    let stamp = positive(&row["viewedAt"]);
    let account = positive(&row["accountID"]).map(|n| viewer(salt, n as u64));
    let event = digest_token(&format!("{salt}:event:{event}"));
    let previous: Option<(i64, Option<String>, Option<i64>)> = db
        .query_row(
            "SELECT media,viewer,stamp FROM plays WHERE event=?",
            [&event],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let conflict: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM play_conflicts WHERE event=?)",
        [&event],
        |r| r.get(0),
    )?;
    if conflict
        || previous
            .as_ref()
            .is_some_and(|p| p != &(id, account.clone(), stamp))
    {
        if let Some((old_id, _, _)) = previous {
            db.execute(
                "INSERT OR IGNORE INTO play_conflicts VALUES(?,?)",
                params![event, old_id],
            )?;
        }
        db.execute(
            "INSERT OR IGNORE INTO play_conflicts VALUES(?,?)",
            params![event, id],
        )?;
        db.execute("DELETE FROM plays WHERE event=?", [&event])?;
        return Ok(false);
    }
    let mut insert = db.prepare_cached("INSERT OR IGNORE INTO plays VALUES(?,?,?,?)")?;
    let inserted = insert.execute(params![event, id, account, stamp])?;
    Ok(inserted == 1 && stamp.is_some() && account.is_some())
}

pub(super) fn record_failures(
    db: &mut Connection,
    mut scan: Scan,
    failed: &[(i64, Kind)],
) -> rusqlite::Result<Scan> {
    let tx = db.transaction()?;
    if progress(&tx)?.as_ref() != Some(&scan) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    for &identity in failed {
        if scan
            .tasks
            .iter()
            .any(|task| (task.library, task.kind) == identity)
            && !scan.failed_sources.contains(&identity)
        {
            scan.failed_sources.push(identity);
        }
    }
    save(&tx, &scan)?;
    tx.commit()?;
    Ok(scan)
}

/// Withdraws unobserved catalogue rows only after a fully tracked, coherent refresh.
/// Playback evidence remains independent of current catalogue membership.
pub(super) fn finish_catalogue(db: &Connection, scan: &mut Scan) -> rusqlite::Result<()> {
    if !scan.catalogue_refresh || scan.tasks.iter().any(|task| task.kind != Kind::History) {
        return Ok(());
    }
    let complete = scan.catalogue_refresh_tracked
        && scan
            .completed_sources
            .iter()
            .filter(|task| task.kind != Kind::History)
            .all(|task| !task.coverage_incomplete && task.cursor.total == Some(task.cursor.offset));
    if complete {
        db.execute(
            "DELETE FROM media WHERE NOT EXISTS(SELECT 1 FROM catalogue_seen WHERE id=media.id)",
            [],
        )?;
        scan.catalogue_updated = Some(crate::security::session::now());
    }
    scan.titles = db.query_row("SELECT COUNT(*) FROM media", [], |row| row.get(0))?;
    db.execute("DELETE FROM catalogue_seen", [])?;
    scan.catalogue_refresh = false;
    scan.catalogue_refresh_tracked = false;
    Ok(())
}

pub(super) fn append(
    db: &mut Connection,
    mut scan: Scan,
    index: usize,
    data: Value,
    salt: &str,
) -> rusqlite::Result<Scan> {
    let task = scan.tasks.get(index).ok_or(rusqlite::Error::InvalidQuery)?;
    let cursor = &task.cursor;
    let c = &data["MediaContainer"];
    let rows = match c["Metadata"].as_array() {
        Some(rows) => rows.as_slice(),
        None if c["size"] == 0 && c["Metadata"].is_null() => &[],
        None => return Err(rusqlite::Error::InvalidQuery),
    };
    let count = rows.len() as u64;
    let end = cursor
        .offset
        .checked_add(count)
        .ok_or(rusqlite::Error::InvalidQuery)?;
    let total = c["totalSize"].as_u64();
    if count > PAGE
        || (!c["offset"].is_null() && c["offset"].as_u64().is_none())
        || (!c["totalSize"].is_null() && total.is_none())
        || c["size"].as_u64() != Some(count)
        || c["offset"].as_u64().is_some_and(|n| n != cursor.offset)
        || total.is_some_and(|n| end > n || (count == 0 && end < n))
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let fingerprint = digest_token(&c["Metadata"].to_string());
    if count > 0 && cursor.previous.as_ref() == Some(&fingerprint) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    // A cancelled caller may leave a blocking SQLite task finishing in the background.
    let tx = db.transaction()?;
    if progress(&tx)?.as_ref() != Some(&scan) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let uncertain =
        total.is_none() || c["offset"].is_null() || (cursor.offset > 0 && cursor.total != total);
    if uncertain {
        scan.uncertain = true;
    }
    let skipped_before = scan.skipped;
    let history = task.kind == Kind::History;
    for row in rows {
        let valid = if task.kind == Kind::History {
            scan.events += 1;
            insert_play(&tx, row, salt)?
        } else {
            if !scan.catalogue_refresh {
                scan.titles += 1;
            }
            insert_media(&tx, task, row, scan.catalogue_refresh)?
        };
        if !valid {
            scan.skipped += 1;
        }
    }
    if !history && scan.catalogue_refresh {
        scan.titles = tx.query_row("SELECT COUNT(*) FROM media", [], |row| row.get(0))?;
    }
    let mut task = scan.tasks.remove(index);
    scan.failed_sources
        .retain(|identity| *identity != (task.library, task.kind));
    task.coverage_incomplete |= uncertain || scan.skipped > skipped_before;
    task.cursor = Cursor {
        previous: Some(fingerprint),
        offset: end,
        total,
    };
    if total != Some(end) && count != 0 {
        scan.tasks.insert(0, task);
    } else {
        scan.completed_sources.push(task);
    }
    finish_catalogue(&tx, &mut scan)?;
    scan.last_was_history = history;
    scan.updated = crate::security::session::now();
    if history {
        scan.history_tail_rows = Some(count);
        scan.history_updated = Some(scan.updated);
    } else {
        scan.catalogue_updated = Some(scan.updated);
    }
    save(&tx, &scan)?;
    tx.commit()?;
    Ok(scan)
}
