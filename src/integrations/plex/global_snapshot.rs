//! Share identity verification only for the lifetime of a collection pass.
use super::*;
use crate::gateway::PlaybackProbe;
use rusqlite::OpenFlags;
use tokio::sync::watch;

type Sender = watch::Sender<Option<(String, String)>>;

pub(super) enum Access {
    Collect(Sender),
    Join(PlaybackProbe),
    Verify,
}

pub(super) async fn access(c: &Shared, advance: bool) -> Option<Access> {
    let mut slot = c.gateway.playback_scan.lock().await;
    if let Some(rx) = slot.as_ref().filter(|rx| rx.has_changed().is_ok()) {
        return (!advance).then(|| Access::Join(rx.clone()));
    }
    if !advance {
        return Some(Access::Verify);
    }
    let (tx, rx) = watch::channel(None);
    *slot = Some(rx);
    Some(Access::Collect(tx))
}

impl Access {
    pub(super) async fn verified_key(
        &mut self,
        c: &Shared,
        settings: &super::super::RadarrSettings,
        revision: u64,
        args: &query::Args,
        deadline: tokio::time::Instant,
    ) -> Result<String, Value> {
        let key = tokio::time::timeout_at(deadline, self.key(c, settings, revision))
            .await
            .map_err(|_| unavailable("plexUnavailable"))??;
        if args.worker.is_some() {
            collector::bind_machine(c, revision, &key).await?;
        }
        Ok(key)
    }

    pub(super) async fn key(
        &mut self,
        c: &Shared,
        settings: &super::super::RadarrSettings,
        revision: u64,
    ) -> Result<String, Value> {
        let missing = || unavailable("plexUnavailable");
        let scope = digest_token(&format!(
            "{revision}\0{}\0{}",
            settings.url, settings.api_key
        ));
        if let Self::Join(rx) = self {
            let ready = rx.wait_for(Option::is_some).await.map_err(|_| missing())?;
            let (verified, key) = ready.as_ref().ok_or_else(missing)?;
            return (verified == &scope)
                .then(|| key.clone())
                .ok_or_else(missing);
        }
        let server = client::probe(settings, c.network_policy)
            .await
            .map_err(|e| collector::failure(e, "plexUnavailable"))?;
        let machine = server["machineIdentifier"].as_str().ok_or_else(missing)?;
        let key = digest_token(&format!(
            "{machine}\0{}\0{}",
            settings.url, settings.api_key
        ));
        if let Self::Collect(tx) = self {
            tx.send_replace(Some((scope, key.clone())));
        }
        Ok(key)
    }
}

pub(super) async fn current(
    c: &Shared,
    settings: &super::super::RadarrSettings,
    revision: u64,
) -> bool {
    let current = c.plex.read().await;
    current
        .as_ref()
        .is_some_and(|s| s.url == settings.url && s.api_key == settings.api_key)
        && c.gateway.playback_revision.load(Ordering::SeqCst) == revision
}

pub(super) async fn read(
    path: std::path::PathBuf,
    args: query::Args,
    account: Option<String>,
    shared: bool,
) -> Option<Value> {
    tokio::task::spawn_blocking(move || {
        if !path.try_exists().ok()? {
            return Some(unavailable("indexNotStarted"));
        }
        let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
        db.busy_timeout(Duration::from_secs(2)).ok()?;
        // Coverage and matches must describe the very same committed page.
        let tx = db.transaction().ok()?;
        let Some(scan) = store::progress(&tx).ok()? else {
            return Some(unavailable("indexNotStarted"));
        };
        let metrics = !args.crossed();
        let mut result = query::result(&tx, args, account, scan, false).ok()?;
        result["refreshCoalesced"] = json!(false);
        if metrics {
            result["sharedProbe"] = json!(shared);
            result["pageRequests"] = json!(0);
            result["pageBudget"] = json!(0);
        }
        Some(result)
    })
    .await
    .ok()?
}
