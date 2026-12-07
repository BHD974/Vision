use super::*;

#[test]
fn series_sizes_are_independent_of_radarr_and_duplicate_ids() {
    let catalog = serde_json::json!({"series":[
        {"id":1,"seasons":[{"seasonNumber":1,"statistics":{"sizeOnDisk":LARGE_SERIES_BYTES}}]},
        {"id":2,"seasons":[{"seasonNumber":1,"statistics":{"sizeOnDisk":LARGE_SERIES_BYTES}}]},
        {"id":2,"seasons":[{"seasonNumber":1,"statistics":{"sizeOnDisk":LARGE_SERIES_BYTES}}]},
        {"id":3,"seasons":[{"seasonNumber":1,"statistics":{}}]}
    ]});
    let report = extend_series_report(
        summarize_catalogs(Availability::Unavailable, Availability::Confirmed, None),
        Some(&catalog),
    );
    assert_eq!(report.findings.len(), 1);
    assert_eq!(report.findings[0].evidence[0].native_id, Some(1));
    assert_eq!(report.findings[0].confidence, Confidence::Limited);
    assert!(report.incomplete);
}

#[test]
fn tdarr_free_coverage_does_not_invent_missing_metrics() {
    assert_eq!(tdarr_coverage(false, None), Availability::Unknown);
    assert_eq!(tdarr_coverage(true, None), Availability::Unavailable);
    let partial = serde_json::json!([{"status":"pro_required","value":null}]);
    assert_eq!(tdarr_coverage(true, Some(&partial)), Availability::Partial);
    let complete = serde_json::Value::Array(vec![serde_json::json!({"status":"ok","value":0}); 5]);
    assert_eq!(
        tdarr_coverage(true, Some(&complete)),
        Availability::Confirmed
    );
}
