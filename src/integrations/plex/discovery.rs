use super::*;
use std::collections::BTreeSet;

const MAX_LOOKUPS: usize = 24;
const MAX_HISTORY_SAMPLE: usize = 1000;
const LOOKUP_BATCH: usize = 4;

fn canonical(item: &Value, kind: &str, native: u64) -> Option<u64> {
    let key = item["ratingKey"]
        .as_u64()
        .or_else(|| item["ratingKey"].as_str()?.parse().ok())?;
    if key != native || item["type"].as_str()? != kind {
        return None;
    }
    let ids: BTreeSet<u64> = item["Guid"]
        .as_array()?
        .iter()
        .filter_map(|g| g["id"].as_str()?.strip_prefix("tmdb://")?.parse().ok())
        .filter(|id| *id > 0)
        .collect();
    if ids.len() == 1 {
        ids.iter().next().copied()
    } else {
        None
    }
}

/// Resolves bounded playback identities through Plex metadata, never titles.
pub(crate) async fn discovery_seeds(
    c: &Shared,
    history: Option<&Value>,
) -> Vec<(&'static str, u64)> {
    let Some(settings) = c.plex.read().await.clone() else {
        return Vec::new();
    };
    let native = native_candidates(history);
    let mut result = Vec::new();
    for batch in native.chunks(LOOKUP_BATCH) {
        let mut tasks = tokio::task::JoinSet::new();
        for (index, &(kind, plex_kind, id)) in batch.iter().enumerate() {
            let settings = settings.clone();
            let policy = c.network_policy;
            tasks.spawn(async move {
                let path = format!("/library/metadata/{id}?includeGuids=1");
                let response = tokio::time::timeout(
                    std::time::Duration::from_secs(1),
                    super::client::read(&settings, &path, policy),
                )
                .await;
                let value = response.ok()?.ok()?;
                let items = value.pointer("/MediaContainer/Metadata")?.as_array()?;
                if items.len() != 1 {
                    return None;
                }
                canonical(&items[0], plex_kind, id).map(|tmdb| (index, (kind, tmdb)))
            });
        }
        let mut resolved = Vec::new();
        while let Some(joined) = tasks.join_next().await {
            if let Ok(Some(seed)) = joined {
                resolved.push(seed);
            }
        }
        append_ordered_seeds(&mut result, resolved);
    }
    result
}

/// Keep recent playback order even when concurrent metadata requests finish out of order.
fn append_ordered_seeds(
    result: &mut Vec<(&'static str, u64)>,
    mut batch: Vec<(usize, (&'static str, u64))>,
) {
    batch.sort_by_key(|(index, _)| *index);
    for (_, seed) in batch {
        if !result.contains(&seed) {
            result.push(seed);
        }
    }
}

fn native_candidates(history: Option<&Value>) -> Vec<(&'static str, &'static str, u64)> {
    let mut seen = BTreeSet::new();
    history
        .and_then(|v| v["items"].as_array())
        .into_iter()
        .flatten()
        .take(MAX_HISTORY_SAMPLE)
        .filter_map(|row| {
            let (kind, plex_kind) = match row["type"].as_str()? {
                "movie" => ("movie", "movie"),
                "episode" => ("tv", "show"),
                _ => return None,
            };
            let raw = if kind == "movie" && row["posterId"].is_null() {
                &row["mediaId"]
            } else {
                &row["posterId"]
            };
            let id = raw
                .as_u64()
                .or_else(|| raw.as_str()?.parse().ok())
                .filter(|id| *id > 0)?;
            seen.insert((kind, id)).then_some((kind, plex_kind, id))
        })
        .take(MAX_LOOKUPS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_candidates_scan_beyond_repeated_recent_episodes() {
        let mut rows = vec![json!({"type":"episode","posterId":7}); 60];
        rows.push(json!({"type":"movie","mediaId":"8"}));
        rows.push(json!({"type":"episode","mediaId":"9"}));
        assert_eq!(
            native_candidates(Some(&json!({"items":rows}))),
            vec![("tv", "show", 7), ("movie", "movie", 8)]
        );
    }

    #[test]
    fn metadata_completion_order_never_reorders_observed_playback() {
        let mut collected = vec![("movie", 40)];
        append_ordered_seeds(
            &mut collected,
            vec![(2, ("tv", 2)), (0, ("tv", 9)), (1, ("movie", 5))],
        );
        assert_eq!(
            collected,
            vec![("movie", 40), ("tv", 9), ("movie", 5), ("tv", 2)]
        );
        append_ordered_seeds(&mut collected, vec![(0, ("tv", 9)), (1, ("tv", 3))]);
        assert_eq!(collected.last(), Some(&("tv", 3)));
        assert_eq!(collected.len(), 5);
    }

    #[test]
    fn canonical_rejects_conflicting_or_wrong_metadata() {
        let item = json!({"ratingKey":"7","type":"show","Guid":[{"id":"tmdb://42"}]});
        assert_eq!(canonical(&item, "show", 7), Some(42));
        assert_eq!(canonical(&item, "movie", 7), None);
        assert_eq!(canonical(&item, "show", 8), None);
        let item =
            json!({"ratingKey":"7","type":"show","Guid":[{"id":"tmdb://42"},{"id":"tmdb://43"}]});
        assert_eq!(canonical(&item, "show", 7), None);
    }
}
