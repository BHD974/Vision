use serde::Serialize;
use std::collections::BTreeSet;

const WINDOW: u64 = 14 * 86400;
const FRESH: u64 = 6 * 3600;
const MIN_SAMPLES: usize = 24;
const MIN_SPAN: u64 = 3 * 86400;
const MAX_GAP: u64 = 6 * 3600;
const MAX_STAGED: u64 = 1_000_000;

/// Conservative source-local Tdarr Free staged-file signal.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TdarrSignal {
    coverage: &'static str,
    samples: usize,
    span_hours: u64,
    latest_staged: Option<u64>,
    peak_staged: Option<u64>,
    pressure: &'static str,
    metric: &'static str,
}

/// Only uses Tdarr's documented `live.staged` metric when status is `ok`.
pub(crate) fn summarize(rows: &[(u64, Option<u64>)], now: u64) -> TdarrSignal {
    let mut seen = BTreeSet::new();
    let mut first = None;
    let mut last = None;
    let mut previous = None;
    let mut latest = None;
    let mut peak = 0u64;
    let mut valid = true;
    let mut contiguous = true;
    let mut count = 0usize;
    for &(time, staged) in rows {
        if time > now || time < now.saturating_sub(WINDOW) || !seen.insert(time) {
            continue;
        }
        if let Some(previous) = previous {
            if time.saturating_sub(previous) > MAX_GAP {
                contiguous = false;
            }
        }
        previous = Some(time);
        count += 1;
        first.get_or_insert(time);
        last = Some(time);
        latest = staged;
        if let Some(value) = staged.filter(|n| *n <= MAX_STAGED) {
            peak = peak.max(value);
        } else {
            valid = false;
        }
    }
    let span = last.unwrap_or(0u64).saturating_sub(first.unwrap_or(0u64));
    let coverage = if count == 0 {
        "insufficient"
    } else if last.is_none_or(|value| now.saturating_sub(value) > FRESH) {
        "stale"
    } else if count < MIN_SAMPLES || span < MIN_SPAN || !contiguous || !valid {
        "insufficient"
    } else {
        "sufficient"
    };
    let pressure = if coverage != "sufficient" {
        "unknown"
    } else if latest.is_some_and(|value| value >= 10) && peak >= 20 {
        "review"
    } else {
        "no_observed_signal"
    };
    TdarrSignal {
        coverage,
        samples: count,
        span_hours: span / 3600,
        latest_staged: if coverage == "sufficient" {
            latest
        } else {
            None
        },
        peak_staged: (coverage == "sufficient").then_some(peak),
        pressure,
        metric: "live.staged",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hourly(count: u64, staged: u64) -> Vec<(u64, Option<u64>)> {
        (0..count)
            .map(|n| (1_000_000 + n * 3600, Some(staged)))
            .collect()
    }
    #[test]
    fn enough_staged_samples_identify_only_historical_pressure() {
        let data = hourly(97, 21);
        let info = summarize(&data, 1_000_000 + 96 * 3600);
        assert_eq!(info.coverage, "sufficient");
        assert_eq!(info.pressure, "review");
        assert_eq!(info.peak_staged, Some(21));
        assert_eq!(info.metric, "live.staged");
    }
    #[test]
    fn pro_only_or_unknown_metrics_are_not_zero() {
        let mut data = hourly(97, 0);
        data[4].1 = None;
        let info = summarize(&data, 1_000_000 + 96 * 3600);
        assert_eq!(info.coverage, "insufficient");
        assert_eq!(info.latest_staged, None);
        assert_eq!(info.pressure, "unknown");
    }
    #[test]
    fn empty_or_stale_history_never_claims_good_capacity() {
        let empty = summarize(&[], 2_000_000);
        assert_eq!(empty.coverage, "insufficient");
        let expired = summarize(&hourly(97, 1), 1_000_000 + 115 * 3600);
        assert_eq!(expired.coverage, "stale");
    }
}
