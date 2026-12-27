use super::*;

#[tokio::test]
async fn dsm_capacity_requires_session_origin_and_explicit_consent() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let payload = format!("1.{}", now() + 3600);
    let signature = sign(state.access_token.as_deref().unwrap(), &payload).unwrap();
    let cookie = format!("arr_session={payload}.{signature}");
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    let read = |origin: &str, consent: bool| {
        client
            .post(format!("{base}/api/storage/dsm/capacity"))
            .header(header::ORIGIN, origin)
            .json(&serde_json::json!({"useDownloadStationAccount":consent}))
    };
    let anonymous = read(&base, true).send().await.unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let foreign = read("https://example.invalid", true)
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(foreign.status(), StatusCode::FORBIDDEN);
    let denied = read(&base, false)
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::BAD_REQUEST);
    let absent = read(&base, true)
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(absent.status(), StatusCode::OK);
    let report: serde_json::Value = absent.json().await.unwrap();
    assert_eq!(report["state"], "notConfigured");
    assert!(report["data"].is_null());
    task.abort();
}

#[tokio::test]
async fn unraid_capacity_is_authenticated_fixed_query_and_redacted() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let calls = Arc::new(AtomicUsize::new(0));
    let provider = Router::new().route(
        "/graphql",
        post({
            let calls = calls.clone();
            move |headers: axum::http::HeaderMap, Json(body): Json<serde_json::Value>| {
                let calls = calls.clone();
                async move {
                    assert_eq!(headers["x-api-key"], "fixture-key");
                    assert_eq!(
                        body["query"],
                        "query { array { capacity { kilobytes { total free } } } }"
                    );
                    let count = calls.fetch_add(1, Ordering::SeqCst);
                    if matches!(count, 0 | 2 | 3 | 5) {
                        Json(serde_json::json!({"data":{"array":{
                            "name":"private",
                            "capacity":{"kilobytes":{"total":"100","free":"0"}}
                        }}}))
                    } else {
                        Json(serde_json::json!({"errors":[{"message":"private"}]}))
                    }
                }
            }
        }),
    );
    let (url, provider_task) = test_server(provider).await;
    let dir = std::env::temp_dir().join(format!("unraid-http-{}", std::process::id()));
    let state = test_state(&dir);
    let payload = format!("1.{}", now() + 3600);
    let signature = sign(state.access_token.as_deref().unwrap(), &payload).unwrap();
    let cookie = format!("arr_session={payload}.{signature}");
    let (base, task) = test_server(build_router(state.clone())).await;
    let client = reqwest::Client::new();
    let read = |origin: &str, body: serde_json::Value| {
        client
            .post(format!("{base}/api/storage/unraid/capacity"))
            .header(header::ORIGIN, origin)
            .json(&body)
    };
    let consent = serde_json::json!({"url":url,"apiKey":"fixture-key","consent":true});
    let anonymous = read(&base, consent.clone()).send().await.unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let foreign = read("https://example.invalid", consent.clone())
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(foreign.status(), StatusCode::FORBIDDEN);
    let mut invalid = consent.clone();
    invalid["consent"] = false.into();
    let denied = read(&base, invalid)
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::BAD_REQUEST);
    let mut injection = consent.clone();
    injection["query"] = "mutation { array { stop } }".into();
    let rejected = read(&base, injection)
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert!(rejected.status().is_client_error());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let request = read(&base, consent.clone())
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(request.status(), StatusCode::OK);
    let report: serde_json::Value = request.json().await.unwrap();
    assert_eq!(report["state"], "measured");
    assert_eq!(
        report["data"]["array"]["capacity"]["kilobytes"]["total"],
        "100"
    );
    assert_eq!(
        report["data"]["array"]["capacity"]["kilobytes"]["free"],
        "0"
    );
    assert!(report["observedAt"].as_u64().unwrap() > 0);
    assert!(!report.to_string().contains("private"));
    assert!(!report.to_string().contains("fixture-key"));
    let failed = read(&base, consent)
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(failed.status(), StatusCode::OK);
    let report: serde_json::Value = failed.json().await.unwrap();
    assert_ne!(report["state"], "measured");
    assert!(report["data"].is_null());
    assert!(!report.to_string().contains("private"));
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    let settings = format!("{base}/api/settings/nas/unraid");
    let submit = |endpoint: &str| {
        client
            .post(endpoint)
            .header(header::ORIGIN, &base)
            .header(header::COOKIE, &cookie)
            .json(&serde_json::json!({"url":url,"apiKey":"fixture-key"}))
    };
    let path = dir.join("sentinel-unraid.enc");
    let tested = submit(&format!("{settings}/test")).send().await.unwrap();
    let report: serde_json::Value = tested.json().await.unwrap();
    assert_eq!(report["state"], "measured");
    assert!(!path.exists());
    let saved = submit(&settings).send().await.unwrap();
    let report: serde_json::Value = saved.json().await.unwrap();
    assert_eq!(report["saved"], true);
    let bytes = tokio::fs::read(&path).await.unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("fixture-key"));
    let failed = submit(&settings).send().await.unwrap();
    let report: serde_json::Value = failed.json().await.unwrap();
    assert_eq!(report["saved"], false);
    assert_eq!(tokio::fs::read(&path).await.unwrap(), bytes);
    let stored = client
        .post(format!("{base}/api/storage/unraid/configured-capacity"))
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, &cookie)
        .json(&serde_json::json!({"consent":true}))
        .send()
        .await
        .unwrap();
    let report: serde_json::Value = stored.json().await.unwrap();
    assert_eq!(report["state"], "measured");
    assert!(!report.to_string().contains("fixture-key"));
    assert_eq!(calls.load(Ordering::SeqCst), 6);
    let permit = state.unraid_save_slots.try_acquire().unwrap();
    for (endpoint, body) in [
        (
            settings.clone(),
            serde_json::json!({"url":url,"apiKey":"fixture-key"}),
        ),
        (
            format!("{settings}/test"),
            serde_json::json!({"url":url,"apiKey":"fixture-key"}),
        ),
        (
            format!("{base}/api/storage/unraid/capacity"),
            serde_json::json!({"url":url,"apiKey":"fixture-key","consent":true}),
        ),
        (
            format!("{base}/api/storage/unraid/configured-capacity"),
            serde_json::json!({"consent":true}),
        ),
    ] {
        let reply = client
            .post(endpoint)
            .header(header::ORIGIN, &base)
            .header(header::COOKIE, &cookie)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), StatusCode::CONFLICT);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 6);
    assert_eq!(tokio::fs::read(&path).await.unwrap(), bytes);
    drop(permit);
    tokio::fs::remove_dir_all(dir).await.unwrap();
    task.abort();
    provider_task.abort();
}

#[tokio::test]
async fn independent_nas_settings_require_session_origin_and_consent() {
    let dir = std::env::temp_dir().join(format!("nas-http-{}", std::process::id()));
    let state = test_state(&dir);
    let payload = format!("1.{}", now() + 3600);
    let signature = sign(state.access_token.as_deref().unwrap(), &payload).unwrap();
    let cookie = format!("arr_session={payload}.{signature}");
    let (base, task) = test_server(build_router(state.clone())).await;
    let client = reqwest::Client::new();
    for nas in ["dsm", "unraid", "truenas"] {
        let settings = format!("{base}/api/settings/nas/{nas}");
        let read = format!("{base}/api/storage/{nas}/configured-capacity");
        let anonymous = client.get(&settings).send().await.unwrap();
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
        let status = client
            .get(&settings)
            .header(header::COOKIE, &cookie)
            .send()
            .await
            .unwrap();
        assert_eq!(status.status(), StatusCode::OK);
        let report: serde_json::Value = status.json().await.unwrap();
        assert_eq!(report["configured"], false);
        assert_eq!(report["connectionVerified"], false);
        for endpoint in [settings.clone(), format!("{settings}/test"), read.clone()] {
            let post = |origin: &str| {
                client
                    .post(&endpoint)
                    .header(header::ORIGIN, origin)
                    .json(&serde_json::json!({}))
            };
            let anonymous = post(&base).send().await.unwrap();
            assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
            let foreign = post("https://example.invalid")
                .header(header::COOKIE, &cookie)
                .send()
                .await
                .unwrap();
            assert_eq!(foreign.status(), StatusCode::FORBIDDEN);
        }
        let request = |consent: bool| {
            client
                .post(&read)
                .header(header::ORIGIN, &base)
                .header(header::COOKIE, &cookie)
                .json(&serde_json::json!({"consent":consent}))
        };
        let denied = request(false).send().await.unwrap();
        assert_eq!(denied.status(), StatusCode::BAD_REQUEST);
        let absent = request(true).send().await.unwrap();
        assert_eq!(absent.status(), StatusCode::OK);
        let report: serde_json::Value = absent.json().await.unwrap();
        assert_eq!(report["state"], "notConfigured");
    }
    let _busy = state.unraid_save_slots.try_acquire().unwrap();
    let conflict = client
        .post(format!("{base}/api/settings/nas/unraid"))
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, &cookie)
        .json(&serde_json::json!({"url":"invalid","apiKey":"fixture"}))
        .send()
        .await
        .unwrap();
    assert_eq!(conflict.status(), StatusCode::CONFLICT);
    task.abort();
}

#[tokio::test]
async fn nas_monitoring_routes_require_admin_origin_and_saved_connections() {
    let dir = std::env::temp_dir().join(format!("nas-monitor-route-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let state = test_state(&dir);
    let payload = format!("1.{}", now() + 3600);
    let signature = sign(state.access_token.as_deref().unwrap(), &payload).unwrap();
    let cookie = format!("arr_session={payload}.{signature}");
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    let url = format!("{base}/api/settings/nas/monitoring");
    let input = serde_json::json!({"dsm":true,"unraid":false,"intervalSeconds":900});
    let anonymous = client.get(&url).send().await.unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let foreign = client
        .post(&url)
        .header(header::COOKIE, &cookie)
        .header(header::ORIGIN, "https://example.invalid")
        .json(&input)
        .send()
        .await
        .unwrap();
    assert_eq!(foreign.status(), StatusCode::FORBIDDEN);
    let denied = client
        .post(&url)
        .header(header::COOKIE, &cookie)
        .header(header::ORIGIN, &base)
        .json(&input)
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::CONFLICT);
    let status = client
        .get(&url)
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(status.status(), StatusCode::OK);
    let report: serde_json::Value = status.json().await.unwrap();
    assert_eq!(report["dsm"]["enabled"], false);
    assert_eq!(report["unraid"]["enabled"], false);
    assert_eq!(report["truenas"]["enabled"], false);
    assert!(!dir.join("nas-monitoring.json").exists());
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
