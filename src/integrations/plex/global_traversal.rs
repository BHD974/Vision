//! Bounded Plex traversal and local evidence updates.
use super::*;

/// Runs one bounded traversal or indexed read.
pub(super) async fn run(c: &Shared, args: query::Args) -> Option<Value> {
    let revision = c.gateway.playback_revision.load(Ordering::SeqCst);
    let Some(settings) = c.plex.read().await.clone() else {
        return Some(unavailable("plexUnconfigured"));
    };
    if args.worker.as_ref().is_some_and(|p| p.revision != revision) {
        return Some(unavailable("connectionChanged"));
    }
    let Some(mut access) = snapshot::access(c, args.advance).await else {
        return Some(unavailable("indexBusy"));
    };
    let policy = c.network_policy;
    let deadline = tokio::time::Instant::now() + PASS;
    let key = match access
        .verified_key(c, &settings, revision, &args, deadline)
        .await
    {
        Ok(key) => key,
        Err(value) => return Some(value),
    };
    let path = c.gateway.playback_path(&key);
    let (account, identity_revision) = if args.crossed() {
        let _guard = c.gateway.history_lock.lock().await;
        let identity = crate::gateway::personal_identity::load(c).await.ok()?;
        let Some(id) = identity.plex_id() else {
            return Some(unavailable("personalIdentityUnavailable"));
        };
        let revision = c.gateway.history_revision.load(Ordering::SeqCst);
        (Some(store::viewer(&key, id)), Some(revision))
    } else {
        (None, None)
    };
    let check = async |value| {
        if !snapshot::current(c, &settings, revision).await {
            return unavailable("connectionChanged");
        }
        let personal = c.gateway.history_revision.load(Ordering::SeqCst);
        if identity_revision.is_some_and(|id| personal != id) {
            return unavailable("personalIdentityChanged");
        }
        value
    };
    if !args.advance {
        let shared = matches!(access, snapshot::Access::Join(_));
        let result = snapshot::read(path, args, account, shared).await?;
        return Some(check(result).await);
    }
    let connection = open_index(path.clone()).await?;
    let (mut db, mut scan) = store::commit(c, revision, connection, store::load).await?;
    let active = scan.as_ref().is_some_and(|saved| !saved.tasks.is_empty());
    let refresh_coalesced = args.refresh && active && !args.restart_scan;
    let reset_requested = args.refresh && (!active || args.restart_scan);
    if scan.is_none() || reset_requested {
        let request = client::read(&settings, "/library/sections", policy);
        let result = tokio::time::timeout_at(deadline, request);
        let data = match result.await {
            Ok(Ok(data)) => data,
            Ok(Err(e)) => return Some(collector::failure(e, "catalogueUnavailable")),
            Err(_) => return Some(unavailable("catalogueUnavailable")),
        };
        let Some(initial) = sections(&data) else {
            return Some(unavailable("invalidSections"));
        };
        let write = move |db: &mut Connection| store::reset(db, initial);
        let (connection, reset) = store::commit(c, revision, db, write).await?;
        db = connection;
        scan = Some(reset);
    }
    let mut requests = 0;
    let mut scan = scan?;
    if let Some(pass) = args.worker.as_ref().filter(|_| scan.tasks.is_empty()) {
        let refresh_catalogue = reconcile::catalogue_due(&scan, pass.time);
        match reconcile::prepare(
            c,
            revision,
            db,
            scan,
            &settings,
            deadline,
            refresh_catalogue,
        )
        .await
        {
            Ok((connection, saved)) => {
                db = connection;
                scan = saved;
                requests = 1;
            }
            Err(value) => return Some(value),
        }
    }
    let mut interrupted = false;
    let mut failed = Vec::new();
    let mut reader = None;
    let mut budget = collector::budget(&args, &scan);
    let mut throttle = None;
    while requests < budget {
        let Some(index) = scan.next_task(&failed) else {
            break;
        };
        let now = tokio::time::Instant::now();
        if now >= deadline || c.gateway.playback_revision.load(Ordering::SeqCst) != revision {
            break;
        }
        let task = &scan.tasks[index];
        let identity = (task.library, task.kind);
        let url = page_path(task, task.cursor.offset);
        if args.worker.is_none() && task.cursor.total.is_some_and(|n| n >= LARGE_SOURCE_ROWS) {
            budget = LARGE_PASS_STEPS;
        }
        if reader.is_none() {
            let open = client::Reader::new(&settings, policy);
            reader = tokio::time::timeout_at(deadline, open).await.ok().flatten();
        }
        if !store::current_revision(c, revision).await {
            break;
        }
        let Some(pool) = &reader else {
            interrupted = true;
            failed.push(identity);
            break;
        };
        requests += 1;
        let read = pool.page(&url);
        let page_deadline = deadline.min(tokio::time::Instant::now() + PAGE_TIMEOUT);
        let data = match tokio::time::timeout_at(page_deadline, read).await {
            Ok(Ok(data)) => data,
            Ok(Err(e)) if e.0 == axum::http::StatusCode::TOO_MANY_REQUESTS => {
                let (_, axum::Json(detail)) = e;
                throttle = Some(detail);
                failed.push(identity);
                interrupted = true;
                break;
            }
            _ => {
                interrupted = true;
                failed.push(identity);
                continue;
            }
        };
        let salt = key.clone();
        let write = move |db: &mut Connection| store::append(db, scan, index, data, &salt);
        let Some((connection, next)) = store::commit(c, revision, db, write).await else {
            if c.gateway.playback_revision.load(Ordering::SeqCst) != revision {
                return Some(unavailable("connectionChanged"));
            }
            interrupted = true;
            failed.push(identity);
            let connection = open_index(path.clone()).await?;
            let (reopened, saved) = store::commit(c, revision, connection, store::load).await?;
            db = reopened;
            scan = saved?;
            continue;
        };
        db = connection;
        scan = next;
    }
    if !failed.is_empty() && c.gateway.playback_revision.load(Ordering::SeqCst) == revision {
        let write = move |db: &mut Connection| store::record_failures(db, scan, &failed);
        let Some((connection, saved)) = store::commit(c, revision, db, write).await else {
            return Some(collector::interrupted_throttle(throttle));
        };
        db = connection;
        scan = saved;
    }
    let mut result = collector::finish(db, args, account, scan, interrupted).await?;
    result["refreshCoalesced"] = json!(refresh_coalesced);
    let throttle = collector::metrics(&mut result, requests, budget, throttle);
    let mut result = check(result).await;
    collector::throttled(&mut result, throttle);
    Some(result)
}
