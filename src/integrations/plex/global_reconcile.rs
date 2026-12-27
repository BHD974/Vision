//! Revisit the verified history tail without erasing prior observations.
use super::*;

pub(super) const CATALOGUE_RECONCILE_SECONDS: u64 = 900;

/// Defers only a recently traversed, tracked catalogue; history keeps its cadence.
pub(super) fn catalogue_due(scan: &Scan, time: u64) -> bool {
    !scan.source_tracking
        || scan
            .completed_sources
            .iter()
            .any(|task| task.kind != Kind::History && task.coverage_incomplete)
        || scan
            .catalogue_updated
            .and_then(|stamp| time.checked_sub(stamp))
            .is_none_or(|age| age >= CATALOGUE_RECONCILE_SECONDS)
}

pub(super) fn boundary(scan: &Scan) -> Option<(usize, u64, u64)> {
    let index = scan
        .completed_sources
        .iter()
        .position(|task| task.kind == Kind::History)?;
    let cursor = &scan.completed_sources[index].cursor;
    let end = cursor.offset;
    // Legacy records have no page length: verify the inferred boundary before use.
    let count =
        scan.history_tail_rows
            .unwrap_or_else(|| if end == 0 { 0 } else { (end - 1) % PAGE + 1 });
    if count > PAGE || (count == 0 && end != 0) {
        return None;
    }
    Some((index, end.checked_sub(count)?, count))
}

fn checked_total(task: &Task, data: &Value, start: u64, prefix: u64) -> Option<u64> {
    let container = &data["MediaContainer"];
    let rows = match container["Metadata"].as_array() {
        Some(rows) => rows.as_slice(),
        None if container["size"] == 0 && container["Metadata"].is_null() => &[],
        None => return None,
    };
    let count = rows.len() as u64;
    let total = container["totalSize"].as_u64()?;
    if container["offset"].as_u64()? != start
        || container["size"].as_u64()? != count
        || count > PAGE
        || count < prefix
        || start.checked_add(count)? > total
        || (count == 0 && start < total)
        || total < task.cursor.offset
        || (prefix == 0 && task.cursor.offset != 0)
    {
        return None;
    }
    if prefix != 0 {
        let fingerprint = digest_token(&json!(&rows[..prefix as usize]).to_string());
        if task.cursor.previous.as_ref() != Some(&fingerprint) {
            return None;
        }
    }
    Some(total)
}

fn update(
    db: &mut Connection,
    mut scan: Scan,
    index: usize,
    total: Option<u64>,
    inventory: Option<Scan>,
) -> rusqlite::Result<Scan> {
    let tx = db.transaction()?;
    if store::progress(&tx)?.as_ref() != Some(&scan) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    // A verified tail is not a new complete catalogue/history snapshot.
    scan.uncertain = true;
    let task = &mut scan.completed_sources[index];
    task.coverage_incomplete = true;
    if let Some(total) = total {
        if total > task.cursor.offset {
            let mut task = scan.completed_sources.remove(index);
            task.cursor.total = Some(total);
            scan.tasks.push(task);
        } else {
            scan.history_updated = Some(crate::security::session::now());
        }
    }
    if let Some(inventory) = inventory {
        // Refresh observed catalogue metadata, not the playback evidence.
        scan.completed_sources
            .retain(|task| task.kind == Kind::History);
        scan.tasks.extend(
            inventory
                .tasks
                .into_iter()
                .filter(|task| task.kind != Kind::History),
        );
        tx.execute("DELETE FROM catalogue_seen", [])?;
        scan.catalogue_refresh = true;
        scan.catalogue_refresh_tracked = true;
        scan.titles = tx.query_row("SELECT COUNT(*) FROM media", [], |row| row.get(0))?;
        store::finish_catalogue(&tx, &mut scan)?;
    }
    store::save(&tx, &scan)?;
    tx.commit()?;
    Ok(scan)
}

fn boundary_error(scan: &Scan) -> Value {
    let mut result = unavailable("historyBoundaryChanged");
    result["coverage"] = json!("partial");
    result["manualRetry"] = json!(true);
    result["interrupted"] = json!(true);
    result["observedHistoryRows"] = json!(scan.events);
    result["observedCatalogueRows"] = json!(scan.titles);
    coverage::annotate(&mut result, scan, false);
    result
}

async fn catalogue(
    c: &Shared,
    revision: u64,
    settings: &super::super::RadarrSettings,
    deadline: tokio::time::Instant,
) -> Result<Scan, Value> {
    if !store::current_revision(c, revision).await {
        return Err(unavailable("connectionChanged"));
    }
    let request = client::read(settings, "/library/sections", c.network_policy);
    let limit = deadline.min(tokio::time::Instant::now() + PAGE_TIMEOUT);
    let data = match tokio::time::timeout_at(limit, request).await {
        Ok(Ok(data)) => data,
        Ok(Err(e)) => return Err(collector::failure(e, "catalogueUnavailable")),
        Err(_) => return Err(unavailable("catalogueUnavailable")),
    };
    sections(&data)
        .filter(|inventory| !inventory.uncertain)
        .ok_or_else(|| unavailable("invalidSections"))
}

/// Validates the old tail, then durably schedules new history and catalogue pages.
pub(super) async fn prepare(
    c: &Shared,
    revision: u64,
    db: Connection,
    scan: Scan,
    settings: &super::super::RadarrSettings,
    deadline: tokio::time::Instant,
    refresh_catalogue: bool,
) -> Result<(Connection, Scan), Value> {
    let (index, start, prefix) = boundary(&scan).ok_or_else(|| boundary_error(&scan))?;
    if !store::current_revision(c, revision).await {
        return Err(unavailable("connectionChanged"));
    }
    let task = &scan.completed_sources[index];
    let path = page_path(task, start);
    let request = client::read(settings, &path, c.network_policy);
    let page_deadline = deadline.min(tokio::time::Instant::now() + PAGE_TIMEOUT);
    let data = match tokio::time::timeout_at(page_deadline, request).await {
        Ok(Ok(data)) => data,
        Ok(Err(e)) => return Err(collector::failure(e, "historyUnavailable")),
        Err(_) => return Err(unavailable("historyUnavailable")),
    };
    let total = checked_total(task, &data, start, prefix);
    let inventory = if total.is_some() && refresh_catalogue {
        Some(catalogue(c, revision, settings, deadline).await?)
    } else {
        None
    };
    let write = move |db: &mut Connection| update(db, scan, index, total, inventory);
    let (db, scan) = store::commit(c, revision, db, write)
        .await
        .ok_or_else(|| unavailable("connectionChanged"))?;
    if total.is_none() {
        return Err(boundary_error(&scan));
    }
    Ok((db, scan))
}

#[test]
fn catalogue_cadence_preserves_missing_and_incomplete_evidence() {
    let mut scan = Scan {
        catalogue_updated: Some(100),
        source_tracking: true,
        ..Scan::default()
    };
    assert!(!catalogue_due(&scan, 100));
    assert!(!catalogue_due(&scan, 100 + CATALOGUE_RECONCILE_SECONDS - 1));
    assert!(catalogue_due(&scan, 100 + CATALOGUE_RECONCILE_SECONDS));
    assert!(catalogue_due(&scan, 99));
    scan.source_tracking = false;
    assert!(catalogue_due(&scan, 100));
    scan.source_tracking = true;
    scan.catalogue_updated = None;
    assert!(catalogue_due(&scan, 100));
    scan.catalogue_updated = Some(100);
    scan.completed_sources.push(Task {
        library: 7,
        kind: Kind::Movie,
        cursor: Cursor::default(),
        coverage_incomplete: true,
    });
    assert!(catalogue_due(&scan, 100));
}

#[test]
fn impossible_saved_tail_never_certifies_an_index_or_underflows() {
    let mut db = Connection::open_in_memory().unwrap();
    store::load(&mut db).unwrap();
    let mut scan = sections(&json!({"MediaContainer":{"size":0}})).unwrap();
    let mut task = scan.tasks.pop().unwrap();
    task.cursor.offset = 1;
    task.cursor.total = Some(1);
    scan.completed_sources.push(task);
    scan.history_tail_rows = Some(2);
    store::save(&db, &scan).unwrap();
    let saved = store::progress(&db).unwrap().unwrap();
    assert!(boundary(&saved).is_none());
    assert!(saved.uncertain);
    assert!(!coverage::query_scope(&saved, Kind::Movie, None).1);
    assert_eq!(saved.completed_sources[0].cursor.offset, 1);
}

#[cfg(test)]
mod durability {
    use super::*;

    fn inventory() -> Scan {
        let data = json!({"MediaContainer":{"size":1,"Directory":[{"key":"7","type":"movie"}]}});
        sections(&data).unwrap()
    }

    fn page(offset: u64, total: u64, id: i64) -> Value {
        let row = json!({"ratingKey":id,"type":"movie","title":format!("Movie {offset}")});
        json!({"MediaContainer":{"offset":offset,"totalSize":total,"size":1,"Metadata":[row]}})
    }

    fn seed(db: &mut Connection) -> Scan {
        store::load(db).unwrap();
        let initial = store::reset(db, inventory()).unwrap();
        let movie = initial.next_task(&[]).unwrap();
        let scan = store::append(db, initial, movie, page(0, 1, 99), "salt").unwrap();
        let event = json!({"ratingKey":99,"historyKey":1,"accountID":5,"viewedAt":100});
        let rows = json!({"offset":0,"totalSize":1,"size":1,"Metadata":[event]});
        let data = json!({"MediaContainer":rows});
        let scan = store::append(db, scan, 0, data, "salt").unwrap();
        db.execute("INSERT INTO play_conflicts VALUES('fixture',99)", [])
            .unwrap();
        let (index, _, _) = boundary(&scan).unwrap();
        update(db, scan, index, Some(1), Some(inventory())).unwrap()
    }

    fn evidence(db: &Connection, present: bool) {
        let sql = "SELECT EXISTS(SELECT 1 FROM media WHERE id=99),
                   (SELECT COUNT(*) FROM plays WHERE media=99),
                   (SELECT COUNT(*) FROM play_conflicts WHERE media=99)";
        let counts: (bool, i64, i64) = db
            .query_row(sql, [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap();
        assert_eq!(counts, (present, 1, 1));
    }

    #[test]
    fn only_a_tracked_coherent_refresh_can_withdraw_after_resume() {
        for (total, last, legacy, keep) in [
            (2, 1, false, true),
            (3, 2, false, true),
            (2, 0, false, true),
            (2, 2, true, true),
            (2, 2, false, false),
        ] {
            let mut db = Connection::open_in_memory().unwrap();
            let scan = seed(&mut db);
            let first = store::append(&mut db, scan, 0, page(0, total, 1), "salt").unwrap();
            evidence(&db, true);
            let bad = page(7, 2, 2);
            assert!(store::append(&mut db, first, 0, bad, "salt").is_err());
            evidence(&db, true);
            if legacy {
                db.execute(
                    "UPDATE progress SET body=json_remove(body,'$.catalogue_refresh_tracked')",
                    [],
                )
                .unwrap();
            }
            let saved = store::load(&mut db).unwrap().unwrap();
            assert_eq!(saved.tasks[0].cursor.offset, 1);
            let done = store::append(&mut db, saved, 0, page(1, 2, last), "salt").unwrap();
            assert!(done.tasks.is_empty());
            assert!(!done.catalogue_refresh);
            assert!(done.uncertain);
            evidence(&db, keep);
        }
    }
}
