use super::*;

pub(super) fn post_body() -> Value {
    json!({
        "url": "http://127.0.0.1:1",
        "api_key": "test",
        "scope": "global",
        "groups": [],
        "root": "/test",
        "inherit": false,
        "enabled": false,
        "downloadClientId": 0,
        "guid": "test",
        "indexer_id": 1,
        "confirm": false,
        "title": "test",
        "size": 1,
        "current_password": "test",
        "new_password": "test-password-long",
        "days": 90
    })
}

#[tokio::test]
async fn protected_posts_reject_missing_origin_and_anonymous_requests() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    for path in [
        "/api/plex/retention",
        "/api/settings/gateway/personal-schedule",
        "/api/plex/global-index",
        "/api/settings/plex",
        "/api/settings/plex/test",
        "/api/sonarr/objectives",
        "/api/account/logout",
        "/api/account/password",
        "/api/settings/special-hotfolder",
        "/api/settings/special-hotfolder/test",
        "/api/sonarr/series/1/episodes/1/grab",
        "/api/prowlarr/series/1/specials/1/verify",
        "/api/prowlarr/series/1/specials/1/grab",
        "/api/radarr/movies/1/grab",
        "/api/settings/radarr/library-objectives",
        "/api/settings/radarr/movie-objectives/1",
        "/api/settings/radarr/quality-objectives",
        "/api/settings/radarr",
        "/api/settings/gotify",
        "/api/settings/gotify/test",
        "/api/gotify/test-message",
        "/api/gotify/plex-scan",
        "/api/gotify/preferences",
        "/api/settings/radarr/test",
        "/api/settings/prowlarr/test",
        "/api/settings/sonarr/test",
        "/api/settings/sonarr",
        "/api/settings/prowlarr",
    ] {
        let response = client
            .post(format!("{base}{path}"))
            .header(header::COOKIE, cookie)
            .json(&post_body())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{path}");
        let response = client
            .post(format!("{base}{path}"))
            .header(header::ORIGIN, &base)
            .json(&post_body())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{path}");
    }
    let anonymous = client
        .get(format!("{base}/api/gotify/deliveries"))
        .send()
        .await
        .unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let authenticated = client
        .get(format!("{base}/api/gotify/deliveries"))
        .header(header::COOKIE, cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(authenticated.status(), StatusCode::OK);
    task.abort();
}

#[tokio::test]
async fn radarr_settings_reject_missing_origin() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let (base, task) = test_server(build_router(state)).await;
    let response = reqwest::Client::new()
        .post(format!("{base}/api/settings/radarr"))
        .header(header::COOKIE, cookie)
        .json(&json!({"url": "invalid", "api_key": "test"}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    task.abort();
}

#[tokio::test]
async fn concurrent_movie_objectives_preserve_all_updates() {
    let dir = std::env::temp_dir().join(format!(
        "arrmanager-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    tokio::fs::create_dir(&dir).await.unwrap();
    let state = test_state(&dir);
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let cookie = cookie.split(';').next().unwrap().to_owned();
    let (base, task) = test_server(build_router(state.clone())).await;
    let mut writes = tokio::task::JoinSet::new();
    for id in 1..=20 {
        let base = base.clone();
        let cookie = cookie.clone();
        writes.spawn(async move {
            reqwest::Client::new()
                .post(format!("{base}/api/settings/radarr/movie-objectives/{id}"))
                .header(header::ORIGIN, &base)
                .header(header::COOKIE, cookie)
                .json(&json!({"inherit": false, "groups": [["AV1"]]}))
                .send()
                .await
                .unwrap()
                .status()
        });
    }
    while let Some(result) = writes.join_next().await {
        assert_eq!(result.unwrap(), StatusCode::OK);
    }
    let movies = read_movie_objectives(&state).await.unwrap();
    assert_eq!(movies.len(), 20);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn security_guards_run_before_json_extraction() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    for path in [
        "/api/settings/radarr",
        "/api/account/login",
        "/api/account/register",
        "/api/account/reset",
    ] {
        let response = client.post(format!("{base}{path}")).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{path}");
    }
    let response = client
        .post(format!("{base}/api/settings/radarr"))
        .header(header::ORIGIN, &base)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    task.abort();
}

#[tokio::test]
async fn concurrent_sonarr_settings_writes_keep_disk_and_memory_consistent() {
    let dir = std::env::temp_dir().join(format!(
        "arrmanager-settings-concurrency-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    tokio::fs::create_dir(&dir).await.unwrap();
    let (upstream, upstream_task) = test_server(Router::new().route(
        "/api/v3/system/status",
        get(|| async { Json(json!({"version":"4.0"})) }),
    ))
    .await;
    let state = test_state(&dir);
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let cookie = cookie.split(';').next().unwrap().to_owned();
    let (base, task) = test_server(build_router(state.clone())).await;
    let mut writes = tokio::task::JoinSet::new();
    for index in 0..20 {
        let base = base.clone();
        let upstream = upstream.clone();
        let cookie = cookie.clone();
        writes.spawn(async move {
            reqwest::Client::new()
                .post(format!("{base}/api/settings/sonarr"))
                .header(header::ORIGIN, &base)
                .header(header::COOKIE, cookie)
                .json(&json!({"url":upstream,"api_key":format!("mock-key-{index}")}))
                .send()
                .await
                .unwrap()
                .status()
        });
    }
    while let Some(result) = writes.join_next().await {
        assert_eq!(result.unwrap(), StatusCode::OK);
    }
    let stored = state.sonarr.read().await.clone().unwrap();
    let bytes = tokio::fs::read(&state.sonarr_file).await.unwrap();
    let token = state.access_token.as_deref().unwrap();
    let disk = decrypt(&bytes, token).unwrap();
    assert_eq!(disk.url, stored.url);
    assert_eq!(disk.api_key, stored.api_key);
    task.abort();
    upstream_task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn plex_retention_save_ignores_orphaned_temp_file() {
    let dir = std::env::temp_dir().join(format!(
        "arrmanager-plex-retention-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    tokio::fs::create_dir(&dir).await.unwrap();
    let state = test_state(&dir);
    let path = state.plex_file.with_file_name("plex-retention.txt");
    let orphan = path.with_extension("tmp");
    tokio::fs::write(&orphan, b"legacy-orphan").await.unwrap();
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let (base, task) = test_server(build_router(state)).await;
    let response = reqwest::Client::new()
        .post(format!("{base}/api/plex/retention"))
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, cookie)
        .json(&json!({"days":45}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(tokio::fs::read(&path).await.unwrap(), b"45");
    assert_eq!(tokio::fs::read(&orphan).await.unwrap(), b"legacy-orphan");
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

// Synthetic Argon2id v19 PHC fixture using the 0.5.3 default cost parameters.
const LEGACY_PASSWORD_HASH: &str = concat!(
    "$argon2id$v=19$m=19456,t=2,p=1$dmlzaW9uLWZpeHR1cmUwMQ$",
    "og9JYZA1axfvmEzMLyUiZpWVDBV84A3hyhs/kjP8TcM"
);

#[tokio::test]
async fn legacy_password_hash_authenticates_without_rewriting_account() {
    let dir = std::env::temp_dir().join(format!("legacy-argon2-login-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let state = test_state(&dir);
    state.admin.write().await.as_mut().unwrap().password_hash = LEGACY_PASSWORD_HASH.into();
    let admin = state.admin.read().await.as_ref().unwrap().clone();
    persist_admin(&state, &admin).await.unwrap();
    let before = tokio::fs::read(&state.admin_file).await.unwrap();
    let (base, task) = test_server(build_router(state.clone())).await;
    let client = reqwest::Client::new();
    // Authenticate before the rejection, which activates the per-IP retry delay.
    for (password, status) in [
        ("valid-current-password", StatusCode::OK),
        ("wrong-current-password", StatusCode::UNAUTHORIZED),
    ] {
        let response = client
            .post(format!("{base}/api/account/login"))
            .header(header::ORIGIN, &base)
            .json(&json!({"username":"admin","password":password,"remember":false}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        if status == StatusCode::OK {
            assert!(response.headers().contains_key(header::SET_COOKIE));
        }
    }
    assert_eq!(tokio::fs::read(&state.admin_file).await.unwrap(), before);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn wrong_current_password_is_throttled_even_with_valid_session() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    state.admin.write().await.as_mut().unwrap().password_hash = LEGACY_PASSWORD_HASH.into();
    let (base, task) = test_server(build_router(state.clone())).await;
    let client = reqwest::Client::new();
    for status in [StatusCode::UNAUTHORIZED, StatusCode::TOO_MANY_REQUESTS] {
        if status == StatusCode::TOO_MANY_REQUESTS {
            for _ in 0..8 {
                crate::security::login_attempts::record_failure(
                    &state,
                    "127.0.0.1".parse().unwrap(),
                )
                .await;
            }
        }
        let response = client
            .post(format!("{base}/api/account/password"))
            .header(header::ORIGIN, &base)
            .header(header::COOKIE, cookie)
            .json(&json!({
                "current_password":"wrong-current-password",
                "new_password":"new-valid-password"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), status);
    }
    task.abort();
}

#[tokio::test]
async fn admin_save_ignores_orphaned_temp_and_preserves_json() {
    let dir = std::env::temp_dir().join(format!(
        "arrmanager-admin-save-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    tokio::fs::create_dir(&dir).await.unwrap();
    let state = test_state(&dir);
    tokio::fs::write(state.admin_file.with_extension("tmp"), b"old-write")
        .await
        .unwrap();
    let updated = Admin {
        username: "admin".into(),
        password_hash: "mock-hash".into(),
        session_version: 5,
    };
    persist_admin(&state, &updated).await.unwrap();
    let read: Admin =
        serde_json::from_slice(&tokio::fs::read(&state.admin_file).await.unwrap()).unwrap();
    assert_eq!(read.username, updated.username);
    assert_eq!(read.session_version, updated.session_version);
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn unconfigured_plex_catalog_routes_return_service_unavailable() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    for path in [
        "/api/plex/children/1/0",
        "/api/plex/libraries/1/0",
        "/api/plex/history/0",
    ] {
        let response = client
            .get(format!("{base}{path}"))
            .header(header::COOKIE, cookie)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE, "{path}");
    }
    task.abort();
}
