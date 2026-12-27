//! Short-lived sharing of projected, read-only ARR candidate searches.
use super::*;
use std::future::Future;
use std::time::Duration;
use tokio::sync::watch;
use tokio::time::Instant;

const MAX_ACTIVE: usize = 2;
const MAX_ENTRIES: usize = 12;
const READ_TIMEOUT: Duration = Duration::from_secs(60);
const RETENTION: Duration = Duration::from_secs(45);
const FIRST_RETRY: u64 = 2;
const RESUMED_RETRY: u64 = 5;
const RESUME_WAIT: Duration = Duration::from_millis(250);
const FAILURE_RETENTION: Duration = Duration::from_secs(3);

type Reply = Option<(Instant, Value)>;

#[derive(Default)]
pub(super) struct Reads {
    entries: Mutex<HashMap<String, watch::Receiver<Reply>>>,
}

fn status(source: &str, reason: &str) -> Value {
    json!({"source":source,"availability":"unavailable","reason":reason,
        "readOnly":true,"grabAvailable":false,"releases":[]})
}

fn response_budget(source: &str, reused: bool, wait: Duration) -> Duration {
    if reused && source == "sonarr" {
        wait.min(RESUME_WAIT)
    } else {
        wait
    }
}

#[cfg(test)]
#[test]
fn resumed_episode_queries_bound_the_wait_without_extending_shorter_deadlines() {
    let baseline = Duration::from_secs(5);
    assert_eq!(response_budget("sonarr", false, baseline), baseline);
    assert_eq!(response_budget("radarr", true, baseline), baseline);
    assert_eq!(response_budget("sonarr", true, baseline), RESUME_WAIT);
    let immediate = Duration::ZERO;
    assert_eq!(response_budget("sonarr", true, immediate), immediate);
}

impl Reads {
    /// Shares a bounded read for a single origin, configuration and media identity.
    pub(super) async fn run(
        &self,
        key: String,
        source: &'static str,
        wait: Duration,
        read: impl Future<Output = Value> + Send + 'static,
    ) -> Value {
        let mut entries = self.entries.lock().await;
        entries.retain(|_, rx| match &*rx.borrow() {
            Some((time, value)) => {
                let ttl = if value["availability"] == "unavailable" {
                    FAILURE_RETENTION
                } else {
                    RETENTION
                };
                time.elapsed() < ttl
            }
            None => rx.has_changed().is_ok(),
        });
        let (mut receiver, reused) = if let Some(rx) = entries.get(&key) {
            (rx.clone(), true)
        } else {
            let active = entries.values().filter(|rx| rx.borrow().is_none()).count();
            if active >= MAX_ACTIVE {
                return status(source, "busy");
            }
            if entries.len() >= MAX_ENTRIES {
                let oldest = entries
                    .iter()
                    .filter_map(|(k, rx)| rx.borrow().as_ref().map(|(at, _)| (*at, k.clone())))
                    .min();
                if let Some((_, id)) = oldest {
                    entries.remove(&id);
                }
            }
            let (tx, rx) = watch::channel(None);
            entries.insert(key, rx.clone());
            tokio::spawn(async move {
                let start = Instant::now();
                let mut value = tokio::time::timeout(READ_TIMEOUT, read)
                    .await
                    .unwrap_or_else(|_| status(source, "timeout"));
                value["searchDurationMs"] = json!(start.elapsed().as_millis());
                let _ = tx.send_replace(Some((Instant::now(), value)));
            });
            (rx, false)
        };
        drop(entries);
        let wait = response_budget(source, reused, wait);
        let ready = receiver.wait_for(Option::is_some);
        let outcome = tokio::time::timeout(wait, ready).await;
        match outcome {
            Ok(Ok(reply)) => {
                let Some((at, mut value)) = (*reply).clone() else {
                    return status(source, "interrupted");
                };
                value["sharedRead"] = json!(reused);
                value["resultAgeMs"] = json!(at.elapsed().as_millis());
                value
            }
            Ok(Err(_)) => status(source, "interrupted"),
            Err(_) => json!({"source":source,"availability":"pending",
                "retryAfterSeconds":if reused {RESUMED_RETRY} else {FIRST_RETRY},
                "sharedRead":reused,"readOnly":true,"grabAvailable":false}),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::sync::Notify;

    #[tokio::test]
    async fn pending_read_survives_caller_timeout_and_is_never_submitted_twice() {
        let reads = Reads::default();
        let hits = Arc::new(AtomicUsize::new(0));
        let release = Arc::new(Notify::new());
        let search = || {
            let hits = hits.clone();
            let release = release.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                release.notified().await;
                json!({"availability":"partial","readOnly":true})
            }
        };
        let short = Duration::from_millis(10);
        let first = reads.run("a".into(), "sonarr", short, search());
        let second = reads.run("a".into(), "sonarr", short, search());
        let (one, two) = tokio::join!(first, second);
        assert_eq!(one["availability"], "pending");
        assert_eq!(two["availability"], "pending");
        assert!(one.get("releases").is_none());
        let a = one["retryAfterSeconds"].clone();
        let b = two["retryAfterSeconds"].clone();
        let mut delays = [a, b];
        delays.sort_by_key(Value::as_u64);
        assert_eq!(delays, [json!(2), json!(5)]);
        release.notify_one();
        let wait = Duration::from_secs(2);
        let result = reads.run("a".into(), "sonarr", wait, search()).await;
        assert_eq!(result["sharedRead"], true);
        assert_eq!(result["availability"], "partial");
        let cached = reads.run("a".into(), "sonarr", wait, search()).await;
        assert_eq!(cached["sharedRead"], true);
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn slow_sonarr_resume_returns_pending_without_starting_another_search() {
        let reads = Reads::default();
        let wait = Duration::from_secs(5);
        let pending = std::future::pending::<Value>;
        let first = reads.run("same".into(), "sonarr", Duration::ZERO, pending());
        assert_eq!(first.await["availability"], "pending");
        let resume = reads.run("same".into(), "sonarr", wait, pending());
        let reply = tokio::time::timeout(Duration::from_secs(2), resume)
            .await
            .unwrap();
        assert_eq!(reply["availability"], "pending");
        assert_eq!(reply["sharedRead"], true);
        assert_eq!(reply["retryAfterSeconds"], RESUMED_RETRY);
        assert_eq!(reads.entries.lock().await.len(), 1);
    }

    #[tokio::test]
    async fn saturation_does_not_evict_or_duplicate_running_searches() {
        let reads = Reads::default();
        for key in ["a", "b", "c", "a"] {
            let wait = Duration::from_millis(2);
            let result = reads
                .run(key.into(), "sonarr", wait, std::future::pending())
                .await;
            if key == "c" {
                assert_eq!(result["reason"], "busy");
            } else {
                assert_eq!(result["availability"], "pending");
            }
        }
        assert_eq!(reads.entries.lock().await.len(), MAX_ACTIVE);
    }
}
