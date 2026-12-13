use super::*;

/// Assert the authenticated assistant catalog contains no direct mutation commands.
pub(super) async fn assert_mcp_tools_are_non_executable(
    client: &reqwest::Client,
    mcp: &str,
    token: &str,
    list: &Value,
) {
    let tools: Value = client
        .post(mcp)
        .bearer_auth(token)
        .json(list)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let entries = tools["result"]["tools"].as_array().unwrap();
    assert!(entries.iter().any(|tool| tool["name"] == "vision_propose"));
    assert!(entries
        .iter()
        .any(|tool| tool["name"] == "vision_proposal_status"));
    assert!(entries
        .iter()
        .any(|tool| tool["name"] == "vision_proposal_list"));
    assert!(entries.iter().all(|tool| tool["name"] != "vision_execute"));
}

pub(super) async fn assert_mcp_referer_rejected(
    client: &reqwest::Client,
    mcp: &str,
    token: &str,
    base: &str,
    list: &Value,
) {
    let response = client
        .post(mcp)
        .bearer_auth(token)
        .header(header::REFERER, format!("{base}/dashboard"))
        .json(list)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

pub(super) async fn assert_gateway_cannot_dispatch_approved_action(
    client: &reqwest::Client,
    base: &str,
    token: &str,
    proposal_id: &str,
) {
    for endpoint in [
        "/api/gateway/v1/actions/execute",
        "/api/gateway/v1/actions/execute-seerr",
        "/api/gateway/v1/actions/dispatch",
    ] {
        let response = client
            .post(format!("{base}{endpoint}"))
            .bearer_auth(token)
            .json(&json!({"proposalId":proposal_id}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
    assert_human_seerr_execute_is_not_available_to_gateway_keys(client, base, token, proposal_id)
        .await;
    assert_human_arr_execute_is_not_available_to_gateway_keys(client, base, token, proposal_id)
        .await;
}

pub(super) async fn assert_human_seerr_execute_is_not_available_to_gateway_keys(
    client: &reqwest::Client,
    base: &str,
    token: &str,
    proposal_id: &str,
) {
    let path = format!("{base}/api/approvals/{proposal_id}/execute-seerr");
    let intent = json!({
        "mediaType": "movie",
        "mediaId": 42,
        "is4k": false,
        "serverId": 1,
        "rootFolder": "/media/movies",
        "confirmation": {"accountId": 1, "accepted": true}
    });
    let response = client
        .post(&path)
        .bearer_auth(token)
        .header(header::ORIGIN, base)
        .json(&intent)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let response = client
        .post(&path)
        .header(header::ORIGIN, base)
        .json(&intent)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let response = client.post(&path).json(&intent).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

/// Session preflight is inspection only; the assistant bearer key cannot access it.
pub(super) async fn assert_seerr_preflight_access_boundaries(
    client: &reqwest::Client,
    base: &str,
    token: &str,
    cookie: &str,
    proposal_id: &str,
) {
    let path = format!("{base}/api/approvals/{proposal_id}/preflight-seerr");
    let gateway = client
        .get(&path)
        .bearer_auth(token)
        .header(header::ORIGIN, base)
        .send()
        .await
        .unwrap();
    assert_eq!(gateway.status(), StatusCode::UNAUTHORIZED);
    let no_session = client
        .get(&path)
        .header(header::ORIGIN, base)
        .send()
        .await
        .unwrap();
    assert_eq!(no_session.status(), StatusCode::UNAUTHORIZED);
    // GET is exempt from the Origin guard; session authentication still applies.
    let without_origin = client.get(&path).send().await.unwrap();
    assert_eq!(without_origin.status(), StatusCode::UNAUTHORIZED);
    let human: Value = client
        .get(&path)
        .header(header::COOKIE, cookie)
        .header(header::ORIGIN, base)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(human["proposalId"], proposal_id);
    assert_eq!(human["humanSessionRequired"], true);
    assert_eq!(human["gatewayExecutionAllowed"], false);
    assert_eq!(human["readyForHumanConfirmation"], false);
    assert_eq!(human["target"], Value::Null);
}

async fn assert_human_arr_execute_is_not_available_to_gateway_keys(
    client: &reqwest::Client,
    base: &str,
    token: &str,
    proposal_id: &str,
) {
    let path = format!("{base}/api/approvals/{proposal_id}/execute-arr");
    let intent = json!({
        "rootFolderId": 1,
        "qualityProfileId": 1,
        "externalId": 42,
        "verifiedTitle": "Test",
        "rootName": "/media/movies",
        "profileName": "HD",
        "confirmed": true
    });
    let response = client
        .post(&path)
        .bearer_auth(token)
        .header(header::ORIGIN, base)
        .json(&intent)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let response = client
        .post(&path)
        .header(header::ORIGIN, base)
        .json(&intent)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let response = client.post(&path).json(&intent).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}
