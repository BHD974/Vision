use super::*;
use axum::{routing::get, Router};

#[test]
fn track_evidence_preserves_unknown_and_conflicting_metadata() {
    let args = parse(json!({"artistId":2,"albumId":3,"files":"absent"})).unwrap();
    let artist = json!({"id":2,"monitored":true});
    let album = json!({"id":3,"artistId":2,"monitored":false});
    let rows = [
        json!({"id":1,"albumId":3,"trackFileId":0}),
        json!({"id":2,"albumId":3,"trackFileId":7}),
        json!({"id":3,"albumId":3}),
        json!({"id":4,"albumId":3,"hasFile":false,"trackFileId":9}),
        json!({"id":5,"albumId":4,"title":"private"}),
    ];
    let result = project(&args, &artist, &album, &rows).unwrap();
    assert_eq!(result["availability"], "partial");
    assert_eq!(result["trackEvidence"]["present"], 1);
    assert_eq!(result["trackEvidence"]["absent"], 1);
    assert_eq!(result["trackEvidence"]["unknown"], 2);
    assert_eq!(result["trackEvidence"]["conflicting"], 1);
    assert_eq!(result["matchingTracks"], 1);
    assert_eq!(result["matches"][0]["id"], 1);
    assert_eq!(result["albumCompletionEstablished"], false);
    assert!(!result.to_string().contains("private"));
    assert!(project(&args, &artist, &json!({"id":3,"artistId":4}), &rows).is_none());
    assert!(parse(json!({"artistId":2,"albumId":3,"coverage":"noFiles"})).is_none());
}

#[test]
fn album_summary_counts_statistics_without_claiming_individual_tracks() {
    let rows = [
        json!({"monitored":true,"statistics":{"trackFileCount":0}}),
        json!({"monitored":false,"statistics":{"trackFileCount":1,"totalTrackCount":2}}),
        json!({"statistics":{"trackFileCount":2,"totalTrackCount":2}}),
        json!({}),
    ];
    let summary = album_summary(rows.iter());
    for name in [
        "noFilesReported",
        "belowReportedTrackTotal",
        "equalReportedCounts",
        "unknown",
    ] {
        assert_eq!(summary["assessments"][name], 1);
    }
    assert_eq!(summary["albumMonitoring"]["unknown"], 2);
    assert_eq!(
        album_diagnosis(&rows[0])["individualMissingTracksEstablished"],
        false
    );
}

#[tokio::test]
async fn album_tracks_read_exact_owner_and_paginate() {
    let app = Router::new()
        .route("/api/v1/artist/2", get(|| async { Json(json!({"id":2})) }))
        .route(
            "/api/v1/album/3",
            get(|| async { Json(json!({"id":3,"artistId":2})) }),
        )
        .route(
            "/api/v1/track",
            get(
                |axum::extract::RawQuery(query): axum::extract::RawQuery| async move {
                    assert_eq!(query.as_deref(), Some("albumId=3"));
                    let rows: Vec<_> = (1..=26)
                        .rev()
                        .map(|id| json!({"id":id,"albumId":3,"trackFileId":0,"path":"/private"}))
                        .collect();
                    Json(rows)
                },
            ),
        );
    let (url, task) = crate::router_tests::test_server(app).await;
    let c = crate::router_tests::test_state(&std::env::temp_dir());
    *c.lidarr.write().await = Some(crate::models::RadarrSettings {
        url,
        api_key: "test-token".into(),
    });
    let result = super::super::read(c, json!({"artistId":2,"albumId":3,"offset":25}))
        .await
        .unwrap();
    assert_eq!(result["availability"], "confirmed");
    assert_eq!(result["trackEvidence"]["absent"], 26);
    assert_eq!(result["matches"][0]["id"], 26);
    assert!(result["nextOffset"].is_null());
    assert!(!result.to_string().contains("/private"));
    task.abort();
}

#[test]
fn duplicate_track_ids_never_establish_presence_or_absence() {
    let args = parse(json!({"artistId":2,"albumId":3})).unwrap();
    let artist = json!({"id":2});
    let album = json!({"id":3,"artistId":2});
    let rows = [
        json!({"id":1,"albumId":3,"trackFileId":0}),
        json!({"id":1,"albumId":3,"trackFileId":7}),
        json!({"id":2,"albumId":3,"hasFile":false,"trackFileId":9}),
    ];
    let result = project(&args, &artist, &album, &rows).unwrap();
    assert_eq!(result["matchingTracks"], 1);
    assert_eq!(result["trackEvidence"]["duplicateTrackIds"], 1);
    assert_eq!(result["trackEvidence"]["present"], 0);
    assert_eq!(result["trackEvidence"]["absent"], 0);
    assert_eq!(result["availability"], "partial");
}
