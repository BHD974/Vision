use crate::{error, ApiError};
use axum::http::StatusCode;
use serde_json::Value;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

const MAX_CACHE_ENTRIES: usize = 32;
const MAX_REQUESTS_PER_MINUTE: u32 = 100;
const REQUEST_WINDOW: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub(super) struct CacheEntry {
    pub(super) body: Value,
    pub(super) etag: Option<String>,
    pub(super) fresh_until: Instant,
    pub(super) checked_at: Instant,
}

struct CacheState {
    entries: HashMap<String, CacheEntry>,
    window_started: Instant,
    requests: u32,
    blocked_until: Option<Instant>,
    generation: u64,
}

impl Default for CacheState {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            window_started: Instant::now(),
            requests: 0,
            blocked_until: None,
            generation: 0,
        }
    }
}

/// A bounded shared cache and upstream request budget for Quven.
#[derive(Default)]
pub(crate) struct QuvenCache {
    state: Mutex<CacheState>,
}

impl QuvenCache {
    /// Captures the current cache generation for a request.
    pub(super) async fn generation(&self) -> u64 {
        self.state.lock().await.generation
    }

    /// Returns a copy of an entry without holding the cache lock over network I/O.
    pub(super) async fn lookup(&self, key: &str) -> Option<CacheEntry> {
        self.state.lock().await.entries.get(key).cloned()
    }

    /// Reserves a call for one cache generation under the upstream rate budget.
    pub(super) async fn reserve(&self, generation: u64) -> Result<(), ApiError> {
        let mut state = self.state.lock().await;
        if state.generation != generation {
            return Err(error(StatusCode::CONFLICT, "Configuration Quven modifiée"));
        }
        let now = Instant::now();
        if state.blocked_until.is_some_and(|until| now < until) {
            return Err(error(
                StatusCode::TOO_MANY_REQUESTS,
                "Limite API Quven atteinte",
            ));
        }
        if now.duration_since(state.window_started) >= REQUEST_WINDOW {
            state.window_started = now;
            state.requests = 0;
            state.blocked_until = None;
        }
        if state.requests >= MAX_REQUESTS_PER_MINUTE {
            return Err(error(
                StatusCode::TOO_MANY_REQUESTS,
                "Limite API Quven atteinte",
            ));
        }
        state.requests += 1;
        Ok(())
    }

    /// Stops outgoing calls temporarily after upstream rate limiting.
    pub(super) async fn block(&self, generation: u64) {
        let mut state = self.state.lock().await;
        if state.generation == generation {
            state.blocked_until = Some(Instant::now() + REQUEST_WINDOW);
        }
    }

    /// Saves a validated response and its optional ETag for conditional requests.
    pub(super) async fn store(
        &self,
        key: String,
        body: Value,
        etag: Option<String>,
        ttl: Duration,
        generation: u64,
    ) {
        let mut state = self.state.lock().await;
        if state.generation != generation {
            return;
        }
        if state.entries.len() >= MAX_CACHE_ENTRIES && !state.entries.contains_key(&key) {
            state.entries.clear();
        }
        let checked_at = Instant::now();
        state.entries.insert(
            key,
            CacheEntry {
                body,
                etag,
                fresh_until: checked_at + ttl,
                checked_at,
            },
        );
    }

    #[cfg(test)]
    pub(super) async fn expire_for_test(&self, key: &str) {
        if let Some(entry) = self.state.lock().await.entries.get_mut(key) {
            entry.fresh_until = Instant::now() - Duration::from_secs(1);
        }
    }

    #[cfg(test)]
    pub(super) async fn has_entry_for_test(&self, key: &str) -> bool {
        self.state.lock().await.entries.contains_key(key)
    }

    #[cfg(test)]
    pub(super) async fn entries_for_test(&self) -> usize {
        self.state.lock().await.entries.len()
    }

    /// Invalidates cached data and request accounting after a settings change.
    pub(crate) async fn clear(&self) {
        let mut state = self.state.lock().await;
        let generation = state.generation.wrapping_add(1);
        *state = CacheState {
            generation,
            ..CacheState::default()
        };
    }
}

pub(super) fn ttl_for(path: &str, body: &Value) -> Duration {
    if path == "/api/integration/v1/sessions" {
        let seconds = body
            .get("refreshAfterSeconds")
            .and_then(Value::as_u64)
            .unwrap_or(10);
        Duration::from_secs(seconds.clamp(1, 120))
    } else if path.starts_with("/api/integration/v1/improvable?")
        || path.starts_with("/api/integration/v1/items?")
    {
        Duration::from_secs(30)
    } else if path.starts_with("/api/integration/v1/history?")
        || path == "/api/integration/v1/statistics"
    {
        Duration::from_secs(20)
    } else {
        Duration::from_secs(60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn bounds_requests_and_resets_after_invalidation() {
        let cache = QuvenCache::default();
        for _ in 0..MAX_REQUESTS_PER_MINUTE {
            cache.reserve(cache.generation().await).await.unwrap();
        }
        assert!(cache.reserve(cache.generation().await).await.is_err());
        cache.clear().await;
        assert!(cache.reserve(cache.generation().await).await.is_ok());
        cache.block(cache.generation().await).await;
        assert!(cache.reserve(cache.generation().await).await.is_err());
    }

    #[tokio::test]
    async fn old_generation_cannot_restore_cache_after_settings_change() {
        let cache = QuvenCache::default();
        let old_generation = cache.generation().await;
        cache.clear().await;
        let next_generation = cache.generation().await;
        assert_ne!(old_generation, next_generation);
        assert!(cache.reserve(old_generation).await.is_err());
        cache.block(old_generation).await;
        assert!(cache.reserve(next_generation).await.is_ok());
        cache
            .store(
                "previous-identity".into(),
                serde_json::json!({"private":"old"}),
                None,
                Duration::from_secs(60),
                old_generation,
            )
            .await;
        assert!(!cache.has_entry_for_test("previous-identity").await);
        assert_eq!(cache.entries_for_test().await, 0);
        cache
            .store(
                "new-identity".into(),
                serde_json::json!({"ok":true}),
                None,
                Duration::from_secs(60),
                next_generation,
            )
            .await;
        assert!(cache.has_entry_for_test("new-identity").await);
    }

    #[test]
    fn inventory_has_a_bounded_cache_lifetime() {
        assert_eq!(
            ttl_for(
                "/api/integration/v1/items?libraryId=id&kind=movie&page=1&pageSize=100",
                &Value::Null
            ),
            Duration::from_secs(30)
        );
    }

    #[test]
    fn respects_session_refresh_interval() {
        let path = "/api/integration/v1/sessions";
        assert_eq!(
            ttl_for(path, &serde_json::json!({"refreshAfterSeconds": 15})),
            Duration::from_secs(15)
        );
        assert_eq!(
            ttl_for(path, &serde_json::json!({})),
            Duration::from_secs(10)
        );
        assert_eq!(
            ttl_for("/api/integration/v1/server", &Value::Null),
            Duration::from_secs(60)
        );
    }
}
