//! Retain provider-distinguished Plex observations without exposing event keys.
use super::*;
use std::collections::{HashMap, HashSet};

const RECONCILE_SECONDS: u64 = 3600;

/// A recent traversal end defers only the automatic historical backfill.
pub(super) fn deferred_until(index: &Index, time: u64) -> Option<u64> {
    if index.source_page_limit_reached == Some(true) {
        return None;
    }
    let finished = index.backfill_finished_at?;
    let age = time.checked_sub(finished)?;
    (age < RECONCILE_SECONDS).then(|| finished.saturating_add(RECONCILE_SECONDS))
}

/// Checks the bound durable cursor before issuing an additional background pass.
pub(in super::super) async fn resume_due(
    c: &Shared,
    identity: &PersonalIdentity,
    source: Source,
) -> bool {
    let Ok(index) = matching_index(c, identity, source).await else {
        return false;
    };
    resume_page(index.next_page) > 0
        && index.source_page_limit_reached != Some(true)
        && (!matches!(source, Source::Plex)
            || deferred_until(&index, crate::security::session::now()).is_none())
}

fn legacy_key(item: &Value) -> Value {
    let mut key = event_key(item);
    if let Some(fields) = key.as_object_mut() {
        fields.remove("privateEventRef");
    }
    key
}

// An empty or missing refresh must not erase previously captured labels.
fn prefer_incoming_genres(current: &Value, incoming: &Value) -> bool {
    incoming
        .as_array()
        .is_some_and(|tags| !tags.is_empty() || !current.is_array())
}

// Track only incoming keyless observations, never a copy of the full retained index.
fn unmatched_keyless(items: &[Value], events: &[Value]) -> HashSet<Value> {
    let mut unmatched: HashSet<_> = items
        .iter()
        .filter(|item| item["privateEventRef"].is_null())
        .map(legacy_key)
        .collect();
    for existing in events.iter().chain(items) {
        if unmatched.is_empty() {
            break;
        }
        if existing["privateEventRef"].is_string() {
            unmatched.remove(&legacy_key(existing));
        }
    }
    unmatched
}

/// Upgrade an identical legacy observation at most once; distinct event keys remain distinct.
pub(super) fn merge_events(index: &mut Index, items: &[Value]) {
    let mut upgrades = HashMap::new();
    for item in items {
        if item["privateEventRef"].is_string() {
            upgrades.entry(legacy_key(item)).or_insert(item);
        }
    }
    for existing in &mut index.events {
        if upgrades.is_empty() {
            break;
        }
        if existing["privateEventRef"].is_null() {
            if let Some(item) = upgrades.remove(&legacy_key(existing)) {
                existing["privateEventRef"] = item["privateEventRef"].clone();
            }
        }
    }
    // A keyless refresh is not proof of an additional event already indexed with a key.
    let unmatched = unmatched_keyless(items, &index.events);
    let mut incoming = HashMap::new();
    for item in items {
        if item["privateEventRef"].is_null() && !unmatched.contains(&legacy_key(item)) {
            continue;
        }
        let key = event_key(item);
        let entry = incoming.entry(key).or_insert(item);
        if prefer_incoming_genres(&entry["historyGenres"], &item["historyGenres"]) {
            *entry = item;
        }
    }
    for event in &mut index.events {
        if incoming.is_empty() {
            break;
        }
        if let Some(item) = incoming.remove(&event_key(event)) {
            if prefer_incoming_genres(&event["historyGenres"], &item["historyGenres"]) {
                event["historyGenres"] = item["historyGenres"].clone();
            }
        }
    }
    let new: Vec<_> = items
        .iter()
        .filter_map(|item| incoming.remove(&event_key(item)).cloned())
        .collect();
    merge(index, &new);
}

fn event_key(item: &Value) -> Value {
    let mut key = item.clone();
    if let Some(fields) = key.as_object_mut() {
        fields.remove("historyGenres");
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traversal_cooldown_is_bounded_and_legacy_index_shape_stays_valid() {
        let legacy = serde_json::to_value(Index::default()).unwrap();
        assert!(legacy.get("backfill_finished_at").is_none());
        assert!(legacy.get("source_page_limit_reached").is_none());
        let mut index: Index = serde_json::from_value(legacy.clone()).unwrap();
        assert_eq!(serde_json::to_value(&index).unwrap(), legacy);
        assert!(deferred_until(&index, 100).is_none());
        index.backfill_finished_at = Some(100);
        let reopened: Index = serde_json::from_value(serde_json::to_value(index).unwrap()).unwrap();
        assert_eq!(
            deferred_until(&reopened, 100),
            Some(100 + RECONCILE_SECONDS)
        );
        assert_eq!(
            deferred_until(&reopened, 100 + RECONCILE_SECONDS - 1),
            Some(100 + RECONCILE_SECONDS)
        );
        assert!(deferred_until(&reopened, 100 + RECONCILE_SECONDS).is_none());
        assert!(deferred_until(&reopened, 99).is_none());
    }

    #[tokio::test]
    async fn stored_traversal_end_defers_only_matching_plex_backfill() {
        let dir = std::env::temp_dir().join(format!("personal-backfill-{}", std::process::id()));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let c = crate::router_tests::test_state(&dir);
        let settings = crate::models::RadarrSettings {
            url: "http://127.0.0.1:1".into(),
            api_key: "fixture".into(),
        };
        let binding = fingerprint(&settings).unwrap();
        *c.plex.write().await = Some(settings.clone());
        let identity: PersonalIdentity =
            serde_json::from_value(json!({"plexAccountId":7})).unwrap();
        let profile = IdentitySnapshot {
            identity: identity.clone(),
            revision: 0,
        };
        assert!(store(&c, &profile, Source::Plex, &binding, &[], 0, Some(1)).await);
        assert!(resume_due(&c, &identity, Source::Plex).await);
        assert!(store(&c, &profile, Source::Plex, &binding, &[], 1, None).await);
        assert!(store(&c, &profile, Source::Plex, &binding, &[], 0, Some(1)).await);
        let restarted = crate::router_tests::test_state(&dir);
        *restarted.plex.write().await = Some(settings);
        assert_eq!(cursor(&restarted, &identity, Source::Plex).await, 1);
        assert!(!resume_due(&restarted, &identity, Source::Plex).await);
        let other = serde_json::from_value(json!({"plexAccountId":8})).unwrap();
        assert!(!resume_due(&restarted, &other, Source::Plex).await);

        // A cap is not a traversal end, and an ordinary recent pass cannot clear it.
        assert!(store(&c, &profile, Source::Plex, &binding, &[], 1, Some(MAX_PAGE)).await);
        assert!(
            store(
                &c,
                &profile,
                Source::Plex,
                &binding,
                &[],
                MAX_PAGE,
                Some(MAX_PAGE + 1)
            )
            .await
        );
        assert!(store(&c, &profile, Source::Plex, &binding, &[], 0, Some(1)).await);
        let capped = matching_index(&restarted, &identity, Source::Plex)
            .await
            .unwrap();
        assert_eq!(capped.next_page, MAX_PAGE);
        assert_eq!(capped.source_page_limit_reached, Some(true));
        assert!(deferred_until(&capped, capped.updated_at).is_none());
        assert!(!resume_due(&restarted, &identity, Source::Plex).await);
        let report = coverage(Source::Plex, &capped);
        assert_eq!(report["sourcePageLimitReached"], true);
        assert_eq!(report["completeHistoryEstablished"], false);

        // Explicit resume may verify a changed boundary and lift the cap.
        assert!(store(&c, &profile, Source::Plex, &binding, &[], MAX_PAGE, None).await);
        let finished = matching_index(&restarted, &identity, Source::Plex)
            .await
            .unwrap();
        assert_eq!(finished.next_page, 0);
        assert!(finished.source_page_limit_reached.is_none());
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[test]
    fn genre_refresh_preserves_identity_and_survives_partial_pages() {
        let base = json!({"kind":"episode","privateEventRef":"a","viewedAt":42});
        let mut tagged = base.clone();
        tagged["historyGenres"] = json!(["Crime", "Documentary"]);
        let mut index = Index::default();
        merge_events(&mut index, std::slice::from_ref(&base));
        merge_events(&mut index, std::slice::from_ref(&tagged));
        merge_events(&mut index, &[base]);
        assert_eq!(index.events, vec![tagged]);
    }

    #[test]
    fn empty_genre_refresh_cannot_erase_captured_labels() {
        let base = json!({"kind":"movie","privateEventRef":"a","viewedAt":42});
        let mut empty = base.clone();
        empty["historyGenres"] = json!([]);
        let mut tagged = base.clone();
        tagged["historyGenres"] = json!(["Crime"]);
        let mut index = Index::default();
        merge_events(&mut index, std::slice::from_ref(&base));
        merge_events(&mut index, std::slice::from_ref(&empty));
        assert_eq!(index.events, vec![empty.clone()]);
        merge_events(&mut index, &[tagged.clone(), empty.clone()]);
        merge_events(&mut index, &[empty, base]);
        assert_eq!(index.events, vec![tagged]);
    }

    #[test]
    fn large_index_matches_only_incoming_keyless_observations() {
        let events: Vec<_> = (0..MAX_EVENTS)
            .map(|id| json!({"viewedAt":id,"privateEventRef":id.to_string()}))
            .collect();
        let known = json!({"viewedAt":0});
        let unknown = json!({"viewedAt":MAX_EVENTS});
        let same_pass = json!({"viewedAt":MAX_EVENTS + 1});
        let mut keyed = same_pass.clone();
        keyed["privateEventRef"] = json!("new");
        let items = [known, unknown.clone(), same_pass, keyed];
        let unmatched = unmatched_keyless(&items, &events);
        assert_eq!(unmatched.len(), 1);
        assert!(unmatched.contains(&unknown));
        assert!(unmatched_keyless(&events[..1], &events).is_empty());
        let mut index = Index {
            events,
            ..Index::default()
        };
        merge_events(&mut index, &items);
        assert_eq!(index.events.len(), MAX_EVENTS);
        assert!(index.truncated);
        let count = index
            .events
            .iter()
            .filter(|row| row["viewedAt"] == MAX_EVENTS)
            .count();
        assert_eq!(count, 1);
    }

    #[test]
    fn legacy_entry_upgrades_without_collapsing_distinct_provider_events() {
        let legacy = json!({"kind":"movie","title":"Example","viewedAt":123});
        let mut first = legacy.clone();
        first["privateEventRef"] = json!("first");
        let mut second = legacy.clone();
        second["privateEventRef"] = json!("second");
        let mut index = Index::default();
        merge_events(&mut index, std::slice::from_ref(&legacy));
        merge_events(&mut index, &[first.clone(), second.clone()]);
        merge_events(&mut index, &[first, second]);
        merge_events(&mut index, &[legacy]);
        assert_eq!(index.events.len(), 2);
    }
}
