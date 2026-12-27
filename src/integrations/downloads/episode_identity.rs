//! Bounded exact Sonarr episode-to-series reads for download artwork.
use super::*;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

const MAX_EPISODES: usize = 16;
const LOOKUP_SECONDS: u64 = 3;

fn missing_episode(series: Option<u64>, episode: Option<u64>) -> Option<u64> {
    if series.is_some_and(|id| id > 0) {
        return None;
    }
    episode.filter(|id| *id > 0)
}

fn parent(row: &Value, requested: u64) -> Option<u64> {
    if row["id"].as_u64() != Some(requested) {
        return None;
    }
    row["seriesId"].as_u64().filter(|id| *id > 0)
}

fn apply(series: &mut Option<u64>, episode: Option<u64>, parents: &HashMap<u64, u64>) {
    if let Some(id) = missing_episode(*series, episode) {
        if let Some(parent) = parents.get(&id) {
            *series = Some(*parent);
        }
    }
}

/// Resolves only missing parents, using the same Sonarr connection as the observed rows.
pub(super) async fn resolve(
    c: &Shared,
    settings: Option<&RadarrSettings>,
    queue: &mut QueueSnapshot,
    history: &mut history::History,
) {
    let Some(settings) = settings else {
        return;
    };
    let ids: BTreeSet<_> = queue
        .items
        .iter()
        .filter_map(|row| missing_episode(row.series_id, row.episode_id))
        .chain(
            history
                .items
                .iter()
                .filter_map(|row| missing_episode(row.series_id, row.episode_id)),
        )
        .collect();
    if ids.is_empty() {
        return;
    }
    let deadline = tokio::time::Instant::now() + Duration::from_secs(LOOKUP_SECONDS);
    let Ok(Ok(client)) =
        tokio::time::timeout_at(deadline, ArrClient::new(settings, c.network_policy)).await
    else {
        return;
    };
    let mut parents = HashMap::new();
    for id in ids.into_iter().take(MAX_EPISODES) {
        let path = format!("/api/v3/episode/{id}");
        let request = client.get_json::<Value>(
            &path,
            ReadErrors {
                transport: "Épisode Sonarr inaccessible",
                status: "Lecture de l'épisode refusée",
                json: "Épisode Sonarr invalide",
            },
        );
        match tokio::time::timeout_at(deadline, request).await {
            Ok(Ok(row)) => {
                if let Some(series) = parent(&row, id) {
                    parents.insert(id, series);
                }
            }
            Ok(Err(_)) => {}
            Err(_) => break,
        }
    }
    let current = c.sonarr.read().await;
    if !current
        .as_ref()
        .is_some_and(|s| s.url == settings.url && s.api_key == settings.api_key)
    {
        return;
    }
    for row in &mut queue.items {
        apply(&mut row.series_id, row.episode_id, &parents);
    }
    for row in &mut history.items {
        apply(&mut row.series_id, row.episode_id, &parents);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Router};
    use serde_json::json;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    #[test]
    fn exact_parent_never_uses_titles_or_replaces_a_known_series() {
        assert_eq!(parent(&json!({"id":7,"seriesId":9}), 7), Some(9));
        for row in [
            json!({"id":8,"seriesId":9}),
            json!({"id":7,"seriesId":0}),
            json!({"id":7,"seriesId":"9"}),
            json!({"id":7,"series":{"id":9}}),
        ] {
            assert_eq!(parent(&row, 7), None);
        }
        let parents = HashMap::from([(7, 9)]);
        let mut series = Some(8);
        apply(&mut series, Some(7), &parents);
        assert_eq!(series, Some(8));
        let mut series = None;
        apply(&mut series, Some(8), &parents);
        assert_eq!(series, None);
    }

    #[tokio::test]
    async fn repeated_episode_reads_once_and_resolves_completed_history() {
        let dir = std::env::temp_dir().join(format!("download-parent-{}", std::process::id()));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let app = Router::new()
            .route(
                "/api/v3/episode/7",
                get(move || async move {
                    count.fetch_add(1, Ordering::SeqCst);
                    Json(json!({"id":7,"seriesId":9,"path":"private"}))
                }),
            )
            .route(
                "/api/v3/episode/8",
                get(|| async { Json(json!({"id":99,"seriesId":10})) }),
            );
        let (url, provider) = crate::router_tests::test_server(app).await;
        let c = crate::router_tests::test_state(&dir);
        let settings = RadarrSettings {
            url,
            api_key: "fixture".into(),
        };
        *c.sonarr.write().await = Some(settings.clone());
        let mut queue = QueueSnapshot {
            source: Source::Sonarr,
            availability: Availability::Ok,
            total_records: Some(1),
            items: vec![serde_json::from_value(json!({"id":1,"episodeId":7})).unwrap()],
        };
        let mut history = history::History {
            source: "sonarr",
            availability: Availability::Ok,
            items: serde_json::from_value(json!([
                {"id":2,"episodeId":7},
                {"id":3,"episodeId":8},
                {"id":4,"title":"Same title"}
            ]))
            .unwrap(),
        };
        resolve(&c, Some(&settings), &mut queue, &mut history).await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(queue.items[0].series_id, Some(9));
        assert_eq!(history.items[0].series_id, Some(9));
        assert_eq!(history.items[1].series_id, None);
        assert_eq!(history.items[2].series_id, None);
        assert!(!history.items[0].import_confirmed);
        assert!(!serde_json::to_string(&history).unwrap().contains("private"));
        provider.abort();
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}
