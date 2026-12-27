use super::*;
use axum::{routing::get, Router};

#[test]
fn rejects_wrong_provider_ids_and_duplicate_candidates() {
    assert!(parse(json!({"source":"radarr","query":"tvdb:42"})).is_none());
    assert!(parse(json!({"source":"radarr","query":"tmdb:0"})).is_none());
    assert!(parse(json!({"source":"sonarr","query":"Title: Subtitle"})).is_some());
    let args = parse(json!({"source":"radarr","query":"Example"})).unwrap();
    let rows = vec![json!({"tmdbId":42,"title":"Example"}); 2];
    assert!(project(&args, &rows, None).is_none());
}

#[test]
fn malformed_catalog_never_proves_absence_and_exact_id_filters_candidates() {
    let args = parse(json!({"source":"radarr","query":"tmdb:42"})).unwrap();
    let local = inventory(Source::Radarr, &[json!({"id":1,"tmdbId":0})]);
    assert!(local.is_none());
    let rows = [
        json!({"tmdbId":42,"title":"Example","path":"/private"}),
        json!({"tmdbId":43,"title":"Other"}),
    ];
    let result = project(&args, &rows, local.as_ref()).unwrap();
    assert_eq!(result["total"], 1);
    assert_eq!(result["matches"][0]["localMembership"], "unknown");
    assert!(!result.to_string().contains("/private"));
}

#[tokio::test]
async fn lookup_reads_three_providers_and_keeps_membership_separate() {
    let app = Router::new()
        .route(
            "/api/v3/movie/lookup",
            get(|| async { Json(json!([{"tmdbId":42,"title":"Example","id":0}])) }),
        )
        .route(
            "/api/v3/movie",
            get(|| async { Json(json!([{"id":7,"tmdbId":42}])) }),
        )
        .route(
            "/api/v3/series/lookup",
            get(|| async {
                Json(json!([{"tvdbId":12,"title":"Series","seasons":[{"seasonNumber":1}]}]))
            }),
        )
        .route("/api/v3/series", get(|| async { Json(json!([])) }))
        .route(
            "/api/v1/artist/lookup",
            get(|| async {
                Json(
                    json!([{"foreignArtistId":"12345678-1234-1234-1234-123456789abc",
                    "artistName":"Artist","path":"/private"}]),
                )
            }),
        )
        .route("/api/v1/artist", get(|| async { StatusCode::BAD_GATEWAY }));
    let (url, task) = crate::router_tests::test_server(app).await;
    let c = crate::router_tests::test_state(&std::env::temp_dir());
    let settings = crate::models::RadarrSettings {
        url,
        api_key: "test-token".into(),
    };
    *c.settings.write().await = Some(settings.clone());
    *c.sonarr.write().await = Some(settings.clone());
    *c.lidarr.write().await = Some(settings);
    for (source, state) in [
        ("radarr", "present"),
        ("sonarr", "absent"),
        ("lidarr", "unknown"),
    ] {
        let args = parse(json!({"source":source,"query":"Example"})).unwrap();
        let result = read(c.clone(), args).await;
        assert_eq!(result["availability"], "confirmed");
        assert_eq!(result["matches"][0]["localMembership"], state);
        assert_eq!(result["executionAllowed"], false);
        assert!(!result.to_string().contains("/private"));
        assert!(!result.to_string().contains("test-token"));
    }
    task.abort();
}
