use super::*;
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, Semaphore};

#[derive(Default)]
struct CacheState {
    generation: u64,
    settings_key: Option<[u8; 32]>,
    entry: Option<(Instant, Vec<MetricResult>)>,
}

/// Short-lived statistics cache with a bounded concurrent request budget.
pub(crate) struct StatisticsCache {
    state: Mutex<CacheState>,
    refresh: Semaphore,
}

impl Default for StatisticsCache {
    fn default() -> Self {
        Self {
            state: Mutex::new(CacheState::default()),
            refresh: Semaphore::new(1),
        }
    }
}

fn settings_key(settings: &RadarrSettings) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(settings.url.as_bytes());
    digest.update([0]);
    digest.update(settings.api_key.as_bytes());
    digest.finalize().into()
}

impl StatisticsCache {
    /// Invalidates statistics after a configuration change.
    pub(crate) async fn clear(&self) {
        let mut state = self.state.lock().await;
        state.generation = state.generation.wrapping_add(1);
        state.entry = None;
        state.settings_key = None;
    }

    /// Returns fresh statistics or reserves one upstream refresh.
    pub(super) async fn read(
        &self,
        settings: &RadarrSettings,
        policy: NetworkPolicy,
    ) -> Result<Vec<MetricResult>, ApiError> {
        let (generation, _permit) = {
            let mut state = self.state.lock().await;
            let key = settings_key(settings);
            let key_matches = state.settings_key == Some(key);
            if !key_matches {
                state.generation = state.generation.wrapping_add(1);
                state.entry = None;
                state.settings_key = Some(key);
            }
            if let Some((until, data)) = &state.entry {
                if *until > Instant::now() {
                    return Ok(data.clone());
                }
            }
            let permit = self.refresh.try_acquire().map_err(|_| {
                error(
                    StatusCode::TOO_MANY_REQUESTS,
                    "Actualisation Tdarr en cours",
                )
            })?;
            (state.generation, permit)
        };
        let result = match TdarrClient::new(settings, policy).await {
            Ok(client) => client.statistics().await,
            Err(err) => Err(err),
        };
        let mut state = self.state.lock().await;
        if state.generation != generation {
            return Err(error(StatusCode::CONFLICT, "Configuration Tdarr modifiée"));
        }
        if let Ok(data) = &result {
            state.entry = Some((Instant::now() + Duration::from_secs(30), data.clone()));
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn invalidation_clears_cached_statistics() {
        let cache = StatisticsCache::default();
        cache.state.lock().await.entry =
            Some((Instant::now() + Duration::from_secs(30), Vec::new()));
        cache.clear().await;
        let state = cache.state.lock().await;
        assert!(state.entry.is_none());
        assert_eq!(state.generation, 1);
    }

    #[tokio::test]
    async fn new_settings_invalidate_cached_metrics() {
        let cache = StatisticsCache::default();
        let settings = RadarrSettings {
            url: "http://tdarr:8265".into(),
            api_key: "first-key".into(),
        };
        {
            let mut state = cache.state.lock().await;
            state.settings_key = Some(settings_key(&settings));
            state.entry = Some((Instant::now() + Duration::from_secs(30), Vec::new()));
        }
        let changed = RadarrSettings {
            api_key: "second-key".into(),
            ..settings
        };
        assert!(cache
            .read(&changed, NetworkPolicy::LoopbackTest)
            .await
            .is_err());
        let state = cache.state.lock().await;
        assert_eq!(state.generation, 1);
        assert!(state.entry.is_none());
    }

    #[tokio::test]
    async fn old_request_does_not_override_new_configuration() {
        use axum::{routing::post, Router};
        use std::sync::Arc;
        use tokio::sync::Notify;

        let entered = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let entered_handler = entered.clone();
        let release_handler = release.clone();
        let app = Router::new().route(
            "/api/v2/stats/query",
            post(move || {
                let entered = entered_handler.clone();
                let release = release_handler.clone();
                async move {
                    entered.notify_one();
                    release.notified().await;
                    Json(serde_json::json!({"results": []}))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let cache = Arc::new(StatisticsCache::default());
        let settings = RadarrSettings {
            url: format!("http://{address}"),
            api_key: "first-key".into(),
        };
        let old_cache = cache.clone();
        let old_task =
            tokio::spawn(
                async move { old_cache.read(&settings, NetworkPolicy::LoopbackTest).await },
            );
        entered.notified().await;
        cache.clear().await;
        release.notify_one();
        assert!(old_task.await.unwrap().is_err());
        assert!(cache.state.lock().await.entry.is_none());
        server.abort();
    }

    #[test]
    fn refresh_permit_is_released_on_drop() {
        let cache = StatisticsCache::default();
        let permit = cache.refresh.try_acquire().unwrap();
        assert!(cache.refresh.try_acquire().is_err());
        drop(permit);
        assert!(cache.refresh.try_acquire().is_ok());
    }
}
