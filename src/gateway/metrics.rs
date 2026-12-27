//! Bounded, process-local tool measurements; never stores arguments or response content.
use super::*;
use std::collections::VecDeque;

const LIMIT: usize = 512;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Outcome {
    Confirmed,
    Partial,
    Pending,
    Unavailable,
    Unspecified,
    Error,
}

impl Outcome {
    pub(super) fn from_output(value: &Value) -> Self {
        match value["availability"].as_str() {
            Some("confirmed") => Self::Confirmed,
            Some("partial") => Self::Partial,
            Some("pending") => Self::Pending,
            Some("unavailable") => Self::Unavailable,
            _ => Self::Unspecified,
        }
    }
}

pub(super) struct Measurement {
    outcome: Outcome,
    useful_ms: Option<u64>,
}

impl Default for Measurement {
    fn default() -> Self {
        Outcome::Unspecified.into()
    }
}

impl From<Outcome> for Measurement {
    fn from(outcome: Outcome) -> Self {
        Self {
            outcome,
            useful_ms: None,
        }
    }
}

impl Measurement {
    pub(super) fn from_output(value: &Value) -> Self {
        let outcome = Outcome::from_output(value);
        let useful = matches!(outcome, Outcome::Confirmed | Outcome::Partial)
            && value["shown"].as_u64().is_some_and(|n| n > 0)
            && value["releases"].as_array().is_some_and(|r| !r.is_empty());
        Self {
            outcome,
            useful_ms: value["searchDurationMs"].as_u64().filter(|_| useful),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Sample {
    assistant_id: String,
    tool: String,
    elapsed_ms: u64,
    payload_bytes: usize,
    failed: bool,
    useful_ms: Option<u64>,
    outcome: Outcome,
}

#[derive(Default)]
pub(super) struct Metrics {
    samples: VecDeque<Sample>,
}

impl Metrics {
    pub(super) fn record(
        &mut self,
        assistant_id: String,
        tool: String,
        elapsed_ms: u64,
        payload_bytes: usize,
        measurement: impl Into<Measurement>,
    ) {
        let Measurement { outcome, useful_ms } = measurement.into();
        if self.samples.len() >= LIMIT {
            self.samples.pop_front();
        }
        self.samples.push_back(Sample {
            assistant_id,
            tool,
            elapsed_ms,
            payload_bytes,
            failed: outcome == Outcome::Error,
            useful_ms,
            outcome,
        });
    }

    pub(super) fn snapshot(&self) -> Value {
        use std::collections::BTreeMap;
        let mut groups: BTreeMap<&str, Vec<&Sample>> = BTreeMap::new();
        for sample in &self.samples {
            groups.entry(&sample.tool).or_default().push(sample);
        }
        let mut summaries = Vec::new();
        for (tool, rows) in groups {
            let mut times: Vec<_> = rows.iter().map(|row| row.elapsed_ms).collect();
            times.sort_unstable();
            let n = times.len();
            let mut confirmed: Vec<_> = rows
                .iter()
                .filter(|row| row.outcome == Outcome::Confirmed)
                .map(|row| row.elapsed_ms)
                .collect();
            confirmed.sort_unstable();
            let rank = (confirmed.len() * 95).div_ceil(100);
            let confirmed_p95 = rank.checked_sub(1).and_then(|i| confirmed.get(i));
            let mut useful: Vec<_> = rows.iter().filter_map(|row| row.useful_ms).collect();
            useful.sort_unstable();
            let rank = (useful.len() * 95).div_ceil(100);
            let useful_p95 = rank.checked_sub(1).and_then(|i| useful.get(i));
            let mut sizes: Vec<_> = rows.iter().map(|row| row.payload_bytes).collect();
            sizes.sort_unstable();
            let max_bytes = sizes.last();
            let count = |state| rows.iter().filter(|row| row.outcome == state).count();
            summaries.push(json!({
                "tool":tool,"calls":n,"p50Ms":times[n.div_ceil(2)-1],
                "p95Ms":times[(n*95).div_ceil(100)-1],"maxMs":times[n-1],
                "usefulSearchP95Ms":useful_p95,"usefulSearchResponses":useful.len(),
                "p95PayloadBytes":sizes[(n*95).div_ceil(100)-1],
                "confirmedP95Ms":confirmed_p95,"maxPayloadBytes":max_bytes,
                "pending":count(Outcome::Pending),"partial":count(Outcome::Partial),
                "unavailable":count(Outcome::Unavailable),"errors":count(Outcome::Error),
                "confirmed":count(Outcome::Confirmed),"unspecified":count(Outcome::Unspecified)
            }));
        }
        json!({"windowLimit":LIMIT,"persistent":false,"samples":self.samples,"byTool":summaries})
    }
}

#[cfg(test)]
#[test]
fn metrics_are_bounded_and_keep_latest_samples() {
    let mut metrics = Metrics::default();
    for index in 0..=LIMIT {
        let name = "vision_status".into();
        metrics.record("example".into(), name, 1, index, Outcome::Confirmed);
    }
    assert_eq!(metrics.samples.len(), LIMIT);
    assert_eq!(metrics.samples.front().unwrap().payload_bytes, 1);
    assert_eq!(metrics.samples.back().unwrap().payload_bytes, LIMIT);
}

#[cfg(test)]
#[test]
fn latency_is_grouped_without_confusing_pending_and_confirmed_calls() {
    let mut metrics = Metrics::default();
    for ms in (1..=20).rev() {
        let state = if ms == 20 {
            Outcome::Pending
        } else {
            Outcome::Partial
        };
        metrics.record("a".into(), "search".into(), ms, 0, state);
    }
    metrics.record("b".into(), "status".into(), 500, 0, Outcome::Unavailable);
    let report = metrics.snapshot();
    let search = &report["byTool"][0];
    assert_eq!(search["calls"], 20);
    assert_eq!(search["p50Ms"], 10);
    assert_eq!(search["p95Ms"], 19);
    assert_eq!(search["maxMs"], 20);
    assert_eq!(search["pending"], 1);
    assert_eq!(search["partial"], 19);
    assert_eq!(report["byTool"][1]["unavailable"], 1);
    let data = json!({"availability":"private"});
    assert!(Outcome::from_output(&data) == Outcome::Unspecified);
}

#[cfg(test)]
#[test]
fn fast_pending_responses_do_not_hide_slow_confirmed_calls() {
    let mut metrics = Metrics::default();
    for _ in 0..30 {
        metrics.record("a".into(), "scan".into(), 1, 8, Outcome::Pending);
    }
    assert!(metrics.snapshot()["byTool"][0]["confirmedP95Ms"].is_null());
    metrics.record("a".into(), "scan".into(), 800, 900, Outcome::Confirmed);
    let summary = metrics.snapshot();
    let scan = &summary["byTool"][0];
    assert_eq!(scan["p95Ms"], 1);
    assert_eq!(scan["confirmedP95Ms"], 800);
    assert_eq!(scan["maxPayloadBytes"], 900);
    assert_eq!(scan["p95PayloadBytes"], 8);
}

#[cfg(test)]
#[test]
fn useful_latency_keeps_search_time_separate_from_poll_time() {
    let mut metrics = Metrics::default();
    for output in [
        json!({"availability":"pending"}),
        json!({"availability":"partial","shown":0,"searchDurationMs":9999,"releases":[]}),
        json!({"availability":"partial","shown":1,"searchDurationMs":800,
            "releases":[{"title":"private"}]}),
    ] {
        metrics.record(
            "example".into(),
            "candidates".into(),
            5,
            128,
            Measurement::from_output(&output),
        );
    }
    let report = metrics.snapshot();
    let row = &report["byTool"][0];
    assert_eq!(row["p95Ms"], 5);
    assert_eq!(row["usefulSearchP95Ms"], 800);
    assert_eq!(row["usefulSearchResponses"], 1);
    assert!(row["confirmedP95Ms"].is_null());
    assert!(!report.to_string().contains("private"));
}
