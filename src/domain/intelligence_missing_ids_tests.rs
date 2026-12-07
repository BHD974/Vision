use super::*;

#[test]
fn unknown_native_id_in_diagnostics_is_counted_but_not_emitted() {
    let catalog = serde_json::json!({
        "movies":[],
        "diagnostics":{"totalFindings":2,"findings":[
            {"kind":"zero_size","severity":"warning","mediaId":null},
            {"kind":"unknown_codec","severity":"information","mediaId":0}
        ]}
    });
    let report = summarize_catalogs(
        Availability::Confirmed,
        Availability::Confirmed,
        Some(&catalog),
    );
    assert!(report.findings.is_empty());
    assert_eq!(report.total_findings, 2);
    assert_eq!(report.omitted_findings, 2);
    assert!(report.incomplete);
}

#[test]
fn omitted_only_report_cannot_appear_complete() {
    let mut analyzer = Analyzer::new();
    analyzer.source(Source::Radarr, Availability::Confirmed);
    analyzer.omitted(3);
    let report = analyzer.finish();
    assert!(report.findings.is_empty());
    assert_eq!(report.total_findings, 3);
    assert_eq!(report.omitted_findings, 3);
    assert!(report.incomplete);
}

#[test]
fn missing_ids_stay_counted_across_diagnostic_overflow() {
    let catalog = serde_json::json!({
        "movies":[],
        "diagnostics":{"totalFindings":4,"findings":[
            {"kind":"zero_size","severity":"warning","mediaId":0},
            {"kind":"unknown_codec","severity":"information","mediaId":9}
        ]}
    });
    let report = summarize_catalogs(
        Availability::Confirmed,
        Availability::Confirmed,
        Some(&catalog),
    );
    assert_eq!(report.total_findings, 4);
    assert_eq!(report.findings.len(), 1);
    assert_eq!(report.omitted_findings, 3);
    assert!(report.incomplete);
}
