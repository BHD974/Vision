use serde::Serialize;
use std::collections::BTreeSet;

const MIN_SNAPSHOTS: usize = 7;
const MIN_SPAN: u64 = 6 * 86400;
const MAX_GAP: u64 = 2 * 86400;
const MAX_AGE: u64 = 2 * 86400;
const WINDOW: u64 = 30 * 86400;

/// Source-local media inventory, not physical NAS storage.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StorageSignal {
    source: &'static str,
    coverage: &'static str,
    snapshots: usize,
    span_days: u64,
    latest_bytes: Option<u64>,
    observed_delta_bytes: Option<i64>,
    observed_daily_delta_bytes: Option<i64>,
    direction: &'static str,
    scope: &'static str,
}

/// Reports observed logical size change only after independent complete inventories.
pub(crate) fn summarize(
    source: &'static str,
    records: &[(u64, Option<u64>)],
    now: u64,
) -> StorageSignal {
    let mut seen = BTreeSet::new();
    let mut count = 0usize;
    let mut first = None;
    let mut last = None;
    let mut earliest = None;
    let mut latest = None;
    let mut complete = true;
    let mut contiguous = true;
    let mut previous = None;
    for &(time, bytes) in records {
        if time > now || time < now.saturating_sub(WINDOW) || !seen.insert(time) {
            continue;
        }
        if let Some(prior) = previous {
            if time.saturating_sub(prior) > MAX_GAP {
                contiguous = false;
            }
        }
        previous = Some(time);
        count += 1;
        first.get_or_insert(time);
        last = Some(time);
        if count == 1 {
            earliest = bytes;
        }
        latest = bytes;
        if bytes.is_none_or(|n| n > i64::MAX as u64) {
            complete = false;
        }
    }
    let span = last.unwrap_or(0u64).saturating_sub(first.unwrap_or(0u64));
    let coverage = if count == 0 {
        "insufficient"
    } else if last.is_none_or(|t| now.saturating_sub(t) > MAX_AGE) {
        "stale"
    } else if count < MIN_SNAPSHOTS || span < MIN_SPAN || !contiguous || !complete {
        "insufficient"
    } else {
        "sufficient"
    };
    let delta = if coverage == "sufficient" {
        earliest
            .zip(latest)
            .and_then(|(old, new)| i64::try_from(i128::from(new) - i128::from(old)).ok())
    } else {
        None
    };
    let daily = delta.and_then(|diff| {
        let span_days = i128::from(span);
        i64::try_from(i128::from(diff) * 86400 / span_days).ok()
    });
    let direction = match delta {
        Some(value) if value > 0 => "growth_observed",
        Some(value) if value < 0 => "decrease_observed",
        Some(_) => "stable_observed",
        None => "unknown",
    };
    StorageSignal {
        source,
        coverage,
        snapshots: count,
        span_days: span / 86400,
        latest_bytes: if coverage == "sufficient" {
            latest
        } else {
            None
        },
        observed_delta_bytes: delta,
        observed_daily_delta_bytes: daily,
        direction,
        scope: "complete_logical_library_inventory",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn daily(n: u64, base: u64) -> Vec<(u64, Option<u64>)> {
        (0..n)
            .map(|d| (1_000_000 + d * 86400, Some(base + d * 100)))
            .collect()
    }
    #[test]
    fn stable_complete_week_has_observed_delta_not_nas_capacity() {
        let entries = daily(8, 1_000);
        let report = summarize("radarr", &entries, 1_000_000 + 7 * 86400);
        assert_eq!(report.coverage, "sufficient");
        assert_eq!(report.direction, "growth_observed");
        assert_eq!(report.observed_delta_bytes, Some(700));
        assert_eq!(report.observed_daily_delta_bytes, Some(100));
        assert_eq!(report.latest_bytes, Some(1_700));
        assert_eq!(report.scope, "complete_logical_library_inventory");
    }
    #[test]
    fn missing_inventory_never_claims_growth() {
        let mut entries = daily(8, 1_000);
        entries[3].1 = None;
        let report = summarize("sonarr", &entries, 1_000_000 + 7 * 86400);
        assert_eq!(report.coverage, "insufficient");
        assert_eq!(report.observed_delta_bytes, None);
    }
    #[test]
    fn sparse_or_stale_history_is_unknown() {
        let entries = daily(2, 1_000);
        let report = summarize("sonarr", &entries, 1_000_000 + 8 * 86400);
        assert_eq!(report.coverage, "stale");
        assert_eq!(report.direction, "unknown");
    }
    #[test]
    fn decreasing_inventory_is_not_inferred_disk_reclamation() {
        let entries: Vec<_> = (0..8)
            .map(|day| (1_000_000 + day * 86400, Some(2_000 - day * 100)))
            .collect();
        let report = summarize("sonarr", &entries, 1_000_000 + 7 * 86400);
        assert_eq!(report.direction, "decrease_observed");
        assert_eq!(report.observed_delta_bytes, Some(-700));
    }
}
