use super::*;
use serde_json::json;
#[test]
fn sonarr_reports_series_coverage_without_inventing_missing_files() {
    let mut doctor = SonarrDiagnostics::new();
    doctor.set_series_total(3);
    doctor.scanned_series();
    doctor.inspect(
        &json!({"id":1,"seriesId":10,"size":120,
        "mediaInfo":{"videoCodec":"AV1"},"quality":{"quality":{"name":"DVD"}}}),
        10,
    );
    doctor.scanned_series(); // A successfully scanned empty series still counts.
    doctor.skip_series(); // The third series was unavailable.
    let result = doctor.finish();
    let payload = serde_json::to_value(&result).unwrap();
    assert_eq!(payload["scanned"], 1);
    assert_eq!(payload["seriesScanned"], 2);
    assert_eq!(payload["seriesTotal"], 3);
    assert_eq!(payload["incomplete"], true);
    assert_eq!(payload["totalFindings"], 0);
}

#[test]
fn complete_sonarr_coverage_reports_no_false_partial() {
    let mut doctor = SonarrDiagnostics::new();
    doctor.set_series_total(1);
    doctor.scanned_series();
    let payload = serde_json::to_value(doctor.finish()).unwrap();
    assert_eq!(payload["seriesScanned"], 1);
    assert_eq!(payload["seriesTotal"], 1);
    assert_eq!(payload["incomplete"], false);
}

#[test]
fn named_legacy_qualities_are_not_missing_resolution_diagnostics() {
    let report = inspect_radarr(&[
        json!({"id":1,"hasFile":true,"size":100,"videoCodec":"AV1","quality":"DVD"}),
        json!({"id":2,"hasFile":true,"size":100,"videoCodec":"AV1","quality":"SDTV"}),
        json!({"id":3,"hasFile":true,"size":100,"videoCodec":"AV1","quality":"Bluray-576p"}),
        json!({"id":4,"hasFile":true,"size":100,"videoCodec":"AV1","quality":"WEB-1080p"}),
    ]);
    assert_eq!(report.total_findings, 0);
}

#[test]
fn missing_quality_is_still_reported_without_guessing_pixels() {
    let report = inspect_radarr(&[
        json!({"id":1,"hasFile":true,"size":100,"videoCodec":"AV1"}),
        json!({"id":2,"hasFile":true,"size":100,"videoCodec":"AV1","quality":"unknown"}),
        json!({"id":3,"hasFile":true,"size":100,"videoCodec":"AV1","quality":"  "}),
    ]);
    assert_eq!(report.by_kind[&FindingKind::UnknownResolution], 3);
    let mut sonarr = SonarrDiagnostics::new();
    sonarr.inspect(&json!({"id":7,"seriesId":5,"size":100,"mediaInfo":{"videoCodec":"AV1"},"quality":{"quality":{"name":"DVD"}}}),5);
    sonarr.inspect(&json!({"id":8,"seriesId":5,"size":100,"mediaInfo":{"videoCodec":"AV1"},"quality":{"quality":{"name":"Unknown"}}}),5);
    let result = sonarr.finish();
    assert_eq!(result.report.by_kind[&FindingKind::UnknownResolution], 1);
}

#[test]
fn missing_unmonitored_and_unknown_file_state_are_not_missing_findings() {
    let report = inspect_radarr(&[
        json!({"id":1,"hasFile":false,"monitored":false}),
        json!({"id":2,"monitored":true}),
        json!({"id":3,"hasFile":false,"monitored":true}),
    ]);
    assert_eq!(report.total_findings, 1);
    assert_eq!(report.findings[0].kind, FindingKind::MonitoredMissing);
}

#[test]
fn zero_and_unknown_size_are_distinct() {
    let report = inspect_radarr(&[
        json!({"id":1,"hasFile":true,"size":0,"videoCodec":"AV1","quality":"1080p"}),
        json!({"id":2,"hasFile":true,"videoCodec":"AV1","quality":"1080p"}),
    ]);
    assert_eq!(report.total_findings, 2);
    assert_eq!(report.findings[0].kind, FindingKind::ZeroSize);
    assert_eq!(report.findings[1].kind, FindingKind::UnknownSize);
}

#[test]
fn sonarr_reports_foreign_ids_and_unknown_metadata_without_claiming_corruption() {
    let mut doctor = SonarrDiagnostics::new();
    doctor.inspect(&serde_json::json!({"id":1,"seriesId":99,"size":50}), 10);
    doctor.inspect(
        &serde_json::json!({"id":2,"seriesId":10,"size":0,
        "mediaInfo":{"videoCodec":"AV1"},"quality":{"quality":{"name":"1080p"}}}),
        10,
    );
    doctor.inspect(&serde_json::json!({"id":2,"seriesId":10}), 10);
    doctor.skip_series();
    let result = doctor.finish();
    assert_eq!(result.report.scanned, 3);
    assert_eq!(result.report.total_findings, 3);
    assert_eq!(
        result.report.findings[0].kind,
        FindingKind::ForeignSeriesFile
    );
    assert_eq!(result.report.findings[1].kind, FindingKind::ZeroSize);
    assert_eq!(
        result.report.findings[2].kind,
        FindingKind::DuplicateIdentity
    );
    assert!(result.incomplete);
}

#[test]
fn sonarr_diagnostic_result_keeps_full_count_but_bounds_display() {
    let mut doctor = SonarrDiagnostics::new();
    doctor.set_series_total(1);
    doctor.scanned_series();
    for id in 1..=1500 {
        doctor.inspect(
            &json!({"id":id,"seriesId":5,"size":0,
            "mediaInfo":{"videoCodec":"AV1"},
            "quality":{"quality":{"name":"WEB-1080p"}}}),
            5,
        );
    }
    let result = doctor.finish();
    assert_eq!(result.report.scanned, 1500);
    assert_eq!(result.report.total_findings, 1500);
    assert_eq!(result.report.findings.len(), MAX_FINDINGS);
    assert_eq!(result.report.by_kind[&FindingKind::ZeroSize], 1500);
    assert_eq!(result.report.by_severity[&Severity::Warning], 1500);
    assert!(!result.incomplete);
}

#[test]
fn sonarr_paths_do_not_leak_into_diagnostic_titles() {
    let mut report = Report::default();
    report.add(
        &json!({"id": 11, "relativePath": "/private/nas/series/episode.mkv"}),
        FindingKind::ZeroSize,
        Severity::Warning,
    );
    assert_eq!(report.findings[0].title, None);
}

#[test]
fn warnings_displace_earlier_information_when_detail_list_is_full() {
    let mut report = Report::default();
    for id in 1..=MAX_FINDINGS {
        report.add(
            &json!({"id": id}),
            FindingKind::UnknownCodec,
            Severity::Information,
        );
    }
    report.add(
        &json!({"id": 9999}),
        FindingKind::ZeroSize,
        Severity::Warning,
    );
    assert_eq!(report.total_findings, MAX_FINDINGS + 1);
    assert_eq!(report.findings.len(), MAX_FINDINGS);
    assert_eq!(report.findings[0].kind, FindingKind::ZeroSize);
    assert_eq!(report.by_kind[&FindingKind::UnknownCodec], MAX_FINDINGS);
    assert_eq!(report.by_kind[&FindingKind::ZeroSize], 1);
}

#[test]
fn report_is_bounded_and_duplicate_ids_are_flagged() {
    let movies = vec![json!({"id":1,"hasFile":false}); 1000];
    let report = inspect_radarr(&movies);
    assert_eq!(report.total_findings, 999);
    assert_eq!(report.findings.len(), MAX_FINDINGS);
    assert_eq!(
        serde_json::to_value(&report).unwrap()["byKind"]["duplicate_identity"],
        999
    );
    assert_eq!(
        serde_json::to_value(&report).unwrap()["bySeverity"]["warning"],
        999
    );
    assert_eq!(report.by_kind[&FindingKind::DuplicateIdentity], 999);
    assert_eq!(report.by_severity[&Severity::Warning], 999);
    assert_eq!(report.findings[0].kind, FindingKind::DuplicateIdentity);
}

#[test]
fn invalid_and_duplicate_sonarr_ids_invalidate_scan_completeness() {
    let mut doctor = SonarrDiagnostics::new();
    doctor.set_series_total(1);
    doctor.scanned_series();
    doctor.inspect(
        &json!({"id":5,"seriesId":10,"size":100,"mediaInfo":{"videoCodec":"AV1"},"quality":{"quality":{"name":"1080p"}}}),
        10,
    );
    doctor.inspect(&json!({"id":5,"seriesId":10}), 10);
    doctor.inspect(&json!({"id":0,"seriesId":10}), 10);
    let result = doctor.finish();
    assert_eq!(result.report.scanned, 3);
    assert_eq!(result.report.by_kind[&FindingKind::DuplicateIdentity], 1);
    assert_eq!(result.report.by_kind[&FindingKind::InvalidIdentity], 1);
    assert!(result.incomplete);
}

#[test]
fn doctor_checks_declared_dimensions_without_claiming_physical_corruption() {
    let file = json!({"id":7,"hasFile":true,"size":1000,"quality":"Bluray-2160p",
        "resolution":"1280x720","videoCodec":"HEVC","videoBitDepth":10,
        "videoBitrate":5000000,"videoDynamicRangeType":"HDR10",
        "audioCodec":"AC3","audioChannels":6,"audioLanguages":"French / English",
        "subtitles":"French","relativePath":"private/path","extra":"private-token"});
    let report = serde_json::to_value(inspect_radarr(std::slice::from_ref(&file))).unwrap();
    assert_eq!(report["byKind"]["resolution_conflict"], 1);
    let issue = &report["findings"][0];
    assert_eq!(issue["severity"], "information");
    assert_eq!(issue["technical"]["width"], 1280);
    assert_eq!(issue["technical"]["height"], 720);
    assert_eq!(issue["technical"]["profileHeight"], 2160);
    assert_eq!(issue["technical"]["videoCodec"], "h265");
    assert_eq!(issue["technical"]["bitDepth"], 10);
    assert_eq!(issue["technical"]["bitrate"], 5000000);
    assert_eq!(issue["technical"]["dynamicRange"], "HDR10");
    assert_eq!(issue["technical"]["audioCodec"], "AC3");
    assert_eq!(issue["technical"]["audioChannels"], 6);
    assert_eq!(issue["technical"]["audioLanguages"], "French / English");
    assert_eq!(issue["technical"]["subtitles"], "French");
    assert_eq!(report["technicalCoverage"]["inspected"], 1);
    assert_eq!(report["technicalCoverage"]["integrityVerified"], false);
    assert!(!report.to_string().contains("private"));
    let mut doctor = SonarrDiagnostics::new();
    doctor.set_series_total(1);
    doctor.scanned_series();
    doctor.inspect(
        &json!({"id":11,"seriesId":2,"size":1000,"mediaInfo":file,
            "quality":{"quality":{"name":"Bluray-2160p"}}}),
        2,
    );
    let series = serde_json::to_value(doctor.finish()).unwrap();
    assert_eq!(series["findings"][0]["technical"], issue["technical"]);
}

#[test]
fn doctor_preserves_cropped_frames_and_limits_untrusted_metadata() {
    let mut movies = Vec::new();
    for (index, resolution) in ["1920x800", "720x1280", "0x0", "999999x1", "invalid"]
        .iter()
        .enumerate()
    {
        movies.push(json!({"id":index+1,"hasFile":true,"quality":"WEBRip-1080p",
            "resolution":resolution,"size":0,"videoCodec":"AV1","videoBitrate":-1,
            "audioCodec":"private/path","subtitles":{"url":"private"},
            "audioLanguages":"private://example","videoDynamicRange":"private-token"}));
    }
    let report = serde_json::to_value(inspect_radarr(&movies)).unwrap();
    assert_eq!(report["totalFindings"], 5);
    assert_eq!(report["technicalCoverage"]["dimensions"], 2);
    assert_eq!(report["technicalCoverage"]["bitrate"], 0);
    assert!(report["findings"][2]["technical"]["width"].is_null());
    assert!(!report.to_string().contains("private"));
}
