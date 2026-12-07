use super::*;

#[tokio::test]
async fn approvals_and_mcp_enforce_human_decisions_and_scopes() {
    let dir = std::env::temp_dir().join(format!(
        "arrmanager-approval-{}-{}",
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
    let settings = format!("{base}/api/settings/gateway");
    assert_eq!(
        admin(client.post(&settings))
            .json(&json!({"enabled":true}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let key: Value = admin(client.post(format!("{settings}/keys")))
        .json(&json!({"label":"Assistant","scopes":["mcp","propose","status"]}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let token = key["key"].as_str().unwrap();
    let mcp = format!("{base}/api/gateway/v1/mcp");
    let list = json!({"jsonrpc":"2.0","id":1,"method":"tools/list"});
    assert_eq!(
        client
            .post(&mcp)
            .bearer_auth(token)
            .json(&list)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        admin(client.post(&settings))
            .json(&json!({"enabled":true,"mcp_enabled":true}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let invalid: Value = client
        .post(&mcp)
        .bearer_auth(token)
        .json(&json!({"jsonrpc":"2.0","id":3,"method":"initialize"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(invalid["error"]["code"], -32602);
    let initialized: Value = client
        .post(&mcp)
        .bearer_auth(token)
        .json(
            &json!({"jsonrpc":"2.0","id":4,"method":"initialize","params":{
            "protocolVersion":"2025-03-26","capabilities":{},
            "clientInfo":{"name":"test","version":"1"}}}),
        )
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(initialized["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(
        client
            .post(&mcp)
            .bearer_auth(token)
            .header(header::ORIGIN, &base)
            .json(&list)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        client
            .post(&mcp)
            .bearer_auth(token)
            .json(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::ACCEPTED
    );
    let tools: Value = client
        .post(&mcp)
        .bearer_auth(token)
        .json(&list)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 2);
    let denied: Value = client.post(&mcp).bearer_auth(token)
        .json(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"vision_libraries"}}))
        .send().await.unwrap().json().await.unwrap();
    assert_eq!(denied["error"]["code"], -32602);
    let proposal =
        json!({"kind":"film_add","title":"Test","justification":"Test","consequences":"Aucune"});
    let url = format!("{base}/api/gateway/v1/actions/propose");
    let created: Value = client
        .post(&url)
        .bearer_auth(token)
        .json(&proposal)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(created["executionAllowed"], false);
    assert_eq!(
        client
            .post(&url)
            .bearer_auth(token)
            .json(&proposal)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    let duplicate: Value = client
        .post(&mcp)
        .bearer_auth(token)
        .json(&json!({"jsonrpc":"2.0","id":5,"method":"tools/call",
            "params":{"name":"vision_propose","arguments":proposal}}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(duplicate["result"]["isError"], true);
    let id = created["proposal"]["id"].as_str().unwrap();
    let decision = format!("{base}/api/approvals/{id}/decision");
    let body = json!({"status":"approved"});
    assert_eq!(
        client
            .post(&decision)
            .header(header::ORIGIN, &base)
            .bearer_auth(token)
            .json(&body)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let result: Value = admin(client.post(&decision))
        .json(&body)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(result["proposal"]["status"], "approved");
    assert_eq!(result["executionAllowed"], false);
    assert_eq!(
        admin(client.post(&decision))
            .json(&body)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
