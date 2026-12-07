use super::*;

#[tokio::test]
async fn theme_public_artwork_has_safe_bundled_fallbacks() {
    let state = test_state(std::path::Path::new("/unused-theme-studio-test-config"));
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();

    for (kind, mime) in [
        ("login", "image/webp"),
        ("hero", "image/webp"),
        ("sidebar", "image/webp"),
        ("footer", "image/webp"),
        ("logo", "image/png"),
        ("favicon", "image/x-icon"),
    ] {
        let response = client
            .get(format!("{base}/theme-assets/{kind}"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{kind}");
        assert_eq!(response.headers()[header::CONTENT_TYPE], mime);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        assert!(response.bytes().await.unwrap().len() > 12);
    }
    for kind in ["character", "unknown"] {
        let response = client
            .get(format!("{base}/theme-assets/{kind}"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{kind}");
    }
    task.abort();
}

#[tokio::test]
async fn theme_asset_mutations_require_auth_and_reject_spoofed_images() {
    let dir = std::env::temp_dir().join(format!(
        "arrmanager-theme-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let state = test_state(&dir);
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let cookie = cookie.split(';').next().unwrap().to_string();
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();

    assert_eq!(
        client
            .get(format!("{base}/api/theme/assets"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let anonymous = client
        .post(format!("{base}/api/theme/assets/logo"))
        .header(header::ORIGIN, &base)
        .header(header::CONTENT_TYPE, "image/png")
        .body("fake")
        .send()
        .await
        .unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

    let invalid = client
        .post(format!("{base}/api/theme/assets/logo"))
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "image/png")
        .body("<script>alert(1)</script>")
        .send()
        .await
        .unwrap();
    assert_eq!(invalid.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);

    let source = include_bytes!("../logo.png").to_vec();
    let truncated = source[..30].to_vec();
    let truncated_response = client
        .post(format!("{base}/api/theme/assets/logo"))
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "image/png")
        .body(truncated)
        .send()
        .await
        .unwrap();
    assert_eq!(
        truncated_response.status(),
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
    let mismatch = client
        .post(format!("{base}/api/theme/assets/logo"))
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "image/jpeg")
        .body(source.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(mismatch.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);

    let unknown = client
        .post(format!("{base}/api/theme/assets/not-real"))
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "image/png")
        .body(source.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);

    let valid = client
        .post(format!("{base}/api/theme/assets/logo"))
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "image/png")
        .body(source.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(valid.status(), StatusCode::OK);
    let saved = client
        .get(format!("{base}/theme-assets/logo"))
        .send()
        .await
        .unwrap();
    assert_eq!(saved.status(), StatusCode::OK);
    assert_eq!(saved.bytes().await.unwrap().as_ref(), source.as_slice());
    let status: Value = client
        .get(format!("{base}/api/theme/assets"))
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(status["assets"]["logo"], true);
    assert!(status["assets"].get("character").is_none());

    let removed = client
        .delete(format!("{base}/api/theme/assets/logo"))
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(removed.status(), StatusCode::OK);
    let restored = client
        .get(format!("{base}/theme-assets/logo"))
        .send()
        .await
        .unwrap();
    assert_eq!(restored.status(), StatusCode::OK);
    assert_eq!(restored.bytes().await.unwrap().as_ref(), source.as_slice());
    task.abort();
    tokio::fs::remove_dir_all(&dir).await.unwrap();
}
