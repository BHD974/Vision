use serde::Serialize;
use std::collections::BTreeMap;

const MAX_EVIDENCE: usize = 8;
const MAX_FINDINGS: usize = 500;

/// Data sources are stable names, never arbitrary upstream URLs.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Source {
    Radarr,
    Sonarr,
    Plex,
    Quven,
    Tdarr,
    Rdt,
    MediaDoctor,
    StorageOptimizer,
}

/// An explicit observation state; absent values never become zero.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Availability {
    Confirmed,
    Partial,
    Unknown,
    Unavailable,
}

/// What kind of observation was made, without implying an action.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FindingKind {
    Anomaly,
    Opportunity,
    Information,
}

/// Observation severity, independent of its confidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Severity {
    Warning,
    Information,
}

/// Conservative confidence in the evidence, not a probabilistic score.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Confidence {
    High,
    Limited,
    Unverified,
}

/// A safe provenance reference, with a source-local identifier only.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Evidence {
    pub(crate) source: Source,
    pub(crate) native_id: Option<u64>,
}

/// A bounded, explainable read-only observation.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Finding {
    pub(crate) kind: FindingKind,
    pub(crate) severity: Severity,
    pub(crate) confidence: Confidence,
    pub(crate) availability: Availability,
    pub(crate) code: &'static str,
    pub(crate) evidence: Vec<Evidence>,
}

/// Summary is deliberately independent of external HTTP clients.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Report {
    pub(crate) sources: BTreeMap<Source, Availability>,
    pub(crate) findings: Vec<Finding>,
    pub(crate) total_findings: usize,
    pub(crate) omitted_findings: usize,
    pub(crate) incomplete: bool,
}

/// Returns true only for a confirmed observation backed by verified source-local IDs.
fn valid_provenance(sources: &BTreeMap<Source, Availability>, finding: &Finding) -> bool {
    finding.availability == Availability::Confirmed
        && !finding.evidence.is_empty()
        && finding.evidence.iter().all(|proof| {
            proof.native_id.is_some_and(|id| id > 0)
                && sources.get(&proof.source) == Some(&Availability::Confirmed)
        })
}

/// Incremental deterministic builder with bounded output size.
#[derive(Default)]
pub(crate) struct Analyzer {
    sources: BTreeMap<Source, Availability>,
    findings: Vec<Finding>,
    total_findings: usize,
}

impl Analyzer {
    /// Creates a read-only analyzer with no assumed availability.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Records a source state without inventing observations.
    pub(crate) fn source(&mut self, source: Source, status: Availability) {
        self.sources.insert(source, status);
    }

    /// Adds one observation, treating truncated or unsupported evidence conservatively.
    pub(crate) fn observe(&mut self, mut finding: Finding) {
        let truncated = finding.evidence.len() > MAX_EVIDENCE;
        finding.evidence.truncate(MAX_EVIDENCE);
        if truncated || !valid_provenance(&self.sources, &finding) {
            finding.confidence = Confidence::Unverified;
        }
        self.total_findings = self.total_findings.saturating_add(1);
        if self.findings.len() < MAX_FINDINGS {
            self.findings.push(finding);
        }
    }

    /// Counts observations truncated by an upstream bounded diagnostic report.
    pub(crate) fn omitted(&mut self, count: usize) {
        self.total_findings = self.total_findings.saturating_add(count);
    }

    /// Finishes without silently treating missing sources as healthy.
    pub(crate) fn finish(mut self) -> Report {
        for finding in &mut self.findings {
            if !valid_provenance(&self.sources, finding) {
                finding.confidence = Confidence::Unverified;
            }
        }
        let omitted_findings = self.total_findings.saturating_sub(self.findings.len());
        let incomplete = self.sources.is_empty()
            || self
                .findings
                .iter()
                .any(|finding| finding.confidence == Confidence::Unverified)
            || self
                .sources
                .values()
                .any(|status| *status != Availability::Confirmed)
            || omitted_findings > 0;
        Report {
            sources: self.sources,
            findings: self.findings,
            total_findings: self.total_findings,
            omitted_findings,
            incomplete,
        }
    }
}

/// Creates a conservative report from existing sanitized catalog projections.
pub(crate) fn summarize_catalogs(
    radarr: Availability,
    sonarr: Availability,
    catalog: Option<&serde_json::Value>,
) -> Report {
    use serde_json::Value;
    let mut analyzer = Analyzer::new();
    for source in [
        Source::Radarr,
        Source::Sonarr,
        Source::Plex,
        Source::Quven,
        Source::Tdarr,
        Source::Rdt,
        Source::MediaDoctor,
        Source::StorageOptimizer,
    ] {
        analyzer.source(source, Availability::Unknown);
    }
    analyzer.source(Source::Radarr, radarr);
    analyzer.source(Source::Sonarr, sonarr);
    // Sonarr availability remains independent even when Radarr cannot be read.
    if radarr != Availability::Confirmed {
        return analyzer.finish();
    }
    let Some(catalog) = catalog else {
        analyzer.source(Source::Radarr, Availability::Partial);
        return analyzer.finish();
    };
    if catalog.get("movies").and_then(Value::as_array).is_none() {
        analyzer.source(Source::Radarr, Availability::Partial);
        return analyzer.finish();
    }
    if let Some(diagnostics) = catalog.get("diagnostics") {
        // The Sonarr episode-file scan is not executed by this summary.
        analyzer.source(Source::MediaDoctor, Availability::Partial);
        if let Some(entries) = diagnostics.get("findings").and_then(Value::as_array) {
            for entry in entries {
                let code = match entry.get("kind").and_then(Value::as_str) {
                    Some("monitored_missing") => "radarr_monitored_missing",
                    Some("zero_size") => "radarr_zero_size",
                    Some("unknown_size") => "radarr_unknown_size",
                    Some("unknown_codec") => "radarr_unknown_codec",
                    Some("unknown_resolution") => "radarr_unknown_resolution",
                    Some("invalid_identity") => "radarr_invalid_identity",
                    Some("duplicate_identity") => "radarr_duplicate_identity",
                    _ => {
                        analyzer.omitted(1);
                        continue;
                    }
                };
                let severity = match entry.get("severity").and_then(Value::as_str) {
                    Some("warning") => Severity::Warning,
                    Some("information") => Severity::Information,
                    _ => {
                        analyzer.omitted(1);
                        continue;
                    }
                };
                let Some(id) = entry
                    .get("mediaId")
                    .and_then(Value::as_u64)
                    .filter(|id| *id > 0)
                else {
                    analyzer.omitted(1);
                    continue;
                };
                analyzer.observe(Finding {
                    kind: match severity {
                        Severity::Warning => FindingKind::Anomaly,
                        Severity::Information => FindingKind::Information,
                    },
                    severity,
                    confidence: Confidence::High,
                    availability: Availability::Confirmed,
                    code,
                    evidence: vec![Evidence {
                        source: Source::Radarr,
                        native_id: Some(id),
                    }],
                });
            }
            match diagnostics.get("totalFindings").and_then(Value::as_u64) {
                Some(total) => match usize::try_from(total) {
                    Ok(total) if total >= entries.len() => {
                        analyzer.omitted(total - entries.len());
                    }
                    _ => analyzer.omitted(1),
                },
                None => analyzer.omitted(1),
            }
        } else {
            analyzer.omitted(1);
        }
    }
    if let Some(storage) = catalog.get("storage") {
        analyzer.source(Source::StorageOptimizer, Availability::Partial);
        if let Some(largest) = storage.get("largest").and_then(Value::as_array) {
            for item in largest.iter().take(20) {
                if item.get("av1Review").and_then(Value::as_bool) != Some(true) {
                    continue;
                }
                let Some(native_id) = item.get("id").and_then(Value::as_u64).filter(|id| *id > 0)
                else {
                    continue;
                };
                analyzer.observe(Finding {
                    kind: FindingKind::Opportunity,
                    severity: Severity::Information,
                    confidence: Confidence::Limited,
                    availability: Availability::Confirmed,
                    code: "radarr_codec_review_candidate",
                    evidence: vec![Evidence {
                        source: Source::Radarr,
                        native_id: Some(native_id),
                    }],
                });
            }
        } else {
            analyzer.omitted(1);
        }
    }
    analyzer.finish()
}

#[cfg(test)]
#[path = "intelligence_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "intelligence_missing_ids_tests.rs"]
mod missing_ids_tests;

#[cfg(test)]
#[path = "intelligence_series_tests.rs"]
mod series_tests;

const LARGE_SERIES_BYTES: u64 = 100 * 1024 * 1024 * 1024;

/// Adds independently observed Sonarr series sizes without claiming physical savings.
pub(crate) fn extend_series_report(
    mut report: Report,
    catalog: Option<&serde_json::Value>,
) -> Report {
    if report.sources.get(&Source::Sonarr) != Some(&Availability::Confirmed) {
        return report;
    }
    let Some(series) = catalog
        .and_then(|value| value.get("series"))
        .and_then(serde_json::Value::as_array)
    else {
        report.sources.insert(Source::Sonarr, Availability::Partial);
        report.incomplete = true;
        return report;
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut duplicates = std::collections::BTreeSet::new();
    for item in series {
        if let Some(id) = item["id"].as_u64().filter(|id| *id > 0) {
            if !seen.insert(id) {
                duplicates.insert(id);
            }
        }
    }
    for item in series {
        let Some(id) = item["id"].as_u64().filter(|id| *id > 0) else {
            report.incomplete = true;
            continue;
        };
        if duplicates.contains(&id) {
            report.incomplete = true;
            continue;
        }
        let Some(seasons) = item["seasons"].as_array() else {
            report.incomplete = true;
            continue;
        };
        let mut season_ids = std::collections::BTreeSet::new();
        let size = seasons.iter().try_fold(0u64, |sum, season| {
            if !season_ids.insert(season["seasonNumber"].as_u64()?) {
                return None;
            }
            sum.checked_add(season["statistics"]["sizeOnDisk"].as_u64()?)
        });
        let Some(size) = size else {
            report.incomplete = true;
            continue;
        };
        if size < LARGE_SERIES_BYTES {
            continue;
        }
        report.total_findings = report.total_findings.saturating_add(1);
        if report.findings.len() < MAX_FINDINGS {
            report.findings.push(Finding {
                kind: FindingKind::Opportunity,
                severity: Severity::Information,
                confidence: Confidence::Limited,
                availability: Availability::Confirmed,
                code: "sonarr_large_series",
                evidence: vec![Evidence {
                    source: Source::Sonarr,
                    native_id: Some(id),
                }],
            });
        }
    }
    report.omitted_findings = report.total_findings.saturating_sub(report.findings.len());
    report.incomplete |= report.omitted_findings > 0;
    report
}

/// Classifies native free metric coverage without treating unavailable values as zero.
pub(crate) fn tdarr_coverage(
    configured: bool,
    metrics: Option<&serde_json::Value>,
) -> Availability {
    if !configured {
        return Availability::Unknown;
    }
    let Some(entries) = metrics.and_then(serde_json::Value::as_array) else {
        return Availability::Unavailable;
    };
    if entries.len() == 5
        && entries.iter().all(|entry| {
            entry["status"].as_str() == Some("ok")
                && entry["value"].as_f64().is_some_and(|value| value >= 0.0)
        })
    {
        Availability::Confirmed
    } else {
        Availability::Partial
    }
}
