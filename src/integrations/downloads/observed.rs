//! Bound each source independently and count a transfer once across all queues.
use super::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;
use tokio::time::timeout;

const DISPLAY_LIMIT: usize = 25;

fn imported(row: &QueueItem, event: &history::Event, source: Source) -> bool {
    if !event.import_confirmed || event.id == 0 {
        return false;
    }
    let Some(key) = row.download_id.as_deref().and_then(canonical_hash) else {
        return false;
    };
    if event.download_id.as_deref().and_then(canonical_hash) != Some(key) {
        return false;
    }
    match source {
        Source::Radarr => row.movie_id.is_some() && row.movie_id == event.movie_id,
        Source::Sonarr => {
            row.series_id.is_some()
                && row.series_id == event.series_id
                && row.episode_id.is_some()
                && row.episode_id == event.episode_id
        }
        Source::Whisparr => false,
    }
}

fn summarize(queues: &[QueueSnapshot], histories: &[Option<history::History>; 2]) -> Value {
    let mut keys = HashMap::new();
    let mut unidentified = 0;
    for queue in queues {
        for row in &queue.items {
            if let Some(key) = row.download_id.as_deref().and_then(canonical_hash) {
                *keys.entry(key).or_insert(0usize) += 1;
            } else {
                unidentified += 1;
            }
        }
    }
    let readable = queues
        .iter()
        .any(|q| matches!(q.availability, Availability::Ok | Availability::Partial));
    let complete = readable
        && queues.iter().all(|q| {
            matches!(
                q.availability,
                Availability::Ok | Availability::Unconfigured
            )
        });
    let mut items = Vec::new();
    let mut confirmed = 0;
    let mut coverage = Vec::new();
    for queue in queues {
        let history = match queue.source {
            Source::Radarr => histories[0].as_ref(),
            Source::Sonarr => histories[1].as_ref(),
            Source::Whisparr => None,
        };
        coverage.push(json!({"source":queue.source,"queue":queue.availability,
            "history":history.map(|h| &h.availability),"historySupported":!matches!(queue.source, Source::Whisparr)}));
        for row in &queue.items {
            let key = row.download_id.as_deref().and_then(canonical_hash);
            let unique = key.as_ref().and_then(|k| keys.get(k)) == Some(&1);
            let proof = complete
                && unique
                && history.is_some_and(|h| {
                    h.items
                        .iter()
                        .any(|event| imported(row, event, queue.source))
                });
            confirmed += usize::from(proof);
            if items.len() < DISPLAY_LIMIT {
                items.push(json!({"source":queue.source,"queueId":row.id,
                    "uniqueObservedHash":unique,"importEvidence":if proof {"confirmed"} else {"unknown"}}));
            }
        }
    }
    let observed = queues.iter().map(|q| q.items.len()).sum::<usize>();
    json!({"completeQueueCoverage":complete,"coverage":coverage,"items":items,"truncated":observed > DISPLAY_LIMIT,
        "distinctObservedHashes":readable.then_some(keys.len()),"rowsWithoutHash":readable.then_some(unidentified),
        "confirmedImports":readable.then_some(confirmed),"countsAreObservedOnly":true,"historyWindowOnly":true})
}

async fn bounded(
    c: &Shared,
    settings: Option<RadarrSettings>,
    source: Source,
    limit: Duration,
) -> QueueSnapshot {
    timeout(limit, snapshot(c, settings, source))
        .await
        .unwrap_or(QueueSnapshot {
            source,
            availability: Availability::Unavailable,
            total_records: None,
            items: Vec::new(),
        })
}

/// Returns internal queue rows and an assistant-safe evidence summary.
pub(crate) async fn read(c: &Shared, limit: Duration) -> (Value, Value) {
    let radarr = c.settings.read().await.clone();
    let sonarr = c.sonarr.read().await.clone();
    let whisparr = c.whisparr.read().await.clone();
    let (movies, series, other, film_history, series_history) = tokio::join!(
        bounded(c, radarr.clone(), Source::Radarr, limit),
        bounded(c, sonarr.clone(), Source::Sonarr, limit),
        bounded(c, whisparr, Source::Whisparr, limit),
        timeout(limit, history::read(c, radarr, "radarr")),
        timeout(limit, history::read(c, sonarr, "sonarr"))
    );
    let queues = [movies, series, other];
    let report = summarize(&queues, &[film_history.ok(), series_history.ok()]);
    (json!(queues), report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_require_exact_episode_and_unique_transfer() {
        let absent = summarize(&[], &[None, None]);
        assert!(absent["distinctObservedHashes"].is_null());
        assert_eq!(absent["completeQueueCoverage"], false);
        let hash = "b".repeat(40);
        let row = || {
            serde_json::from_value(json!({"id":1,"seriesId":2,"episodeId":3,
                "downloadId":hash,"title":"private"}))
            .unwrap()
        };
        let mut event: history::Event = serde_json::from_value(json!({
            "id":4,"seriesId":2,"episodeId":5,"downloadId":hash.to_uppercase(),
            "importConfirmed":true
        }))
        .unwrap();
        assert!(!imported(&row(), &event, Source::Sonarr));
        event.episode_id = Some(3);
        let histories = [
            None,
            Some(history::History {
                source: "sonarr",
                availability: Availability::Ok,
                items: vec![event],
            }),
        ];
        let mut queues = [QueueSnapshot {
            source: Source::Sonarr,
            availability: Availability::Ok,
            total_records: Some(1),
            items: vec![row()],
        }];
        let report = summarize(&queues, &histories);
        assert_eq!(report["confirmedImports"], 1);
        assert!(!report.to_string().contains(&hash));
        assert!(!report.to_string().contains("private"));
        queues[0].availability = Availability::Partial;
        assert_eq!(summarize(&queues, &histories)["confirmedImports"], 0);
        queues[0].availability = Availability::Ok;
        queues[0].items.push(row());
        let duplicate = summarize(&queues, &histories);
        assert_eq!(duplicate["distinctObservedHashes"], 1);
        assert_eq!(duplicate["confirmedImports"], 0);
    }
}
