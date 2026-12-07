use super::*;

#[tokio::test]
async fn intelligence_route_requires_session_and_unconfigured_is_unknown() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    let url = format!("{base}/api/intelligence/summary");
    assert_eq!(
        client.get(&url).send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED,
    );
    let reply = client
        .get(&url)
        .header(header::COOKIE, cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), StatusCode::OK);
    let json: Value = reply.json().await.unwrap();
    assert_eq!(json["sources"]["radarr"], "unknown");
    assert_eq!(json["sources"]["sonarr"], "unknown");
    assert_eq!(json["totalFindings"], 0);
    assert_eq!(json["incomplete"], true);
    task.abort();
}

#[tokio::test]
async fn concurrent_intelligence_reads_do_not_require_sources_or_mutate_state() {
    let state = test_state(std::path::Path::new("/unused-test-config-concurrent"));
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let cookie = cookie.split(';').next().unwrap().to_owned();
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    let url = format!("{base}/api/intelligence/summary");
    let reads = (0..12).map(|_| {
        let client = client.clone();
        let cookie = cookie.clone();
        let url = url.clone();
        async move {
            let reply = client
                .get(&url)
                .header(header::COOKIE, cookie)
                .send()
                .await
                .unwrap();
            assert_eq!(reply.status(), StatusCode::OK);
            let json: Value = reply.json().await.unwrap();
            assert_eq!(json["sources"]["radarr"], "unknown");
            assert_eq!(json["sources"]["sonarr"], "unknown");
            assert_eq!(json["totalFindings"], 0);
            assert_eq!(json["incomplete"], true);
        }
    });
    let mut handles = tokio::task::JoinSet::new();
    for read in reads {
        handles.spawn(read);
    }
    while let Some(result) = handles.join_next().await {
        result.unwrap();
    }
    task.abort();
}
