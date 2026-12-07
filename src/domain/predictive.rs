use serde::Serialize;
use std::collections::BTreeSet;

const MIN_SAMPLES: usize = 24;
const MIN_SPAN_SECONDS: u64 = 3 * 86400;
const FRESH_SECONDS: u64 = 6 * 3600;
const MAX_GAP_SECONDS: u64 = 6 * 3600;
const MIN_PEAK_SAMPLES: usize = 8;
const HIGH_TRANSCODE_PERCENT: u64 = 50;
const HIGH_SESSION_PEAK: usize = 3;

/// One source's known, sampled playback load.
#[derive(Clone, Copy)]
pub(crate) struct Playback {
    pub(crate) sessions: usize,
    pub(crate) transcodes: Option<usize>,
    pub(crate) bandwidth_kbps: Option<u64>,
}

/// Timestamped, server-level samples; they are not distinct playback events.
pub(crate) struct Observation {
    pub(crate) time: u64,
    pub(crate) plex: Option<Playback>,
    pub(crate) quven: Option<Playback>,
}

/// Evidence quality is descriptive, not a forecast probability.
#[derive(Serialize, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Coverage {
    Sufficient,
    Insufficient,
    Stale,
}

/// Read-only historical signal that never claims future impact.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Signal {
    source: &'static str,
    coverage: Coverage,
    samples: usize,
    span_hours: u64,
    observed_peak_sessions: Option<usize>,
    observed_peak_bandwidth_kbps: Option<u64>,
    transcode_percent: Option<u64>,
    pressure: &'static str,
    explanation: &'static str,
}

/// Aggregated conservative signals; no storage or transcoding actions.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Report {
    read_only: bool,
    window_days: u8,
    sources: Vec<Signal>,
}

fn evaluate(source: &'static str, observations: &[Observation], now: u64) -> Signal {
    let mut times = BTreeSet::new();
    let mut count = 0usize;
    let mut first = None;
    let mut last = None;
    let mut peak_sessions = 0usize;
    let mut peak_bandwidth = None;
    let mut bandwidth_points = 0usize;
    let mut transcodes = 0u64;
    let mut known_sessions = 0u64;
    let mut modes_complete = true;
    let mut gap_ok = true;
    let mut previous = None;
    for item in observations {
        if item.time > now || item.time < now.saturating_sub(14 * 86400) || !times.insert(item.time)
        {
            continue;
        }
        let current = if source == "plex" {
            item.plex
        } else {
            item.quven
        };
        let Some(value) = current else {
            continue;
        };
        if let Some(prev) = previous {
            if item.time.saturating_sub(prev) > MAX_GAP_SECONDS {
                gap_ok = false;
            }
        }
        previous = Some(item.time);
        count += 1;
        first.get_or_insert(item.time);
        last = Some(item.time);
        peak_sessions = peak_sessions.max(value.sessions);
        if let Some(bandwidth) = value.bandwidth_kbps {
            peak_bandwidth = Some(peak_bandwidth.unwrap_or(0u64).max(bandwidth));
            bandwidth_points += 1;
        }
        if let Some(transcode) = value.transcodes {
            if transcode <= value.sessions {
                transcodes = transcodes.saturating_add(transcode as u64);
                known_sessions = known_sessions.saturating_add(value.sessions as u64);
            } else {
                modes_complete = false;
            }
        } else {
            modes_complete = false;
        }
    }
    let span = last.unwrap_or(0u64).saturating_sub(first.unwrap_or(0u64));
    let coverage = if last.is_none_or(|t| now.saturating_sub(t) > FRESH_SECONDS) {
        Coverage::Stale
    } else if count < MIN_SAMPLES || span < MIN_SPAN_SECONDS || !gap_ok {
        Coverage::Insufficient
    } else {
        Coverage::Sufficient
    };
    let ratio = if modes_complete && known_sessions > 0 {
        Some(transcodes.saturating_mul(100) / known_sessions)
    } else {
        None
    };
    let pressure = if coverage != Coverage::Sufficient {
        "unknown"
    } else if peak_sessions >= HIGH_SESSION_PEAK
        || ratio.is_some_and(|percent| {
            percent >= HIGH_TRANSCODE_PERCENT && known_sessions >= MIN_PEAK_SAMPLES as u64
        })
    {
        "review"
    } else {
        "no_observed_signal"
    };
    Signal {
        source,
        coverage,
        samples: count,
        span_hours: span / 3600,
        observed_peak_sessions: (count > 0).then_some(peak_sessions),
        observed_peak_bandwidth_kbps: (bandwidth_points >= MIN_PEAK_SAMPLES)
            .then_some(peak_bandwidth)
            .flatten(),
        transcode_percent: ratio,
        pressure,
        explanation: "historical_samples_only",
    }
}

/// Evaluates source-isolated samples without claiming personal trends.
pub(crate) fn summarize(items: &[Observation], now: u64) -> Report {
    Report {
        read_only: true,
        window_days: 14,
        sources: ["plex", "quven"]
            .into_iter()
            .map(|name| evaluate(name, items, now))
            .collect(),
    }
}

/// Historical queue depth is a source-specific sample, not a download ETA.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct QueueSignal {
    source: &'static str,
    coverage: Coverage,
    samples: usize,
    span_hours: u64,
    latest_queued: Option<u64>,
    peak_queued: Option<u64>,
    pressure: &'static str,
    explanation: &'static str,
}

/// Computes a bounded historical queue signal without mixing server identities.
pub(crate) fn queue_signal(source: &'static str, samples: &[(u64, u64)], now: u64) -> QueueSignal {
    let mut unique = BTreeSet::new();
    let mut first = None;
    let mut last = None;
    let mut latest = None;
    let mut peak = None;
    let mut gaps_ok = true;
    let mut prior = None;
    let mut count = 0;
    for &(time, queued) in samples {
        if time > now
            || time < now.saturating_sub(14 * 86400)
            || queued > 1_000_000
            || !unique.insert(time)
        {
            continue;
        }
        if let Some(previous) = prior {
            if time.saturating_sub(previous) > MAX_GAP_SECONDS {
                gaps_ok = false;
            }
        }
        prior = Some(time);
        first.get_or_insert(time);
        last = Some(time);
        latest = Some(queued);
        peak = Some(peak.unwrap_or(0u64).max(queued));
        count += 1;
    }
    let span = last.unwrap_or(0u64).saturating_sub(first.unwrap_or(0u64));
    let coverage = if count == 0 {
        Coverage::Insufficient
    } else if last.is_none_or(|value| now.saturating_sub(value) > FRESH_SECONDS) {
        Coverage::Stale
    } else if count < MIN_SAMPLES || span < MIN_SPAN_SECONDS || !gaps_ok {
        Coverage::Insufficient
    } else {
        Coverage::Sufficient
    };
    let pressure = if coverage != Coverage::Sufficient {
        "unknown"
    } else if latest.is_some_and(|value| value >= 5) {
        "review"
    } else {
        "no_observed_signal"
    };
    QueueSignal {
        source,
        coverage,
        samples: count,
        span_hours: span / 3600,
        latest_queued: latest,
        peak_queued: peak,
        pressure,
        explanation: "historical_queue_depth_only",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn series(count: usize, peak: usize) -> Vec<Observation> {
        (0..count)
            .map(|i| Observation {
                time: 1_000_000 + i as u64 * 3600,
                plex: Some(Playback {
                    sessions: peak,
                    transcodes: Some(peak),
                    bandwidth_kbps: Some(5000),
                }),
                quven: None,
            })
            .collect()
    }
    #[test]
    fn short_history_does_not_claim_pressure() {
        let data = series(12, 4);
        let source = summarize(&data, 1_000_000 + 11 * 3600).sources.remove(0);
        assert_eq!(source.coverage, Coverage::Insufficient);
        assert_eq!(source.pressure, "unknown");
    }
    #[test]
    fn long_fresh_history_yields_historical_review_signal() {
        let data = series(97, 3);
        let source = summarize(&data, 1_000_000 + 96 * 3600).sources.remove(0);
        assert_eq!(source.coverage, Coverage::Sufficient);
        assert_eq!(source.pressure, "review");
        assert_eq!(source.observed_peak_sessions, Some(3));
        assert_eq!(source.transcode_percent, Some(100));
    }
    #[test]
    fn sparse_and_stale_sources_are_not_treated_as_healthy() {
        let data = series(97, 0);
        let source = summarize(&data, 1_000_000 + 110 * 3600).sources.remove(0);
        assert_eq!(source.coverage, Coverage::Stale);
        assert_eq!(source.pressure, "unknown");
    }
    #[test]
    fn missing_transcode_counts_do_not_become_zero() {
        let mut data = series(97, 1);
        data[4].plex = Some(Playback {
            sessions: 1,
            transcodes: None,
            bandwidth_kbps: None,
        });
        let source = summarize(&data, 1_000_000 + 96 * 3600).sources.remove(0);
        assert_eq!(source.transcode_percent, None);
        assert_eq!(source.observed_peak_bandwidth_kbps, Some(5000));
    }
    #[test]
    fn queue_pressure_requires_broad_fresh_history() {
        let start = 1_000_000u64;
        let points: Vec<_> = (0..97)
            .map(|hour| (start + hour * 3600, if hour > 80 { 6 } else { 0 }))
            .collect();
        let recent = queue_signal("radarr", &points, start + 96 * 3600);
        assert_eq!(recent.coverage, Coverage::Sufficient);
        assert_eq!(recent.pressure, "review");
        assert_eq!(recent.latest_queued, Some(6));
        let short = queue_signal("radarr", &points[..12], start + 11 * 3600);
        assert_eq!(short.coverage, Coverage::Insufficient);
        assert_eq!(short.pressure, "unknown");
    }
    #[test]
    fn sparse_or_unavailable_queue_history_cannot_be_healthy() {
        let start = 1_000_000u64;
        let points = [(start, 7), (start + 90 * 3600, 0)];
        let sparse = queue_signal("sonarr", &points, start + 90 * 3600);
        assert_eq!(sparse.coverage, Coverage::Insufficient);
        assert_eq!(sparse.pressure, "unknown");
        let empty = queue_signal("sonarr", &[], start);
        assert_eq!(empty.coverage, Coverage::Insufficient);
        assert_eq!(empty.latest_queued, None);
    }
    #[test]
    fn independent_source_missing_never_inherits_plex_pressure() {
        let data = series(97, 5);
        let source = summarize(&data, 1_000_000 + 96 * 3600).sources.remove(1);
        assert_eq!(source.pressure, "unknown");
    }
}
