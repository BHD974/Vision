//! Keep Quven resume observations separate from the existing event identity.
use super::*;
use std::collections::HashMap;

fn key(item: &Value) -> Value {
    let mut event = item.clone();
    if let Some(fields) = event.as_object_mut() {
        fields.remove("resume");
    }
    event
}

/// Updates resume observations without duplicating otherwise identical indexed entries.
pub(super) fn merge_resume(index: &mut Index, items: &[Value]) {
    let mut updates: HashMap<_, _> = items.iter().map(|item| (key(item), item)).collect();
    for existing in &mut index.events {
        if updates.is_empty() {
            break;
        }
        if let Some(item) = updates.remove(&key(existing)) {
            *existing = item.clone();
        }
    }
    let new: Vec<_> = items
        .iter()
        .filter_map(|item| updates.remove(&key(item)).cloned())
        .collect();
    merge(index, &new);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quven_resume_updates_legacy_entries_without_inflating_play_counts() {
        let event = json!({"kind":"movie","title":"Example","endedUtc":"2026-01-01T10:00:00Z"});
        let mut index = Index::default();
        merge_resume(&mut index, std::slice::from_ref(&event));
        let mut updated = event;
        updated["resume"] = json!({"positionSeconds":20,"durationSeconds":120});
        merge_resume(&mut index, std::slice::from_ref(&updated));
        updated["resume"]["positionSeconds"] = json!(40);
        merge_resume(&mut index, std::slice::from_ref(&updated));
        assert_eq!(index.events, vec![updated]);
    }

    #[test]
    fn distinct_event_times_are_not_collapsed() {
        let first = json!({"kind":"movie","title":"Example","endedUtc":"2026-01-01T10:00:00Z"});
        let second = json!({"kind":"movie","title":"Example","endedUtc":"2026-01-02T10:00:00Z"});
        let mut index = Index::default();
        merge_resume(&mut index, &[first, second]);
        assert_eq!(index.events.len(), 2);
    }
}
