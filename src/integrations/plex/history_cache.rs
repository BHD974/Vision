//! Bounded rotation of durable personal metadata.
use super::*;

/// Do not bypass a saved provider delay when the metadata file is unreadable.
pub(super) async fn load(
    file: &crate::storage::json_file::JsonFile<MetadataCache>,
    connection: &str,
    now: u64,
) -> Option<MetadataCache> {
    match file.load_or_default().await {
        Ok(cache) => Some(fresh_cache(cache, connection, now)),
        Err(_) => {
            tracing::warn!("Personal metadata cache unavailable");
            None
        }
    }
}

/// Matches the provider configuration used by the personal event index.
pub(super) fn fingerprint(settings: &RadarrSettings) -> String {
    crate::security::crypto::lower_hex(&Sha256::digest(
        serde_json::to_vec(&(&settings.url, &settings.api_key)).unwrap_or_default(),
    ))
}

/// Validates a captured metadata document against the current Plex connection.
#[cfg(target_os = "linux")]
pub(crate) async fn validate_recovery_metadata(c: &Shared, bytes: &[u8]) -> std::io::Result<()> {
    use std::io;

    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid or stale Plex metadata");
    let settings = c.plex.read().await;
    let settings = settings.as_ref().ok_or_else(invalid)?;
    validate_archived_metadata(bytes, Some(&fingerprint(settings)))?;
    Ok(())
}

/// Validates archived metadata without active settings; false means no binding proof.
#[cfg(target_os = "linux")]
pub(crate) fn validate_archived_metadata(
    bytes: &[u8],
    expected: Option<&str>,
) -> std::io::Result<bool> {
    let invalid = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Invalid or stale Plex metadata",
        )
    };
    let stored: MetadataCache = crate::storage::recovery_capture::exact_document(bytes)?;
    if stored.schema != CACHE_SCHEMA
        || stored.connection.len() != 64
        || !stored
            .connection
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || expected.is_some_and(|connection| stored.connection != connection)
        || stored.entries.len() > MAX_CACHED_ENTRIES
        || stored.refreshed_at == 0
    {
        return Err(invalid());
    }
    Ok(expected.is_some())
}

/// Expire individual observations without discarding recent parent links.
pub(super) fn expire_entries(cache: &mut MetadataCache, now: u64) {
    let baseline = cache.refreshed_at;
    cache.entries.retain(|_, entry| {
        let stamp = entry["observedAt"].as_u64().unwrap_or(baseline);
        stamp > 0 && stamp <= now && now - stamp < CACHE_TTL_SECONDS
    });
    if baseline > now || now - baseline >= CACHE_TTL_SECONDS {
        cache.refreshed_at = now;
    }
}

/// Preserve incoming keys and make room for a bounded worker batch.
pub(super) fn make_room(entries: &mut BTreeMap<String, Value>, fetched: &BTreeMap<String, Value>) {
    let incoming = fetched
        .keys()
        .filter(|key| !entries.contains_key(*key))
        .count();
    let excess = (entries.len() + incoming).saturating_sub(MAX_CACHED_ENTRIES);
    if excess == 0 {
        return;
    }
    let mut oldest: Vec<_> = entries
        .iter()
        .filter(|(key, _)| !fetched.contains_key(*key))
        .map(|(key, row)| (row["observedAt"].as_u64().unwrap_or_default(), key.clone()))
        .collect();
    oldest.sort_unstable();
    for (_, key) in oldest.into_iter().take(excess) {
        entries.remove(&key);
    }
}

#[test]
fn at_capacity_new_parent_links_displace_the_oldest_cached_metadata() {
    let mut stored = fresh_cache(MetadataCache::default(), "fixture", 100);
    for id in 0..MAX_CACHED_ENTRIES {
        let row = json!({"observedAt":if id == 0 {100} else {101},"genres":["Crime"]});
        stored.entries.insert(format!("movie:{id}"), row);
    }
    let link = json!({"id":11,"show":22,"observedAt":102});
    let fetched = BTreeMap::from([("episode:11".into(), link.clone())]);
    let updated = merge_fetched(stored, "fixture", 102, fetched);
    assert_eq!(updated.entries.len(), MAX_CACHED_ENTRIES);
    assert_eq!(updated.entries.get("episode:11"), Some(&link));
    assert!(!updated.entries.contains_key("movie:0"));
    assert!(updated.entries.contains_key("movie:1"));
}

#[test]
fn cache_rollover_keeps_recent_parent_links_and_provider_cooldown() {
    let mut stored = fresh_cache(MetadataCache::default(), "fixture", 100);
    let time = 100 + CACHE_TTL_SECONDS;
    stored.retry_at = time + 30;
    stored.cursor = Some("episode:11".into());
    let link = json!({"id":11,"show":22,"observedAt":time-1});
    stored.entries = BTreeMap::from([
        ("movie:1".into(), json!({"observedAt":100})),
        ("episode:11".into(), link),
        ("movie:3".into(), json!({"observedAt":time+1})),
    ]);
    let current = fresh_cache(stored, "fixture", time);
    assert_eq!(current.entries.len(), 1);
    assert_eq!(current.entries["episode:11"]["show"], 22);
    assert_eq!(current.cursor.as_deref(), Some("episode:11"));
    assert_eq!(current.retry_at, time + 30);
    let expired = fresh_cache(current, "fixture", time + CACHE_TTL_SECONDS - 1);
    assert!(expired.entries.is_empty());
}
