use super::*;

fn finding(availability: Availability, evidence: Vec<Evidence>) -> Finding {
    Finding {
        kind: FindingKind::Anomaly,
        severity: Severity::Warning,
        confidence: Confidence::High,
        availability,
        code: "observed_anomaly",
        evidence,
    }
}

#[test]
fn unavailable_sources_are_not_reported_as_healthy() {
    let mut analyzer = Analyzer::new();
    analyzer.source(Source::Radarr, Availability::Confirmed);
    analyzer.source(Source::Sonarr, Availability::Unavailable);
    let report = analyzer.finish();
    assert!(report.incomplete);
    assert!(report.findings.is_empty());
    assert_eq!(report.sources[&Source::Sonarr], Availability::Unavailable);
}

#[test]
fn no_sources_means_unknown_not_a_successful_empty_scan() {
    let report = Analyzer::new().finish();
    assert!(report.incomplete);
    assert_eq!(report.total_findings, 0);
}

#[test]
fn unverified_data_cannot_claim_high_confidence() {
    let mut analyzer = Analyzer::new();
    analyzer.source(Source::Radarr, Availability::Partial);
    analyzer.observe(finding(
        Availability::Partial,
        vec![Evidence {
            source: Source::Radarr,
            native_id: Some(2),
        }],
    ));
    analyzer.observe(finding(Availability::Confirmed, Vec::new()));
    let report = analyzer.finish();
    assert!(report
        .findings
        .iter()
        .all(|f| f.confidence == Confidence::Unverified));
}

#[test]
fn evidence_and_findings_are_bounded_without_losing_totals() {
    let mut analyzer = Analyzer::new();
    analyzer.source(Source::MediaDoctor, Availability::Confirmed);
    for _ in 0..600 {
        analyzer.observe(finding(
            Availability::Confirmed,
            vec![
                Evidence {
                    source: Source::MediaDoctor,
                    native_id: Some(1),
                };
                12
            ],
        ));
    }
    let report = analyzer.finish();
    assert_eq!(report.total_findings, 600);
    assert_eq!(report.findings.len(), MAX_FINDINGS);
    assert_eq!(report.omitted_findings, 100);
    assert_eq!(report.findings[0].evidence.len(), MAX_EVIDENCE);
    assert!(report.incomplete);
}

#[test]
fn a_complete_empty_scan_is_only_confirmed_for_recorded_sources() {
    let mut analyzer = Analyzer::new();
    analyzer.source(Source::Radarr, Availability::Confirmed);
    let report = analyzer.finish();
    assert!(!report.incomplete);
    assert_eq!(report.total_findings, 0);
}

#[test]
fn catalogs_reuse_diagnostic_evidence_and_bounded_storage_candidates() {
    let catalog = serde_json::json!({
        "movies":[],
        "diagnostics":{"totalFindings":3,"findings":[
            {"kind":"zero_size","severity":"warning","mediaId":7},
            {"kind":"unknown_codec","severity":"information","mediaId":null}
        ]},
        "storage":{"largest":[{"id":8,"av1Review":true},{"id":9,"av1Review":false}]}
    });
    let report = summarize_catalogs(
        Availability::Confirmed,
        Availability::Confirmed,
        Some(&catalog),
    );
    assert_eq!(report.sources[&Source::MediaDoctor], Availability::Partial);
    assert_eq!(
        report.sources[&Source::StorageOptimizer],
        Availability::Partial
    );
    assert_eq!(report.sources[&Source::Plex], Availability::Unknown);
    assert_eq!(report.total_findings, 4);
    assert_eq!(report.omitted_findings, 2);
    assert_eq!(report.findings.len(), 2);
    assert_eq!(report.findings[0].confidence, Confidence::High);
    assert_eq!(report.findings[1].confidence, Confidence::Limited);
    assert_eq!(report.findings[1].kind, FindingKind::Opportunity);
}

#[test]
fn unavailable_or_invalid_catalog_is_never_reported_as_healthy() {
    let unavailable = summarize_catalogs(Availability::Unavailable, Availability::Unknown, None);
    assert!(unavailable.incomplete);
    assert_eq!(
        unavailable.sources[&Source::Radarr],
        Availability::Unavailable
    );
    let invalid = serde_json::json!({"movies":"broken"});
    let report = summarize_catalogs(
        Availability::Confirmed,
        Availability::Confirmed,
        Some(&invalid),
    );
    assert_eq!(report.sources[&Source::Radarr], Availability::Partial);
    assert!(report.incomplete);
}

#[test]
fn confirmed_finding_requires_a_confirmed_source_and_valid_native_identity() {
    let mut analyzer = Analyzer::new();
    analyzer.source(Source::Radarr, Availability::Partial);
    analyzer.observe(finding(
        Availability::Confirmed,
        vec![Evidence {
            source: Source::Radarr,
            native_id: Some(5),
        }],
    ));
    analyzer.source(Source::Radarr, Availability::Confirmed);
    analyzer.observe(finding(
        Availability::Confirmed,
        vec![Evidence {
            source: Source::Radarr,
            native_id: Some(0),
        }],
    ));
    analyzer.observe(finding(
        Availability::Confirmed,
        vec![Evidence {
            source: Source::Sonarr,
            native_id: Some(5),
        }],
    ));
    analyzer.observe(finding(
        Availability::Confirmed,
        vec![Evidence {
            source: Source::Radarr,
            native_id: Some(5),
        }],
    ));
    let report = analyzer.finish();
    assert_eq!(report.findings.len(), 4);
    assert_eq!(report.findings[0].confidence, Confidence::Unverified);
    assert_eq!(report.findings[1].confidence, Confidence::Unverified);
    assert_eq!(report.findings[2].confidence, Confidence::Unverified);
    assert_eq!(report.findings[3].confidence, Confidence::High);
}

#[test]
fn mixed_and_truncated_evidence_never_increases_confidence() {
    let mut analyzer = Analyzer::new();
    analyzer.source(Source::Radarr, Availability::Confirmed);
    analyzer.source(Source::Sonarr, Availability::Unavailable);
    analyzer.observe(finding(
        Availability::Confirmed,
        vec![
            Evidence {
                source: Source::Radarr,
                native_id: Some(7),
            },
            Evidence {
                source: Source::Sonarr,
                native_id: Some(8),
            },
        ],
    ));
    let report = analyzer.finish();
    assert_eq!(report.findings[0].confidence, Confidence::Unverified);
    assert!(report.incomplete);
}

#[test]
fn unknown_catalog_diagnostic_is_omitted_without_claiming_a_verified_finding() {
    let catalog = serde_json::json!({
        "movies":[],
        "diagnostics":{"totalFindings":1,"findings":[
            {"kind":"future_kind","severity":"warning","mediaId":9}
        ]}
    });
    let report = summarize_catalogs(
        Availability::Confirmed,
        Availability::Confirmed,
        Some(&catalog),
    );
    assert!(report.findings.is_empty());
    assert_eq!(report.total_findings, 1);
    assert_eq!(report.omitted_findings, 1);
    assert!(report.incomplete);
}

#[test]
fn evidence_truncation_cannot_hide_an_unavailable_provider() {
    let mut analyzer = Analyzer::new();
    analyzer.source(Source::Radarr, Availability::Confirmed);
    analyzer.source(Source::Sonarr, Availability::Unavailable);
    let mut evidence = vec![
        Evidence {
            source: Source::Radarr,
            native_id: Some(3),
        };
        MAX_EVIDENCE
    ];
    evidence.push(Evidence {
        source: Source::Sonarr,
        native_id: Some(7),
    });
    analyzer.observe(finding(Availability::Confirmed, evidence));
    let report = analyzer.finish();
    assert_eq!(report.findings[0].evidence.len(), MAX_EVIDENCE);
    assert_eq!(report.findings[0].confidence, Confidence::Unverified);
}

#[test]
fn source_downgrade_invalidates_an_earlier_high_confidence_finding() {
    let mut analyzer = Analyzer::new();
    analyzer.source(Source::Radarr, Availability::Confirmed);
    analyzer.observe(finding(
        Availability::Confirmed,
        vec![Evidence {
            source: Source::Radarr,
            native_id: Some(3),
        }],
    ));
    analyzer.source(Source::Radarr, Availability::Unavailable);
    let report = analyzer.finish();
    assert_eq!(report.findings[0].confidence, Confidence::Unverified);
    assert!(report.incomplete);
}

#[test]
fn malformed_existing_catalog_sections_are_explicitly_incomplete() {
    let catalog = serde_json::json!({
        "movies":[],
        "diagnostics":{"findings":"not an array"},
        "storage":{"largest":"not an array"}
    });
    let report = summarize_catalogs(
        Availability::Confirmed,
        Availability::Confirmed,
        Some(&catalog),
    );
    assert_eq!(report.sources[&Source::MediaDoctor], Availability::Partial);
    assert_eq!(
        report.sources[&Source::StorageOptimizer],
        Availability::Partial
    );
    assert_eq!(report.total_findings, 2);
    assert_eq!(report.omitted_findings, 2);
    assert!(report.incomplete);
}

#[test]
fn repeated_catalog_analysis_is_deterministic() {
    let catalog = serde_json::json!({
        "movies":[],
        "diagnostics":{"totalFindings":1,"findings":[
            {"kind":"zero_size","severity":"warning","mediaId":12}
        ]}
    });
    let first = summarize_catalogs(
        Availability::Confirmed,
        Availability::Confirmed,
        Some(&catalog),
    );
    let second = summarize_catalogs(
        Availability::Confirmed,
        Availability::Confirmed,
        Some(&catalog),
    );
    assert_eq!(
        serde_json::to_value(first).unwrap(),
        serde_json::to_value(second).unwrap()
    );
}

#[test]
fn unverified_observation_makes_an_otherwise_confirmed_report_incomplete() {
    let mut analyzer = Analyzer::new();
    analyzer.source(Source::Radarr, Availability::Confirmed);
    analyzer.observe(finding(Availability::Confirmed, Vec::new()));
    let report = analyzer.finish();
    assert!(report.incomplete);
    assert_eq!(report.findings[0].confidence, Confidence::Unverified);
}

#[test]
fn high_volume_observations_remain_bounded_and_deterministic() {
    let mut analyzer = Analyzer::new();
    analyzer.source(Source::Radarr, Availability::Confirmed);
    for id in 1..=20_000 {
        analyzer.observe(finding(
            Availability::Confirmed,
            vec![Evidence {
                source: Source::Radarr,
                native_id: Some(id),
            }],
        ));
    }
    let report = analyzer.finish();
    assert_eq!(report.total_findings, 20_000);
    assert_eq!(report.findings.len(), MAX_FINDINGS);
    assert_eq!(report.omitted_findings, 20_000 - MAX_FINDINGS);
    assert!(report.incomplete);
    assert_eq!(report.findings[0].evidence[0].native_id, Some(1));
    assert_eq!(report.findings[499].evidence[0].native_id, Some(500));
}

#[test]
fn sonarr_availability_survives_radarr_outage_without_fabricated_findings() {
    let report = summarize_catalogs(Availability::Unavailable, Availability::Confirmed, None);
    assert_eq!(report.sources[&Source::Radarr], Availability::Unavailable);
    assert_eq!(report.sources[&Source::Sonarr], Availability::Confirmed);
    assert_eq!(report.sources[&Source::MediaDoctor], Availability::Unknown);
    assert_eq!(report.total_findings, 0);
    assert!(report.incomplete);
}

#[test]
fn contradictory_diagnostic_total_is_not_silently_accepted() {
    let catalog = serde_json::json!({
        "movies":[],
        "diagnostics":{"totalFindings":0,"findings":[
            {"kind":"zero_size","severity":"warning","mediaId":5}
        ]}
    });
    let report = summarize_catalogs(
        Availability::Confirmed,
        Availability::Confirmed,
        Some(&catalog),
    );
    assert_eq!(report.findings.len(), 1);
    assert_eq!(report.omitted_findings, 1);
    assert!(report.incomplete);
}

#[test]
fn diagnostic_total_missing_or_wrong_type_is_always_incomplete() {
    for diagnostics in [
        serde_json::json!({"findings":[
            {"kind":"zero_size","severity":"warning","mediaId":7}
        ]}),
        serde_json::json!({"totalFindings":"1","findings":[
            {"kind":"zero_size","severity":"warning","mediaId":7}
        ]}),
    ] {
        let catalog = serde_json::json!({"movies":[],"diagnostics":diagnostics});
        let report = summarize_catalogs(
            Availability::Confirmed,
            Availability::Confirmed,
            Some(&catalog),
        );
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.omitted_findings, 1);
        assert!(report.incomplete);
    }
}

#[test]
fn diagnostic_overflow_keeps_bounded_findings_and_saturated_counters() {
    let catalog = serde_json::json!({
        "movies":[],
        "diagnostics":{"totalFindings":u64::MAX,"findings":[
            {"kind":"zero_size","severity":"warning","mediaId":3}
        ]}
    });
    let report = summarize_catalogs(
        Availability::Confirmed,
        Availability::Confirmed,
        Some(&catalog),
    );
    assert_eq!(report.findings.len(), 1);
    assert!(report.incomplete);
    assert!(report.omitted_findings > 0);
}
