use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

const MAX_FINDINGS: usize = 500;

/// Severity describes observed metadata, not physical file integrity.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Severity {
    Warning,
    Information,
}

/// Stable diagnostic categories.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FindingKind {
    MonitoredMissing,
    ZeroSize,
    UnknownSize,
    UnknownCodec,
    UnknownResolution,
    InvalidIdentity,
    DuplicateIdentity,
    ForeignSeriesFile,
}

/// A read-only observation associated with a native movie identity.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Finding {
    kind: FindingKind,
    severity: Severity,
    media_id: Option<u64>,
    title: Option<String>,
}

/// Bounded report with an explicit count of omitted findings.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Report {
    scanned: usize,
    total_findings: usize,
    by_kind: BTreeMap<FindingKind, usize>,
    by_severity: BTreeMap<Severity, usize>,
    findings: Vec<Finding>,
    #[serde(skip)]
    warning_shown: usize,
}

impl Report {
    fn add(&mut self, movie: &Value, kind: FindingKind, severity: Severity) {
        self.total_findings += 1;
        *self.by_kind.entry(kind).or_insert(0) += 1;
        *self.by_severity.entry(severity).or_insert(0) += 1;
        if severity == Severity::Warning && self.warning_shown == MAX_FINDINGS {
            return;
        }
        if severity == Severity::Information && self.findings.len() == MAX_FINDINGS {
            return;
        }
        let finding = Finding {
            kind,
            severity,
            media_id: movie.get("id").and_then(Value::as_u64).filter(|id| *id > 0),
            title: movie
                .get("title")
                .or_else(|| movie.get("sceneName"))
                .and_then(Value::as_str)
                .map(|title| title.chars().take(300).collect()),
        };
        if severity == Severity::Warning {
            self.findings.insert(self.warning_shown, finding);
            self.warning_shown += 1;
            self.findings.truncate(MAX_FINDINGS);
        } else {
            self.findings.push(finding);
        }
    }
}

// Only missing or explicitly unknown declarations are diagnostics. Legacy source
// profiles such as DVD or SDTV are valid labels without a known pixel height.
fn missing_resolution(value: Option<&str>) -> bool {
    value.is_none_or(|quality| {
        let normalized = quality.trim();
        normalized.is_empty() || normalized.eq_ignore_ascii_case("unknown")
    })
}

/// Inspect declared Radarr metadata without inferring physical corruption.
pub(crate) fn inspect_radarr(movies: &[Value]) -> Report {
    let mut report = Report::default();
    let mut ids = HashSet::new();
    for movie in movies {
        report.scanned += 1;
        let Some(id) = movie.get("id").and_then(Value::as_u64).filter(|id| *id > 0) else {
            report.add(movie, FindingKind::InvalidIdentity, Severity::Warning);
            continue;
        };
        if !ids.insert(id) {
            report.add(movie, FindingKind::DuplicateIdentity, Severity::Warning);
            continue;
        }
        match movie.get("hasFile").and_then(Value::as_bool) {
            Some(false) if movie.get("monitored").and_then(Value::as_bool) == Some(true) => {
                report.add(movie, FindingKind::MonitoredMissing, Severity::Information);
            }
            Some(true) => inspect_file(movie, &mut report),
            _ => {}
        }
    }
    report
}

fn inspect_file(movie: &Value, report: &mut Report) {
    match movie.get("size").and_then(Value::as_u64) {
        Some(0) => report.add(movie, FindingKind::ZeroSize, Severity::Warning),
        None => report.add(movie, FindingKind::UnknownSize, Severity::Information),
        Some(_) => {}
    }
    if super::codec(movie.get("videoCodec").and_then(Value::as_str)) == super::Codec::Unknown {
        report.add(movie, FindingKind::UnknownCodec, Severity::Information);
    }
    if missing_resolution(movie.get("quality").and_then(Value::as_str)) {
        report.add(movie, FindingKind::UnknownResolution, Severity::Information);
    }
}

/// Inspect Sonarr episode-file metadata in bounded memory, one series at a time.
pub(crate) struct SonarrDiagnostics {
    report: Report,
    ids: HashSet<u64>,
    incomplete: bool,
    series_scanned: usize,
    series_total: usize,
}

impl SonarrDiagnostics {
    /// Start a Sonarr diagnostic pass without accessing media files.
    pub(crate) fn new() -> Self {
        Self {
            report: Report::default(),
            ids: HashSet::new(),
            incomplete: false,
            series_scanned: 0,
            series_total: 0,
        }
    }

    /// Record the total number of series declared by the catalog.
    pub(crate) fn set_series_total(&mut self, total: usize) {
        self.series_total = total;
    }

    /// Record a successfully retrieved series, including those without files.
    pub(crate) fn scanned_series(&mut self) {
        self.series_scanned += 1;
    }

    /// Inspect one native Sonarr episode file and verify its series ownership.
    pub(crate) fn inspect(&mut self, file: &Value, series_id: u64) {
        self.report.scanned += 1;
        if file.get("seriesId").and_then(Value::as_u64) != Some(series_id) {
            self.incomplete = true;
            self.report
                .add(file, FindingKind::ForeignSeriesFile, Severity::Warning);
            return;
        }
        let Some(id) = file.get("id").and_then(Value::as_u64).filter(|id| *id > 0) else {
            self.incomplete = true;
            self.report
                .add(file, FindingKind::InvalidIdentity, Severity::Warning);
            return;
        };
        if !self.ids.insert(id) {
            self.incomplete = true;
            self.report
                .add(file, FindingKind::DuplicateIdentity, Severity::Warning);
            return;
        }
        match file.get("size").and_then(Value::as_u64) {
            Some(0) => self
                .report
                .add(file, FindingKind::ZeroSize, Severity::Warning),
            None => self
                .report
                .add(file, FindingKind::UnknownSize, Severity::Information),
            Some(_) => {}
        }
        let codec = file
            .pointer("/mediaInfo/videoCodec")
            .and_then(Value::as_str);
        if super::codec(codec) == super::Codec::Unknown {
            self.report
                .add(file, FindingKind::UnknownCodec, Severity::Information);
        }
        let quality = file
            .pointer("/quality/quality/name")
            .and_then(Value::as_str);
        if missing_resolution(quality) {
            self.report
                .add(file, FindingKind::UnknownResolution, Severity::Information);
        }
    }

    /// Mark a failed series scan as incomplete instead of asserting no anomalies.
    pub(crate) fn skip_series(&mut self) {
        self.incomplete = true;
    }

    /// Finish and report observations, including incomplete status.
    pub(crate) fn finish(self) -> SonarrReport {
        SonarrReport {
            report: self.report,
            incomplete: self.incomplete || self.series_scanned != self.series_total,
            series_scanned: self.series_scanned,
            series_total: self.series_total,
        }
    }
}

/// Diagnostic findings accompanied by a truthful scan completeness marker.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SonarrReport {
    #[serde(flatten)]
    report: Report,
    incomplete: bool,
    series_scanned: usize,
    series_total: usize,
}

#[cfg(test)]
#[path = "media_doctor_tests.rs"]
mod tests;

// Playback evidence must cover the entire period of library membership.
#[cfg(test)]
mod playback_evidence {
    #[derive(Debug, PartialEq, Eq)]
    enum WatchStatus {
        Watched,
        NeverWatched,
        Unknown,
    }

    struct Evidence {
        watched: bool,
        identity_verified: bool,
        complete_since: Option<u64>,
    }

    fn classify(added_at: Option<u64>, sources: &[Evidence]) -> WatchStatus {
        if sources
            .iter()
            .any(|source| source.identity_verified && source.watched)
        {
            return WatchStatus::Watched;
        }
        if added_at.is_some_and(|added| {
            added > 0
                && !sources.is_empty()
                && sources.iter().all(|source| {
                    source.identity_verified
                        && source.complete_since.is_some_and(|since| since <= added)
                })
        }) {
            WatchStatus::NeverWatched
        } else {
            WatchStatus::Unknown
        }
    }

    #[test]
    fn incomplete_history_never_proves_absence_of_playback() {
        let plex = Evidence {
            watched: false,
            identity_verified: true,
            complete_since: Some(10),
        };
        let quven = Evidence {
            watched: false,
            identity_verified: true,
            complete_since: None,
        };
        assert_eq!(classify(Some(20), &[plex, quven]), WatchStatus::Unknown);
        assert_eq!(classify(Some(20), &[]), WatchStatus::Unknown);
    }

    #[test]
    fn positive_evidence_wins_and_full_coverage_is_required() {
        let source = |watched, since| Evidence {
            watched,
            identity_verified: true,
            complete_since: since,
        };
        assert_eq!(
            classify(Some(20), &[source(true, None), source(false, None)]),
            WatchStatus::Watched
        );
        assert_eq!(
            classify(
                Some(20),
                &[source(false, Some(10)), source(false, Some(20))]
            ),
            WatchStatus::NeverWatched
        );
        assert_eq!(
            classify(Some(20), &[source(false, Some(21))]),
            WatchStatus::Unknown
        );
    }
}
