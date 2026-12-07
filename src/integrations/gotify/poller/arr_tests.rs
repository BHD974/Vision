use super::*;
use serde_json::json;

#[test]
fn only_known_successful_arr_imports_are_accepted() {
    let valid: HistoryEvent = serde_json::from_value(json!({
        "id": 8, "date": "2026-12-02T15:00:00Z",
        "movieId": 2, "eventType": "movieFolderImported"
    }))
    .unwrap();
    assert_eq!(
        import_identity(Source::Radarr, &valid),
        Some("radarr:8".to_owned())
    );
    assert!(import_identity(Source::Sonarr, &valid).is_none());
    assert!(import_identity(Source::Lidarr, &valid).is_none());
    let grab: HistoryEvent = serde_json::from_value(json!({
        "id": 9, "date": "2026-12-02T15:00:00Z",
        "movieId": 2, "eventType": "grabbed"
    }))
    .unwrap();
    assert!(import_identity(Source::Radarr, &grab).is_none());
}

#[test]
fn classification_uses_real_history_evidence_and_respects_upgrade_preference() {
    use arr_classify::{classify, ImportKind};
    for (source, entity) in [(Source::Radarr, "movieId"), (Source::Sonarr, "episodeId")] {
        let mut current = json!({
            "id": 53, "eventType":"downloadFolderImported",
            "data":{"fileId":"123"}
        });
        current[entity] = json!(2);
        let current: HistoryEvent = serde_json::from_value(current).unwrap();
        assert_eq!(classify(source, &current, &[], false), None);
        assert_eq!(classify(source, &current, &[], true), None);
        assert_eq!(
            classify(source, &current, std::slice::from_ref(&current), false),
            Some(ImportKind::New)
        );
        let mut previous = json!({
            "id": 40, "eventType":"downloadFolderImported",
            "data":{"fileId":"80"}
        });
        previous[entity] = json!(2);
        let previous: HistoryEvent = serde_json::from_value(previous).unwrap();
        assert_eq!(classify(source, &current, &[previous], false), None);
        let mut deleted = json!({
            "id": 50, "eventType": if matches!(source, Source::Radarr) {
                "movieFileDeleted"
            } else {
                "episodeFileDeleted"
            },
            "data":{"reason":"Upgrade"}
        });
        deleted[entity] = json!(2);
        let deleted: HistoryEvent = serde_json::from_value(deleted).unwrap();
        assert_eq!(
            classify(source, &current, std::slice::from_ref(&deleted), false),
            None
        );
        assert_eq!(
            classify(source, &current, std::slice::from_ref(&deleted), true),
            Some(ImportKind::Upgrade)
        );
        assert_eq!(classify(Source::Lidarr, &current, &[], true), None);
    }
}

#[test]
fn anime_and_standard_kinds_follow_sonarr_series_type_only() {
    use arr_classify::{ImportKind, SeriesType};
    assert_eq!(
        ImportKind::Upgrade.sonarr_kind(SeriesType::Anime),
        "anime_episode_upgrade"
    );
    assert_eq!(
        ImportKind::Upgrade.sonarr_kind(SeriesType::Standard),
        "episode_upgrade"
    );
    assert_eq!(
        arr_classify::message_title("anime_episode"),
        "Vision · Nouvel épisode anime"
    );
}

#[test]
fn no_classification_without_proof_of_new_or_replaced_media() {
    use arr_classify::classify;
    let event: HistoryEvent = serde_json::from_value(json!({
        "id":54, "movieId":2, "seriesId":3, "episodeId":4,
        "eventType":"downloadFolderImported", "data":{"fileId":"123","size":"1024"}
    }))
    .unwrap();
    assert!(import_identity(Source::Radarr, &event).is_some());
    assert!(import_identity(Source::Sonarr, &event).is_some());
    for source in [Source::Radarr, Source::Sonarr] {
        assert_eq!(classify(source, &event, &[], false), None);
        assert_eq!(classify(source, &event, &[], true), None);
    }
}

#[test]
fn truncated_or_ambiguous_entity_history_does_not_claim_a_new_import() {
    use arr_classify::classify;
    let current: HistoryEvent = serde_json::from_value(json!({
        "id": 103, "movieId": 2, "eventType": "downloadFolderImported",
        "data": {"fileId": 99}
    }))
    .unwrap();
    let earlier: HistoryEvent = serde_json::from_value(json!({
        "id": 101, "movieId": 2, "eventType": "grabbed"
    }))
    .unwrap();
    assert_eq!(classify(Source::Radarr, &current, &[], false), None);
    assert_eq!(classify(Source::Radarr, &current, &[earlier], false), None);
}

#[test]
fn grab_before_successful_import_does_not_suppress_notification() {
    use arr_classify::{classify, ImportKind};
    let rows: Vec<HistoryEvent> = serde_json::from_value(json!([
        {"id": 101, "movieId": 2, "eventType": "grabbed"},
        {"id": 103, "movieId": 2, "eventType": "downloadFolderImported",
         "data": {"fileId": 99}}
    ]))
    .unwrap();
    assert_eq!(
        classify(Source::Radarr, &rows[1], &rows, false),
        Some(ImportKind::New)
    );
}

#[test]
fn lidarr_requires_completed_download_and_correlated_track_import() {
    use arr_classify::{classify, ImportKind};
    let rows: Vec<HistoryEvent> = serde_json::from_value(json!([
        {"id": 1, "artistId": 2, "albumId": 3, "downloadId": "abc",
         "eventType": "grabbed"},
        {"id": 2, "artistId": 2, "albumId": 3, "trackId": 4,
         "downloadId": "abc", "eventType": "trackFileImported",
         "data": {"FileId": "12"}},
        {"id": 3, "artistId": 2, "albumId": 3, "downloadId": "abc",
         "eventType": "downloadImported"},
        {"id": 4, "artistId": 2, "albumId": 3, "downloadId": "abc",
         "eventType": "downloadImported"}
    ]))
    .unwrap();
    assert!(import_identity(Source::Lidarr, &rows[0]).is_none());
    assert!(import_identity(Source::Lidarr, &rows[1]).is_none());
    assert_eq!(
        import_identity(Source::Lidarr, &rows[2]).as_deref(),
        Some("lidarr:3:abc")
    );
    assert_eq!(
        import_identity(Source::Lidarr, &rows[2]),
        import_identity(Source::Lidarr, &rows[3])
    );
    assert_eq!(classify(Source::Lidarr, &rows[2], &[], false), None);
    assert_eq!(
        classify(Source::Lidarr, &rows[2], &rows, false),
        Some(ImportKind::New)
    );
}

#[test]
fn lidarr_upgrade_requires_matching_track_deletion_and_opt_in() {
    use arr_classify::{classify, ImportKind};
    let rows: Vec<HistoryEvent> = serde_json::from_value(json!([
        {"id": 1, "artistId": 2, "albumId": 3, "trackId": 4,
         "eventType": "trackFileDeleted", "data": {"Reason": "Upgrade"}},
        {"id": 2, "artistId": 2, "albumId": 3, "trackId": 4,
         "downloadId": "abc", "eventType": "trackFileImported",
         "data": {"FileId": "12"}},
        {"id": 3, "artistId": 2, "albumId": 3, "downloadId": "abc",
         "eventType": "downloadImported"}
    ]))
    .unwrap();
    assert_eq!(classify(Source::Lidarr, &rows[2], &rows, false), None);
    assert_eq!(
        classify(Source::Lidarr, &rows[2], &rows, true),
        Some(ImportKind::Upgrade)
    );
}
