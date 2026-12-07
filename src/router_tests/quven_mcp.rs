use super::*;

#[tokio::test]
async fn quven_mcp_is_authenticated_and_never_exposes_profile_keys() {
    let state = test_state(&std::env::temp_dir());
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let cookie = cookie.split(';').next().unwrap().to_string();
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();

    let status_url = format!("{base}/api/settings/quven/mcp");
    let anonymous = client.get(&status_url).send().await.unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

    let status = client
        .get(&status_url)
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(status.status(), StatusCode::OK);
    let status: Value = status.json().await.unwrap();
    assert_eq!(status["configured"], false);
    assert_eq!(status["enabled"], false);
    assert_eq!(status["executionAllowed"], false);
    assert!(!status.to_string().contains("apiKey"));

    let invalid = client
        .post(format!("{base}/api/settings/quven/mcp/test"))
        .header(header::COOKIE, &cookie)
        .header(header::ORIGIN, &base)
        .json(&json!({"apiKey":"qvn_wrong-service-key","enabled":true}))
        .send()
        .await
        .unwrap();
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);

    let disabled = client
        .post(format!("{base}/api/settings/quven/mcp/disable"))
        .header(header::COOKIE, &cookie)
        .header(header::ORIGIN, &base)
        .send()
        .await
        .unwrap();
    assert_eq!(disabled.status(), StatusCode::OK);
    assert_eq!(disabled.json::<Value>().await.unwrap()["enabled"], false);
    task.abort();
}
