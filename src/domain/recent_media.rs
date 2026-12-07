use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

const MAX_TRACKED_MEDIA: usize = 5000;
const MAX_TITLE_CHARS: usize = 256;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct RecentItem {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) kind: String,
    pub(crate) added_at: u64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub(crate) struct RecentSnapshot {
    pub(crate) initialized: bool,
    pub(crate) items: BTreeMap<String, u64>,
}

pub(crate) struct SnapshotPreview {
    pub(crate) next: RecentSnapshot,
}

pub(crate) fn parse_recent(data: &Value) -> Result<Vec<RecentItem>, &'static str> {
    let items = data
        .get("items")
        .and_then(Value::as_array)
        .ok_or("Nouveautés Plex invalides")?;
    if items.len() > 50 {
        return Err("Trop de nouveautés Plex");
    }
    let mut result = BTreeMap::new();
    for item in items {
        let id = item
            .get("id")
            .and_then(|v| {
                v.as_str()
                    .and_then(|s| s.parse::<u64>().ok())
                    .or_else(|| v.as_u64())
            })
            .filter(|id| *id > 0)
            .ok_or("Identifiant Plex invalide")?;
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty() && s.chars().count() <= MAX_TITLE_CHARS)
            .ok_or("Titre Plex invalide")?;
        let kind = item
            .get("type")
            .and_then(Value::as_str)
            .filter(|s| matches!(*s, "movie" | "show" | "episode"))
            .ok_or("Type Plex invalide")?;
        let added_at = item
            .get("addedAt")
            .and_then(Value::as_u64)
            .filter(|timestamp| *timestamp > 0)
            .ok_or("Date Plex invalide")?;
        let key = id.to_string();
        if result
            .insert(
                key.clone(),
                RecentItem {
                    id: key,
                    title: title.to_owned(),
                    kind: kind.to_owned(),
                    added_at,
                },
            )
            .is_some()
        {
            return Err("Doublon Plex dans la réponse");
        }
    }
    Ok(result.into_values().collect())
}

pub(crate) fn compare_recent(current: &RecentSnapshot, items: &[RecentItem]) -> SnapshotPreview {
    let mut next = current.clone();
    for item in items {
        if current
            .items
            .get(&item.id)
            .is_some_and(|previous| *previous >= item.added_at)
        {
            continue;
        }
        next.items.insert(item.id.clone(), item.added_at);
    }
    next.initialized = true;
    while next.items.len() > MAX_TRACKED_MEDIA {
        if let Some(oldest) = next
            .items
            .iter()
            .min_by_key(|(_, timestamp)| **timestamp)
            .map(|(id, _)| id.clone())
        {
            next.items.remove(&oldest);
        } else {
            break;
        }
    }
    SnapshotPreview { next }
}

/// Computes candidate notifications without advancing the persisted snapshot.
///
/// A candidate must only be acknowledged after the downstream sender confirms
/// delivery; a failed delivery leaves it pending for a subsequent attempt.
pub(crate) fn candidate_notifications(
    acknowledged: &RecentSnapshot,
    items: &[RecentItem],
) -> Vec<RecentItem> {
    if !acknowledged.initialized {
        return Vec::new();
    }
    items
        .iter()
        .filter(|item| {
            !acknowledged
                .items
                .get(&item.id)
                .is_some_and(|previous| *previous >= item.added_at)
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_only_consistent_items_without_private_metadata() {
        let page = json!({"items":[
            {"id":"42","title":"Film","type":"movie","addedAt":123,"path":"/private"},
            {"id":55,"title":"Série","type":"show","addedAt":124}
        ]});
        let items = parse_recent(&page).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "42");
        assert_eq!(items[1].kind, "show");
        for invalid in [
            json!({"items":[{"id":"bad","title":"Film","type":"movie","addedAt":1}]}),
            json!({"items":[{"id":"42","title":"Film","type":"movie","addedAt":0}]}),
            json!({"items":[{"id":"42","title":"Film","type":"bad","addedAt":1}]}),
            json!({"items":[{"id":"42","title":"","type":"movie","addedAt":1}]}),
            json!({"items":[{"id":"42","title":"A","type":"movie","addedAt":1},
                            {"id":"42","title":"B","type":"movie","addedAt":2}]}),
            json!({"invalid":[]}),
        ] {
            assert!(parse_recent(&invalid).is_err());
        }
    }

    #[test]
    fn first_snapshot_is_silent_and_repeated_snapshots_are_deduplicated() {
        let page = parse_recent(&json!({"items":[
            {"id":"1","title":"A","type":"movie","addedAt":10},
            {"id":"2","title":"B","type":"show","addedAt":11}
        ]}))
        .unwrap();
        let initial = compare_recent(&RecentSnapshot::default(), &page);
        assert!(initial.next.initialized);
        assert!(candidate_notifications(&initial.next, &page).is_empty());
        let again = compare_recent(&initial.next, &page);
        assert!(candidate_notifications(&again.next, &page).is_empty());
        let update = parse_recent(&json!({"items":[
            {"id":"1","title":"A","type":"movie","addedAt":10},
            {"id":"2","title":"B","type":"show","addedAt":11},
            {"id":"3","title":"C","type":"movie","addedAt":12}
        ]}))
        .unwrap();
        let preview = compare_recent(&again.next, &update);
        let candidates = candidate_notifications(&again.next, &update);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].id, "3");
        let subsequent = compare_recent(&preview.next, &update);
        assert!(candidate_notifications(&subsequent.next, &update).is_empty());
    }

    #[test]
    fn failed_delivery_does_not_acknowledge_and_success_does() {
        let baseline = parse_recent(&json!({"items":[
            {"id":"1","title":"Original","type":"movie","addedAt":10}
        ]}))
        .unwrap();
        let reference = compare_recent(&RecentSnapshot::default(), &baseline).next;
        let page = parse_recent(&json!({"items":[
            {"id":"1","title":"Original","type":"movie","addedAt":10},
            {"id":"2","title":"Nouveau","type":"movie","addedAt":11}
        ]}))
        .unwrap();
        let pending = candidate_notifications(&reference, &page);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, "2");
        // An upstream error must not mutate the original reference.
        assert_eq!(candidate_notifications(&reference, &page), pending);
        let saved = compare_recent(&reference, &pending).next;
        assert!(candidate_notifications(&saved, &page).is_empty());
        let serialized = serde_json::to_vec(&saved).unwrap();
        let restored: RecentSnapshot = serde_json::from_slice(&serialized).unwrap();
        assert!(candidate_notifications(&restored, &page).is_empty());
    }

    #[test]
    fn a_failed_fetch_cannot_advance_a_snapshot() {
        let mut before = RecentSnapshot {
            initialized: true,
            ..RecentSnapshot::default()
        };
        before.items.insert("42".into(), 42);
        assert!(parse_recent(&json!({"items":[{"id":false}]})).is_err());
        assert_eq!(before.items.get("42"), Some(&42));
    }
}
