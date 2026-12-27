use super::favicon_validation::assert_high_resolution_ico;
use super::*;
#[tokio::test]
async fn optimized_vision_logo_and_favicon_are_valid_distinct_formats() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    let logo_response = client.get(format!("{base}/logo.png")).send().await.unwrap();
    assert_eq!(logo_response.status(), StatusCode::OK);
    assert_eq!(logo_response.headers()["content-type"], "image/png");
    let logo_bytes = logo_response.bytes().await.unwrap();
    assert!(logo_bytes.len() > 8, "Bundled logo should contain PNG data");
    assert!(logo_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    let favicon_response = client
        .get(format!("{base}/favicon.ico"))
        .send()
        .await
        .unwrap();
    assert_eq!(favicon_response.status(), StatusCode::OK);
    assert_eq!(favicon_response.headers()["content-type"], "image/x-icon");
    let favicon_bytes = favicon_response.bytes().await.unwrap();
    assert_high_resolution_ico(&favicon_bytes);
    task.abort();
}
#[tokio::test]
async fn security_headers_cover_public_assets_and_protected_api_responses() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    for path in [
        "/",
        "/dashboard.css",
        "/web/api.js",
        "/api/downloads/rdt",
        "/api/downloads/queues",
        "/api/downloads/center",
        "/api/dashboard/activity",
        "/api/intelligence/summary",
        "/api/monitoring/analytics",
    ] {
        let response = client.get(format!("{base}{path}")).send().await.unwrap();
        assert_eq!(
            response.headers().get("content-security-policy").unwrap(),
            "default-src 'self'; img-src 'self' https://image.tmdb.org https://artworks.thetvdb.com https://assets.fanart.tv https://cdn-images.dzcdn.net; object-src 'none'; frame-ancestors 'none'; base-uri 'none'"
        );
        assert_eq!(
            response.headers().get("x-content-type-options").unwrap(),
            "nosniff"
        );
        assert_eq!(
            response.headers().get("referrer-policy").unwrap(),
            "no-referrer"
        );
        if path.starts_with("/api/") {
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        } else {
            assert_eq!(response.status(), StatusCode::OK);
        }
    }
    task.abort();
}
#[tokio::test]
async fn dashboard_assets_are_served_with_expected_content_types() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    for (path, mime, marker) in [
        ("/", "text/html; charset=utf-8", "src=\"/dashboard.js\""),
        (
            "/web/api.js",
            "text/javascript; charset=utf-8",
            "export function apiFetch",
        ),
        (
            "/web/js/agents.js",
            "text/javascript; charset=utf-8",
            "export function mountAgents",
        ),
        (
            "/web/js/home-assistant.js",
            "text/javascript; charset=utf-8",
            "export function mountHomeAssistant",
        ),
        (
            "/web/js/lidarr.js",
            "text/javascript; charset=utf-8",
            "export function createLidarr",
        ),
        (
            "/web/js/intelligence.js",
            "text/javascript; charset=utf-8",
            "export function createIntelligence",
        ),
        (
            "/web/js/media-doctor.js",
            "text/javascript; charset=utf-8",
            "function createDoctor",
        ),
        (
            "/web/js/sonarr-analysis.js",
            "text/javascript; charset=utf-8",
            "function sonarrInventory",
        ),
        (
            "/web/js/integration-settings.js",
            "text/javascript; charset=utf-8",
            "function createIntegrationSettings",
        ),
        (
            "/web/js/integration-probe.js",
            "text/javascript; charset=utf-8",
            "function createIntegrationProbe",
        ),
        (
            "/web/js/release-identity.js",
            "text/javascript; charset=utf-8",
            "validGrabIdentity",
        ),
        (
            "/web/js/radarr-objectives.js",
            "text/javascript; charset=utf-8",
            "function createRadarrObjectives",
        ),
        (
            "/web/js/sonarr-objectives.js",
            "text/javascript; charset=utf-8",
            "function createSonarrObjectives",
        ),
        (
            "/web/js/release-panel.js",
            "text/javascript; charset=utf-8",
            "function openReleasePanel",
        ),
        (
            "/web/js/sonarr-search.js",
            "text/javascript; charset=utf-8",
            "function createSonarrSearch",
        ),
        (
            "/web/js/season-search.js",
            "text/javascript; charset=utf-8",
            "function createSeasonSearch",
        ),
        (
            "/web/js/sonarr-library.js",
            "text/javascript; charset=utf-8",
            "function createSonarrLibrary",
        ),
        (
            "/web/js/account.js",
            "text/javascript; charset=utf-8",
            "function createAccount",
        ),
        (
            "/web/js/radarr-details.js",
            "text/javascript; charset=utf-8",
            "function createRadarrDetails",
        ),
        (
            "/web/js/radarr-library.js",
            "text/javascript; charset=utf-8",
            "function createRadarrLibrary",
        ),
        (
            "/web/js/plex.js",
            "text/javascript; charset=utf-8",
            "function createPlex",
        ),
        (
            "/web/js/rdt.js",
            "text/javascript; charset=utf-8",
            "export function createRdt",
        ),
        (
            "/web/js/downloads.js",
            "text/javascript; charset=utf-8",
            "export function createDownloads",
        ),
        (
            "/web/js/gotify.js",
            "text/javascript; charset=utf-8",
            "createGotify",
        ),
        (
            "/web/js/tdarr.js",
            "text/javascript; charset=utf-8",
            "function createTdarr",
        ),
        (
            "/web/js/quven.js",
            "text/javascript; charset=utf-8",
            "function createQuven",
        ),
        (
            "/web/js/dom.js",
            "text/javascript; charset=utf-8",
            "function historyRow",
        ),
        (
            "/web/js/quality.js",
            "text/javascript; charset=utf-8",
            "function qualityAssessment",
        ),
        (
            "/web/js/dashboard.js",
            "text/javascript; charset=utf-8",
            "export function createDashboard",
        ),
        (
            "/web/js/tab-refresh.js",
            "text/javascript; charset=utf-8",
            "function createTabRefresh",
        ),
        ("/cosmic-dark.css", "text/css; charset=utf-8", "Cosmic Dark"),
        (
            "/web/js/integration-dialogs.js",
            "text/javascript; charset=utf-8",
            "mountIntegrationDialogs",
        ),
        (
            "/web/js/service-artwork.js",
            "text/javascript; charset=utf-8",
            "mountServiceArtwork",
        ),
        ("/dashboard.css", "text/css; charset=utf-8", ":root"),
        (
            "/dashboard.js",
            "text/javascript; charset=utf-8",
            "createDashboard",
        ),
    ] {
        let response = client.get(format!("{base}{path}")).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(response.headers()[header::CONTENT_TYPE], mime, "{path}");
        assert!(response.text().await.unwrap().contains(marker), "{path}");
    }
    task.abort();
}
#[tokio::test]
async fn protected_get_routes_reject_anonymous_requests() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    for path in [
        "/api/plex/children/1/1",
        "/api/plex/matches/1/1",
        "/api/plex/statistics",
        "/api/plex/history/1",
        "/api/plex/poster/1",
        "/api/plex/libraries/1/1",
        "/api/monitoring/samples",
        "/api/monitoring/history/plex",
        "/api/monitoring/history/quven",
        "/api/plex/recently-added",
        "/api/plex/sessions",
        "/api/plex/overview",
        "/api/settings/gateway/personal-schedule",
        "/api/settings/gateway/personal-timeline",
        "/api/portainer/2/topology",
        "/api/plex/global-index",
        "/api/settings/plex",
        "/api/settings/rdt",
        "/api/downloads/rdt",
        "/api/settings/gotify",
        "/api/settings/tdarr",
        "/api/tdarr/server",
        "/api/tdarr/nodes",
        "/api/tdarr/statistics",
        "/api/tdarr/readiness",
        "/api/tdarr/resources",
        "/api/tdarr/diagnostics",
        "/api/settings/quven",
        "/api/quven/server",
        "/api/quven/libraries",
        "/api/quven/statistics",
        "/api/quven/sessions",
        "/api/quven/history/0",
        "/api/sonarr/objectives",
        "/api/settings/special-hotfolder",
        "/api/settings/special-hotfolder/clients",
        "/api/sonarr/series",
        "/api/sonarr/series/1/episodes",
        "/api/sonarr/series/1/seasons/1/releases",
        "/api/sonarr/series/1/episodes/1/releases",
        "/api/prowlarr/series/1/seasons/1/releases",
        "/api/prowlarr/series/1/episodes/1/releases",
        "/api/prowlarr/series/1/specials/1/releases",
        "/api/radarr/movies",
        "/api/radarr/movies/1/releases",
        "/api/dashboard/activity",
        "/api/settings/radarr/library-objectives",
        "/api/settings/radarr/movie-objectives",
        "/api/dashboard/integrations",
        "/api/settings/radarr/quality-objectives",
        "/api/settings/radarr",
        "/api/settings/sonarr",
        "/api/settings/prowlarr",
    ] {
        let response = client.get(format!("{base}{path}")).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{path}");
    }
    task.abort();
}
#[tokio::test]
async fn removed_tdarr_history_route_is_not_exposed() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    let url = format!("{base}/api/tdarr/history");
    let anonymous = client.get(&url).send().await.unwrap();
    assert_eq!(anonymous.status(), StatusCode::NOT_FOUND);
    let authenticated = client
        .get(&url)
        .header(header::COOKIE, cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(authenticated.status(), StatusCode::NOT_FOUND);
    task.abort();
}
#[tokio::test]
async fn tampered_session_is_rejected_by_router() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let (base, task) = test_server(build_router(state)).await;
    let response = reqwest::Client::new()
        .get(format!("{base}/api/dashboard/integrations"))
        .header(header::COOKIE, format!("{cookie}x"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    task.abort();
}
#[tokio::test]
async fn mock_service_is_reachable_only_with_test_policy() {
    let (base, task) = test_server(Router::new().route("/", get(|| async { "mock" }))).await;
    assert!(safe_client(&base).await.is_err());
    let client = safe_client_with_policy(&base, NetworkPolicy::LoopbackTest)
        .await
        .unwrap();
    let response = client.get(&base).send().await.unwrap();
    assert_eq!(response.text().await.unwrap(), "mock");
    task.abort();
}
#[tokio::test]
async fn session_cookie_rejects_invalid_version_and_expiry() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let (base, task) = test_server(build_router(state.clone())).await;
    let client = reqwest::Client::new();
    let secret = state.access_token.as_deref().unwrap();
    let valid_exp = now() + 3600;
    let invalid = [
        (2, valid_exp, true),
        (1, now().saturating_sub(10), true),
        (1, now() + 32 * 86400, true),
        (1, valid_exp, false),
    ];
    for (version, expiry, valid_signature) in invalid {
        let payload = format!("{version}.{expiry}");
        let signature = if valid_signature {
            sign(secret, &payload).unwrap()
        } else {
            "not-a-valid-signature".to_owned()
        };
        let response = client
            .get(format!("{base}/api/dashboard/integrations"))
            .header(header::COOKIE, format!("arr_session={payload}.{signature}"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    task.abort();
}
#[tokio::test]
async fn tdarr_settings_writes_require_authentication() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    for path in ["/api/settings/tdarr", "/api/settings/tdarr/test"] {
        let response = client
            .post(format!("{base}{path}"))
            .header(header::ORIGIN, &base)
            .json(&serde_json::json!({"url":"http://tdarr:8265","api_key":"test"}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{path}");
    }
    task.abort();
}
