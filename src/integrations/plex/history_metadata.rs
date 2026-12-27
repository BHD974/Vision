//! Read-only parent metadata for personal Plex playback, bounded per request.
use super::*;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const CACHE_SCHEMA: u32 = 1;
const CACHE_TTL_SECONDS: u64 = 86_400;
const MAX_CACHED_ENTRIES: usize = 10_000;
#[path = "history_batch.rs"]
mod batch;
#[path = "history_cache.rs"]
pub(super) mod cache;
#[path = "history_parents.rs"]
mod parents;
const MAX_LOOKUPS: usize = 256;
const LOOKUP_TIMEOUT_SECONDS: u64 = 3;

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct MetadataCache {
    schema: u32,
    connection: String,
    refreshed_at: u64,
    retry_at: u64,
    cursor: Option<String>,
    entries: BTreeMap<String, Value>,
}

fn fresh_cache(mut cache: MetadataCache, connection: &str, now: u64) -> MetadataCache {
    let same_connection = cache.schema == CACHE_SCHEMA && cache.connection == connection;
    if !same_connection {
        return MetadataCache {
            schema: CACHE_SCHEMA,
            connection: connection.to_owned(),
            refreshed_at: now,
            ..MetadataCache::default()
        };
    }
    cache::expire_entries(&mut cache, now);
    cache
}

fn merge_fetched(
    latest: MetadataCache,
    connection: &str,
    now: u64,
    fetched: BTreeMap<String, Value>,
) -> MetadataCache {
    let mut latest = fresh_cache(latest, connection, now);
    cache::make_room(&mut latest.entries, &fetched);
    for (key, value) in fetched {
        if let Some(old) = latest.entries.get_mut(&key) {
            let newer = value["observedAt"].as_u64() >= old["observedAt"].as_u64();
            if old["genres"].is_null() && newer {
                *old = value;
            }
        } else if latest.entries.len() < MAX_CACHED_ENTRIES {
            latest.entries.insert(key, value);
        }
    }
    latest
}

fn lookup_identity(item: &Value, combined: bool) -> Option<(u64, &'static str)> {
    if (combined && item["source"] != "plex") || item["parentIdentityEvidence"] == "conflict" {
        return None;
    }
    let key = |id: &Value| id.as_u64().or_else(|| id.as_str()?.parse().ok());
    let (id, expected) = match item["kind"].as_str() {
        Some("episode") if item["parentLookupId"].is_null() => (key(&item["mediaId"]), "episode"),
        Some("episode") => (key(&item["parentLookupId"]), "show"),
        Some("movie") => (key(&item["mediaId"]), "movie"),
        _ => return None,
    };
    Some((id.filter(|id| *id > 0)?, expected))
}

fn lookup_candidates(
    items: &[Value],
    combined: bool,
    stored: &MetadataCache,
) -> Vec<(String, u64, &'static str)> {
    const RETRY_AFTER_SECONDS: u64 = 3600;
    let now = crate::security::session::now();
    let mut keys = BTreeMap::new();
    for item in items {
        if let Some((id, expected)) = lookup_identity(item, combined) {
            let key = format!("{expected}:{id}");
            let due = stored.entries.get(&key).is_none_or(|entry| {
                let stamp = entry["observedAt"].as_u64().unwrap_or_default();
                entry["genres"].is_null() && now.saturating_sub(stamp) >= RETRY_AFTER_SECONDS
            });
            if due {
                keys.insert(key, (id, expected));
            }
        }
    }
    let mut candidates: Vec<_> = keys
        .into_iter()
        .map(|(key, (id, expected))| (key, id, expected))
        .collect();
    if let Some(cursor) = &stored.cursor {
        let start = candidates.partition_point(|(key, _, _)| key <= cursor);
        candidates.rotate_left(start);
    }
    candidates.truncate(MAX_LOOKUPS);
    candidates
}

/// Enriches personal Plex events without persisting stale connection data.
pub(crate) async fn personal_metadata(
    c: &Shared,
    items: &mut [Value],
    deadline: tokio::time::Instant,
    combined: bool,
    expected_connection: &str,
    revision: u64,
) {
    use std::sync::atomic::Ordering;
    let current = || c.gateway.history_revision.load(Ordering::SeqCst);
    if current() != revision {
        return;
    }
    let Some(settings) = c.plex.read().await.clone() else {
        return;
    };
    let connection = cache::fingerprint(&settings);
    if connection != expected_connection {
        return;
    }
    let file = crate::storage::json_file::JsonFile::<MetadataCache>::new(
        c.gateway.personal_plex_metadata_path(),
    );
    let now = crate::security::session::now();
    let Some(stored) = cache::load(&file, &connection, now).await else {
        return;
    };
    parents::resolve(items, combined, &stored);
    let mut results = BTreeMap::new();
    let mut fetched = BTreeMap::new();
    let mut cursor = None;
    let cache_only = stored.retry_at > now || tokio::time::Instant::now() >= deadline;
    let (observations, retry_at) = if cache_only {
        (Vec::new(), 0)
    } else {
        let candidates = lookup_candidates(items, combined, &stored);
        batch::collect(&settings, c.network_policy, &candidates, deadline).await
    };
    for (key, metadata) in observations {
        if let Some(value) = &metadata {
            fetched.insert(key.clone(), value.clone());
        }
        cursor = Some(key.clone());
        results.insert(key, metadata);
    }
    for item in items {
        if (combined && item["source"] != "plex") || item["parentIdentityEvidence"] == "conflict" {
            continue;
        }
        let Some((id, expected)) = lookup_identity(item, combined) else {
            if matches!(item["kind"].as_str(), Some("movie" | "episode")) {
                item["plexMetadataStatus"] = json!("missingProviderKey");
            }
            continue;
        };
        if expected == "episode" {
            item["plexMetadataStatus"] = json!("parentLookupPending");
            continue;
        }
        let key = format!("{expected}:{id}");
        match (stored.entries.get(&key), results.get(&key)) {
            (_, Some(Some(metadata))) | (Some(metadata), _) => attach(item, metadata),
            (_, Some(None)) => item["plexMetadataStatus"] = json!("unavailable"),
            _ => item["plexMetadataStatus"] = json!("lookupBudgetReached"),
        }
    }
    if cursor.is_some() || retry_at > 0 {
        let _guard = c.gateway.history_lock.lock().await;
        if current() != revision {
            return;
        }
        let Some(current) = c.plex.read().await.clone() else {
            return;
        };
        if cache::fingerprint(&current) != connection {
            return;
        }
        // Merge only fresh network observations into the latest cache generation.
        if let Ok(latest) = file.load_or_default().await {
            let committed = crate::security::session::now();
            let mut merged = merge_fetched(latest, &connection, committed, fetched);
            // Do not move a concurrently advanced cursor backwards.
            if cursor.is_some() && merged.cursor == stored.cursor {
                merged.cursor = cursor;
            }
            merged.retry_at = merged.retry_at.max(retry_at);
            if file.save(&merged).await.is_err() {
                tracing::warn!("Unable to persist Plex metadata cache");
            }
        }
    }
}

// Current metadata must not replace contradictory identifiers from a historical event.
fn attach(item: &mut Value, metadata: &Value) {
    let ids = |value: &Value| {
        value["externalIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect::<std::collections::BTreeSet<_>>()
    };
    let mut existing = ids(item);
    let incoming = ids(metadata);
    for prefix in ["tmdb://", "tvdb://", "imdb://"] {
        let same_provider = |id: &&String| id.starts_with(prefix);
        let historical: Vec<_> = existing.iter().filter(same_provider).collect();
        let current: Vec<_> = incoming.iter().filter(same_provider).collect();
        if historical.len() > 1
            || current.len() > 1
            || (!historical.is_empty() && !current.is_empty() && historical != current)
        {
            item["plexMetadataStatus"] = json!("conflictingExternalIdentity");
            return;
        }
    }
    existing.extend(incoming);
    item["externalIds"] = json!(existing);
    item["plexMetadata"] = metadata.clone();
    item["plexMetadataStatus"] = json!("matchedProviderKey");
}

fn project(data: &Value, id: u64, expected: &str) -> Option<Value> {
    let rows = data.pointer("/MediaContainer/Metadata")?.as_array()?;
    let row = rows.first().filter(|_| rows.len() == 1)?;
    project_row(row, id, expected)
}

fn project_row(row: &Value, id: u64, expected: &str) -> Option<Value> {
    if super::history_ids::media_id(row)?.parse::<u64>().ok()? != id || row["type"] != expected {
        return None;
    }
    if expected == "episode" {
        return parents::project(row, id);
    }
    let genres = super::history_ids::genres(row);
    Some(json!({
        "id":id,"title":row["title"],"genres":genres,
        "externalIds":super::history_ids::external_ids(row)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_first_batch_does_not_starve_later_metadata() {
        let mut stored = fresh_cache(MetadataCache::default(), "connection-a", 100);
        let mut items: Vec<_> = (1..=MAX_LOOKUPS * 3)
            .map(|id| json!({"kind":"movie","mediaId":id.to_string(),"source":"plex"}))
            .collect();
        items.push(json!({"kind":"movie","mediaId":"9999","source":"quven"}));
        items.push(items[0].clone());
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..3 {
            let batch = lookup_candidates(&items, true, &stored);
            assert_eq!(batch.len(), MAX_LOOKUPS);
            for (key, _, _) in &batch {
                assert!(seen.insert(key.clone()));
            }
            // Simulate every network request failing and a restart between batches.
            stored.cursor = batch.last().map(|(key, _, _)| key.clone());
            stored = serde_json::from_value(serde_json::to_value(stored).unwrap()).unwrap();
        }
        assert_eq!(seen.len(), MAX_LOOKUPS * 3);
        assert!(!seen.contains("movie:9999"));
        assert!(stored.entries.is_empty());
        assert_eq!(lookup_candidates(&items, true, &stored).len(), MAX_LOOKUPS);
    }

    #[test]
    fn incomplete_cache_entries_can_recover_with_legacy_provider_keys() {
        let mut stored = fresh_cache(MetadataCache::default(), "a", 100);
        let items = [
            json!({"kind":"episode","parentLookupId":"4","source":"plex"}),
            json!({"kind":"movie","mediaId":7,"source":"plex"}),
            json!({"kind":"movie","mediaId":8,"source":"quven"}),
        ];
        let missing = json!({"genres":null,"observedAt":1});
        stored.entries.insert("show:4".into(), missing);
        let candidates = lookup_candidates(&items, true, &stored);
        assert_eq!(candidates.len(), 2);
        let rich = json!({"genres":["Documentary"],"observedAt":2});
        let fetched = BTreeMap::from([("show:4".into(), rich.clone())]);
        let updated = merge_fetched(stored, "a", 101, fetched);
        assert_eq!(updated.entries["show:4"], rich);
        assert_eq!(lookup_candidates(&items, true, &updated).len(), 1);
    }

    #[test]
    fn legacy_cache_and_expiry_preserve_only_compatible_progress() {
        let mut stored: MetadataCache = serde_json::from_value(json!({
            "schema":CACHE_SCHEMA,"connection":"connection-a","refreshed_at":100,
            "entries":{"movie:1":{"genres":["Crime"]}}
        }))
        .unwrap();
        assert!(stored.cursor.is_none());
        let items = [json!({"kind":"movie","mediaId":"1"})];
        assert!(lookup_candidates(&items, false, &stored).is_empty());
        stored.cursor = Some("movie:32".into());
        let expired = fresh_cache(stored, "connection-a", 100 + CACHE_TTL_SECONDS);
        assert_eq!(expired.cursor.as_deref(), Some("movie:32"));
        assert!(expired.entries.is_empty());
        let changed = fresh_cache(expired, "connection-b", 101 + CACHE_TTL_SECONDS);
        assert!(changed.cursor.is_none());
        assert!(changed.entries.is_empty());
    }

    #[test]
    fn concurrent_first_refreshes_merge_without_reusing_an_old_connection() {
        let first = merge_fetched(
            MetadataCache::default(),
            "connection-a",
            100,
            BTreeMap::from([("movie:1".into(), json!({"genres":["Crime"]}))]),
        );
        let second = merge_fetched(
            first,
            "connection-a",
            101,
            BTreeMap::from([("movie:2".into(), json!({"genres":["Drama"]}))]),
        );
        assert_eq!(second.entries.len(), 2);
        assert_eq!(second.refreshed_at, 100);
        let reset = merge_fetched(second, "connection-b", 102, BTreeMap::new());
        assert!(reset.entries.is_empty());
    }

    #[test]
    fn genre_projection_distinguishes_empty_missing_and_malformed_fields() {
        let mut row = json!({"ratingKey":1,"type":"movie"});
        let wrap = |row: &Value| json!({"MediaContainer":{"Metadata":[row]}});
        assert!(project(&wrap(&row), 1, "movie").unwrap()["genres"].is_null());
        row["Genre"] = json!([]);
        assert_eq!(
            project(&wrap(&row), 1, "movie").unwrap()["genres"],
            json!([])
        );
        row["Genre"] = json!([{"tag":null}]);
        assert!(project(&wrap(&row), 1, "movie").unwrap()["genres"].is_null());
    }

    #[test]
    fn current_metadata_preserves_historical_ids_when_new_ids_are_missing() {
        let mut item = json!({"externalIds":["tmdb://42"]});
        attach(&mut item, &json!({"externalIds":[],"genres":["Crime"]}));
        assert_eq!(item["externalIds"], json!(["tmdb://42"]));
        assert_eq!(item["plexMetadata"]["genres"], json!(["Crime"]));
        assert_eq!(item["plexMetadataStatus"], "matchedProviderKey");
    }

    #[test]
    fn contradictory_current_identity_does_not_replace_history_or_attach_genres() {
        let mut item = json!({"externalIds":["tmdb://42"]});
        attach(
            &mut item,
            &json!({"externalIds":["tmdb://43"],"genres":["Crime"]}),
        );
        assert_eq!(item["externalIds"], json!(["tmdb://42"]));
        assert!(item["plexMetadata"].is_null());
        assert_eq!(item["plexMetadataStatus"], "conflictingExternalIdentity");
    }

    #[test]
    fn compatible_ids_are_combined_but_ambiguous_provider_ids_are_rejected() {
        let mut item = json!({"externalIds":["tmdb://42"]});
        attach(
            &mut item,
            &json!({"externalIds":["imdb://tt42","tmdb://42"]}),
        );
        assert_eq!(item["externalIds"], json!(["imdb://tt42", "tmdb://42"]));
        let mut ambiguous = json!({});
        attach(
            &mut ambiguous,
            &json!({"externalIds":["tmdb://42","tmdb://43"]}),
        );
        assert!(ambiguous["plexMetadata"].is_null());
        assert_eq!(
            ambiguous["plexMetadataStatus"],
            "conflictingExternalIdentity"
        );
    }
}
