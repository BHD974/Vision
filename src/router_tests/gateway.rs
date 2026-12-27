use super::*;

#[tokio::test]
async fn gateway_disabled_rejects_anonymous_and_admin_sessions() {
    let dir = std::env::temp_dir();
    let state = test_state(&dir);
    let cookie = cookie_header(&state, 1, true, false).unwrap();
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    let path = format!("{base}/api/gateway/v1/status");
    assert_eq!(
        client.get(&path).send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        client
            .get(&path)
            .header(header::COOKIE, cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        client
            .get(&path)
            .bearer_auth("test-only-secret-at-least-32-characters")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    task.abort();
}

#[tokio::test]
async fn gateway_scopes_revoke_and_previews_never_execute() {
    let dir = std::env::temp_dir().join(format!(
        "arrmanager-gateway-{}-{}",
        std::process::id(),
        crate::security::session::now()
    ));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let state = test_state(&dir);
    let cookie = cookie_header(&state, 1, false, false).unwrap();
    let cookie = cookie.split(';').next().unwrap().to_string();
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    let admin = |request: reqwest::RequestBuilder| {
        request
            .header(header::COOKIE, &cookie)
            .header(header::ORIGIN, &base)
    };
    let settings = admin(client.post(format!("{base}/api/settings/gateway")))
        .json(&json!({"enabled":true}))
        .send()
        .await
        .unwrap();
    assert_eq!(settings.status(), StatusCode::OK);
    let created = admin(client.post(format!("{base}/api/settings/gateway/keys")))
        .json(&json!({"label":"Test assistant","scopes":["status","preview"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::OK);
    assert_eq!(
        created
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let key: Value = created.json().await.unwrap();
    let token = key["key"].as_str().unwrap();
    assert!(token.starts_with("agw_"));
    let status = client
        .get(format!("{base}/api/gateway/v1/status"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap();
    assert_eq!(status.status(), StatusCode::OK);
    assert_eq!(status.json::<Value>().await.unwrap()["readOnly"], true);
    let forbidden = client
        .get(format!("{base}/api/gateway/v1/libraries"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap();
    assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);
    let simulation = client
        .post(format!("{base}/api/gateway/v1/actions/preview"))
        .bearer_auth(token)
        .json(&json!({"kind":"film_add","title":"Test"}))
        .send()
        .await
        .unwrap();
    assert_eq!(simulation.status(), StatusCode::OK);
    assert_eq!(
        simulation.json::<Value>().await.unwrap()["executionAllowed"],
        false
    );
    let bad = client
        .post(format!("{base}/api/gateway/v1/actions/preview"))
        .bearer_auth(token)
        .json(&json!({"kind":"delete","title":"Test"}))
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    let private = admin(client.get(format!("{base}/api/settings/gateway")))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert!(!private.to_string().contains(token));
    assert!(!private
        .to_string()
        .contains(&crate::gateway::digest_token(token)));
    let id = key["id"].as_str().unwrap();
    let revoked = admin(client.delete(format!("{base}/api/settings/gateway/keys/{id}")))
        .send()
        .await
        .unwrap();
    assert_eq!(revoked.status(), StatusCode::OK);
    assert_eq!(
        client
            .get(format!("{base}/api/gateway/v1/status"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    task.abort();
    tokio::fs::remove_dir_all(&dir).await.unwrap();
}

#[tokio::test]
async fn gateway_context_scope_isolated_from_administrator_and_other_reads() {
    let dir = std::env::temp_dir().join(format!(
        "arrmanager-context-{}-{}",
        std::process::id(),
        crate::security::session::now()
    ));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let state = test_state(&dir);
    let cookie = cookie_header(&state, 1, false, false).unwrap();
    let cookie = cookie.split(';').next().unwrap().to_string();
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    let admin = |request: reqwest::RequestBuilder| {
        request
            .header(header::COOKIE, &cookie)
            .header(header::ORIGIN, &base)
    };
    assert_eq!(
        admin(client.post(format!("{base}/api/settings/gateway")))
            .json(&json!({"enabled":true}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let created = admin(client.post(format!("{base}/api/settings/gateway/keys")))
        .json(&json!({"label":"Contexte","scopes":["context"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::OK);
    let key: Value = created.json().await.unwrap();
    let token = key["key"].as_str().unwrap();
    let context = client
        .get(format!("{base}/api/gateway/v1/context?detail=summary"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap();
    assert_eq!(context.status(), StatusCode::OK);
    assert_eq!(
        context
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let payload: Value = context.json().await.unwrap();
    assert_eq!(payload["readOnly"], true);
    assert_eq!(payload["sections"], json!({}));
    assert_eq!(payload["scopeRestricted"], true);
    assert_eq!(payload["findings"], json!([]));
    assert_eq!(payload["recommendations"], json!([]));
    assert_eq!(
        client
            .get(format!("{base}/api/gateway/v1/libraries"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        client
            .get(format!("{base}/api/gateway/v1/context"))
            .header(header::COOKIE, &cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        client
            .get(format!("{base}/api/gateway/v1/context?detail=invalid"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    task.abort();
    tokio::fs::remove_dir_all(&dir).await.unwrap();
}

#[path = "gateway_approvals.rs"]
mod approvals;

#[path = "gateway_personal_scopes.rs"]
mod personal_scopes;
