use super::*;
#[test]
fn rejects_bad_dates_and_overwide_ranges() {
    assert!(parse(json!({"source":"radarr","pages":4,"utcOffsetMinutes":240})).is_some());
    assert!(parse(json!({"source":"radarr","pages":5})).is_none());
    assert!(parse(json!({"source":"sonarr","after":"2026-02-29"})).is_none());
    assert!(parse(json!({"source":"lidarr","after":"2024-02-29"})).is_some());
    assert!(parse(json!({"source":"lidarr","utcOffsetMinutes":900})).is_none());
}
#[test]
fn local_midnight_uses_supplied_timezone_not_server_timezone() {
    assert_eq!(
        local_date(Some("2026-12-11T21:15:00Z"), 240).as_deref(),
        Some("2026-12-12")
    );
    assert_eq!(
        local_date(Some("2026-12-11T21:15:00Z"), 0).as_deref(),
        Some("2026-12-11")
    );
    assert!(local_date(Some("2026-12-11T21:15:00+04:00"), 240).is_none());
}
#[test]
fn filters_and_removes_untrusted_extra_fields() {
    let args = parse(json!({"source":"sonarr","after":"2026-12-12",
        "before":"2026-12-12","utcOffsetMinutes":240}))
    .unwrap();
    let rows: Vec<Event> = serde_json::from_value(json!([
        {"id":2,"date":"2026-12-11T21:30:00Z","eventType":"downloadFolderImported",
            "seriesId":5,"episodeId":6,"sourceTitle":"Episode 6","apiKey":"secret"},
        {"id":3,"date":"2026-12-11T18:00:00Z","eventType":"downloadFolderImported",
            "seriesId":5,"episodeId":7,"sourceTitle":"Episode 7"}]))
    .unwrap();
    let (items, _) = summarize(Source::Sonarr, &rows, &args, false);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["episodeId"], 6);
    assert!(!items[0].to_string().contains("secret"));
}
#[test]
fn explicit_upgrade_is_not_mistaken_for_new_addition() {
    let args = parse(json!({"source":"radarr"})).unwrap();
    let rows: Vec<Event> = serde_json::from_value(json!([
        {"id":1,"date":"2026-12-10T00:00:00Z","eventType":"downloadFolderImported",
            "movieId":8},
        {"id":2,"date":"2026-12-11T00:00:00Z","eventType":"movieFileDeleted",
            "movieId":8,"data":{"reason":"Upgrade"}},
        {"id":3,"date":"2026-12-12T00:00:00Z","eventType":"downloadFolderImported",
            "movieId":8}]))
    .unwrap();
    let (items, _) = summarize(Source::Radarr, &rows, &args, false);
    assert_eq!(items[0]["kind"], "upgrade");
}

#[test]
fn partial_history_never_claims_first_observed_import_is_new() {
    let args = parse(json!({"source":"radarr"})).unwrap();
    let rows: Vec<Event> = serde_json::from_value(json!([
        {"id":25,"date":"2026-12-12T10:00:00Z","eventType":"downloadFolderImported",
            "movieId":42}
    ]))
    .unwrap();
    let (partial, _) = summarize(Source::Radarr, &rows, &args, false);
    let (complete, _) = summarize(Source::Radarr, &rows, &args, true);
    assert_eq!(partial[0]["kind"], "unknown");
    assert_eq!(complete[0]["kind"], "new");
}

#[test]
fn older_upgrade_marker_does_not_contaminate_later_imports() {
    let args = parse(json!({"source":"radarr"})).unwrap();
    let rows: Vec<Event> = serde_json::from_value(json!([
        {"id":1,"eventType":"movieFileDeleted","movieId":42,
            "data":{"reason":"Upgrade"}},
        {"id":2,"eventType":"downloadFolderImported","movieId":42},
        {"id":3,"eventType":"downloadFolderImported","movieId":42}
    ]))
    .unwrap();
    let (items, _) = summarize(Source::Radarr, &rows, &args, false);
    assert_eq!(items[0]["kind"], "unknown");
    assert_eq!(items[1]["kind"], "upgrade");
}

#[test]
fn lidarr_import_deduplicates_an_album_download_but_not_different_downloads() {
    let args = parse(json!({"source":"lidarr"})).unwrap();
    let rows: Vec<Event> = serde_json::from_value(json!([
        {"id":1,"eventType":"downloadImported","artistId":8,
            "albumId":9,"downloadId":"alpha"},
        {"id":2,"eventType":"downloadImported","artistId":8,
            "albumId":9,"downloadId":"alpha"},
        {"id":3,"eventType":"downloadImported","artistId":8,
            "albumId":9,"downloadId":"beta"}
    ]))
    .unwrap();
    let (items, _) = summarize(Source::Lidarr, &rows, &args, false);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["eventId"], 3);
}

#[test]
fn history_projects_catalog_title_without_raw_release_name() {
    let event: Event = serde_json::from_value(json!({
        "id":1,"movieId":42,"movie":{"title":"Catalog title","path":"/private"},
        "sourceTitle":"private-release-name"
    }))
    .unwrap();
    let item = output(Source::Radarr, &event, "unknown", 0);
    assert_eq!(item["title"], "Catalog title");
    assert!(!item.to_string().contains("private"));
}

#[test]
fn targeted_imports_require_the_correct_parent_and_episode() {
    assert!(parse(json!({"source":"radarr","movieId":0})).is_none());
    assert!(parse(json!({"source":"lidarr","movieId":7})).is_none());
    assert!(parse(json!({"source":"sonarr","episodeId":8})).is_none());
    let args = parse(json!({"source":"sonarr","seriesId":7,"episodeId":8})).unwrap();
    let rows: Vec<Event> = serde_json::from_value(json!([
        {"id":3,"seriesId":6,"episodeId":8,"eventType":"downloadFolderImported"},
        {"id":2,"seriesId":7,"episodeId":9,"eventType":"downloadFolderImported"},
        {"id":1,"seriesId":7,"episodeId":8,"eventType":"downloadFolderImported"}
    ]))
    .unwrap();
    let (items, count) = summarize(Source::Sonarr, &rows, &args, false);
    assert_eq!(count, 1);
    assert_eq!(items[0]["eventId"], 1);
}

#[test]
fn transfer_filter_requires_an_exact_media_target_and_opaque_key() {
    let mut args = json!({"source":"radarr","transferRef":"a".repeat(64)});
    assert!(parse(args.clone()).is_none());
    args["movieId"] = json!(7);
    assert!(parse(args.clone()).is_some());
    args["transferRef"] = json!("invalid");
    assert!(parse(args).is_none());
}
