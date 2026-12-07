use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MAX_HISTORY: usize = 5000;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DeliveryOutcome {
    Pending,
    Sending,
    Confirmed,
    Failed,
    Uncertain,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct DeliveryRecord {
    pub(crate) added_at: u64,
    pub(crate) outcome: DeliveryOutcome,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DeliveryLedger {
    pub(crate) records: BTreeMap<String, DeliveryRecord>,
}

impl DeliveryLedger {
    pub(crate) fn plan_limited(
        &mut self,
        items: &[super::recent_media::RecentItem],
        limit: usize,
    ) -> Vec<super::recent_media::RecentItem> {
        let mut eligible = Vec::new();
        for item in items {
            if eligible.len() >= limit {
                break;
            }
            match self.records.get(&item.id) {
                Some(previous) if previous.added_at >= item.added_at => continue,
                _ => {}
            }
            self.records.insert(
                item.id.clone(),
                DeliveryRecord {
                    added_at: item.added_at,
                    outcome: DeliveryOutcome::Pending,
                },
            );
            eligible.push(item.clone());
        }
        self.prune();
        eligible
    }

    pub(crate) fn mark(
        &mut self,
        items: &[super::recent_media::RecentItem],
        outcome: DeliveryOutcome,
    ) {
        for item in items {
            if let Some(record) = self.records.get_mut(&item.id) {
                if record.added_at == item.added_at {
                    record.outcome = outcome;
                }
            }
        }
    }

    pub(crate) fn mark_interrupted(&mut self) {
        for record in self.records.values_mut() {
            if record.outcome == DeliveryOutcome::Sending {
                record.outcome = DeliveryOutcome::Uncertain;
            }
        }
    }

    fn prune(&mut self) {
        while self.records.len() > MAX_HISTORY {
            let Some(key) = self
                .records
                .iter()
                .min_by_key(|(_, record)| record.added_at)
                .map(|(id, _)| id.clone())
            else {
                break;
            };
            self.records.remove(&key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recent_media::RecentItem;

    fn item(id: &str, at: u64) -> RecentItem {
        RecentItem {
            id: id.into(),
            title: format!("Title {id}"),
            kind: "movie".into(),
            added_at: at,
        }
    }

    #[test]
    fn planning_is_idempotent_across_restarts_and_new_versions() {
        let mut ledger = DeliveryLedger::default();
        let items = vec![item("1", 10), item("2", 20)];
        assert_eq!(ledger.plan_limited(&items, usize::MAX), items);
        assert!(ledger.plan_limited(&items, usize::MAX).is_empty());
        ledger.mark(&items, DeliveryOutcome::Confirmed);
        let restored: DeliveryLedger =
            serde_json::from_slice(&serde_json::to_vec(&ledger).unwrap()).unwrap();
        let mut restored = restored;
        assert!(restored.plan_limited(&items, usize::MAX).is_empty());
        assert_eq!(
            restored.plan_limited(&[item("1", 11)], usize::MAX),
            vec![item("1", 11)]
        );
        assert!(restored
            .plan_limited(&[item("1", 10)], usize::MAX)
            .is_empty());
    }

    #[test]
    fn ambiguous_delivery_is_never_automatically_retried() {
        let mut ledger = DeliveryLedger::default();
        let items = vec![item("42", 100)];
        ledger.plan_limited(&items, usize::MAX);
        ledger.mark(&items, DeliveryOutcome::Sending);
        ledger.mark_interrupted();
        assert_eq!(ledger.records["42"].outcome, DeliveryOutcome::Uncertain);
        assert!(ledger.plan_limited(&items, usize::MAX).is_empty());
        ledger.mark(&items, DeliveryOutcome::Failed);
        assert!(ledger.plan_limited(&items, usize::MAX).is_empty());
    }

    #[test]
    fn limited_batch_skips_old_records_to_reach_new_items() {
        let mut ledger = DeliveryLedger::default();
        let old = vec![item("1", 11), item("2", 12)];
        ledger.plan_limited(&old, usize::MAX);
        let candidates = vec![item("1", 11), item("2", 12), item("3", 13), item("4", 14)];
        assert_eq!(ledger.plan_limited(&candidates, 1), vec![item("3", 13)]);
        assert_eq!(ledger.plan_limited(&candidates, 1), vec![item("4", 14)]);
        assert!(ledger.plan_limited(&candidates, 1).is_empty());
        assert!(ledger.plan_limited(&[item("5", 15)], 0).is_empty());
    }

    #[test]
    fn old_delivery_cannot_change_newer_version_of_same_id() {
        let mut ledger = DeliveryLedger::default();
        ledger.plan_limited(&[item("42", 100)], usize::MAX);
        ledger.plan_limited(&[item("42", 101)], usize::MAX);
        ledger.mark(&[item("42", 100)], DeliveryOutcome::Confirmed);
        assert_eq!(ledger.records["42"].added_at, 101);
        assert_eq!(ledger.records["42"].outcome, DeliveryOutcome::Pending);
    }
}
