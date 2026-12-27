use super::*;

#[tokio::test]
async fn bundled_service_artwork_is_served_as_png() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    for name in [
        "radarr",
        "sonarr",
        "prowlarr",
        "plex",
        "quven",
        "tdarr",
        "rdtclient",
        "seerr",
        "gotify",
    ] {
        let response = client
            .get(format!("{base}/service-logos/{name}.png"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{name}");
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "public, max-age=86400"
        );
        assert!(
            response
                .bytes()
                .await
                .unwrap()
                .starts_with(b"\x89PNG\r\n\x1a\n"),
            "{name}"
        );
    }
    task.abort();
}

#[tokio::test]
async fn bundled_history_artwork_modules_are_served_as_javascript() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    for name in ["app-music-artwork", "plex-history-artwork"] {
        let response = client
            .get(format!("{base}/web/js/{name}.js"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{name}");
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/javascript; charset=utf-8"
        );
        assert!(!response.bytes().await.unwrap().is_empty(), "{name}");
    }
    task.abort();
}

#[tokio::test]
async fn bundled_nas_artwork_is_served_as_png() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    for name in ["synology", "truenas", "unraid"] {
        let response = client
            .get(format!("{base}/service-logos/{name}.png"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{name}");
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "public, max-age=86400"
        );
        let bytes = response.bytes().await.unwrap();
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "{name}");
    }
    task.abort();
}
