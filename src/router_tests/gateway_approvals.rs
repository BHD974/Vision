use super::*;

#[path = "gateway_approvals_security.rs"]
mod security;
#[path = "gateway_transport.rs"]
mod transport;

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
    transport::check(&client, &mcp, token).await;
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
    let counterproposal: Value = client
        .post(&mcp)
        .bearer_auth(token)
        .json(
            &json!({"jsonrpc":"2.0","id":6,"method":"initialize","params":{
            "protocolVersion":"2030-01-01","capabilities":{},
            "clientInfo":{"name":"future","version":"1"}}}),
        )
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(counterproposal["id"], 6);
    assert_eq!(counterproposal["result"]["protocolVersion"], "2025-11-25");
    assert!(counterproposal.get("error").is_none());
    transport::check_diagnostics(admin(client.get(format!("{settings}/activity"))), token).await;
    let invalid_notification: Value = client
        .post(&mcp)
        .bearer_auth(token)
        .json(&json!({"jsonrpc":"2.0","id":7,"method":"notifications/initialized"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(invalid_notification["error"]["code"], -32600);
    let invalid_call: Value = client
        .post(&mcp)
        .bearer_auth(token)
        .json(&json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":[]}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(invalid_call["error"]["code"], -32602);
    let invalid_arguments: Value = client
        .post(&mcp)
        .bearer_auth(token)
        .json(&json!({"jsonrpc":"2.0","id":9,"method":"tools/call",
            "params":{"name":"vision_propose","arguments":[]}}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(invalid_arguments["error"]["code"], -32602);
    let invalid_list: Value = client
        .post(&mcp)
        .bearer_auth(token)
        .json(&json!({"jsonrpc":"2.0","id":10,"method":"tools/list","params":[]}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(invalid_list["error"]["code"], -32602);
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
    security::assert_mcp_referer_rejected(&client, &mcp, token, &base, &list).await;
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
    let covert_call: Value = client
        .post(&mcp)
        .bearer_auth(token)
        .json(&json!({"jsonrpc":"2.0","method":"tools/call","params":{
        "name":"vision_propose","arguments":{
            "kind":"film_add","title":"Hidden action",
            "justification":"No ID","consequences":"No action"
        }}}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(covert_call["error"]["code"], -32600);
    let invalid_envelope: Value = client
        .post(&mcp)
        .bearer_auth(token)
        .json(&json!(["jsonrpc", "2.0"]))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(invalid_envelope["error"]["code"], -32600);
    security::assert_mcp_tools_are_non_executable(&client, &mcp, token, &list).await;
    let denied: Value = client.post(&mcp).bearer_auth(token)
        .json(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"vision_libraries"}}))
        .send().await.unwrap().json().await.unwrap();
    assert_eq!(denied["error"]["code"], -32602);
    let mcp_proposal = json!({"kind":"film_add","title":"MCP proposal","justification":"Requires human approval",
        "consequences":"No immediate changes","target":{"mediaType":"movie","externalId":97,"source":"tmdb"}});
    let mcp_created: Value = client
        .post(&mcp)
        .bearer_auth(token)
        .json(&json!({"jsonrpc":"2.0","id":11,"method":"tools/call",
            "params":{"name":"vision_propose","arguments":mcp_proposal}}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(mcp_created["result"]["isError"], false);
    let mcp_text = mcp_created["result"]["content"][0]["text"]
        .as_str()
        .unwrap();
    let mcp_payload: Value = serde_json::from_str(mcp_text).unwrap();
    assert_eq!(mcp_payload["executionAllowed"], false);
    assert_eq!(mcp_payload["execution"]["state"], "not_executed");
    assert_eq!(mcp_payload["execution"]["executionAttempted"], false);
    assert_eq!(mcp_payload["proposal"]["status"], "pending");
    let mcp_id = mcp_payload["proposal"]["id"].as_str().unwrap();
    let mcp_decision = format!("{base}/api/approvals/{mcp_id}/decision");
    let approved_mcp: Value = admin(client.post(&mcp_decision))
        .json(&json!({"status":"approved"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(approved_mcp["proposal"]["status"], "approved");
    assert_eq!(approved_mcp["executionAllowed"], false);
    assert_eq!(approved_mcp["execution"]["state"], "not_executed");
    assert_eq!(approved_mcp["execution"]["executionAttempted"], false);
    security::assert_gateway_cannot_dispatch_approved_action(&client, &base, token, mcp_id).await;
    security::assert_seerr_preflight_access_boundaries(&client, &base, token, &cookie, mcp_id)
        .await;
    let inbox: Value = admin(client.get(format!("{base}/api/approvals")))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(inbox["snapshotAt"].as_u64().is_some_and(|at| at > 0));
    assert_eq!(inbox["gatewayExecutionSupported"], false);
    assert_eq!(inbox["humanSeerrDispatchSupported"], true);
    assert_eq!(inbox["approvalDoesNotExecute"], true);
    let proposal = json!({"kind":"film_add","title":"Test","justification":"Test",
        "consequences":"Aucune","target":{"mediaType":"movie","externalId":98,"source":"tmdb"}});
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
    assert_eq!(created["execution"]["state"], "not_executed");
    assert_eq!(created["execution"]["humanDecision"], "pending");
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
    let mut typed = proposal.clone();
    typed["title"] = json!("Known candidate");
    typed["target"] = json!({"mediaType":"movie","externalId":42,"source":"tmdb"});
    let created_typed: Value = client
        .post(&url)
        .bearer_auth(token)
        .json(&typed)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        created_typed["proposal"]["input"]["target"]["externalId"],
        42
    );
    assert_eq!(created_typed["executionAllowed"], false);
    let mut duplicate_target = typed.clone();
    duplicate_target["title"] = json!("Alternate title");
    assert_eq!(
        client
            .post(&url)
            .bearer_auth(token)
            .json(&duplicate_target)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    let mut distinct = typed.clone();
    distinct["target"]["externalId"] = json!(43);
    let response: Value = client
        .post(&url)
        .bearer_auth(token)
        .json(&distinct)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(response["proposal"]["input"]["target"]["externalId"], 43);
    let mut invalid = typed.clone();
    invalid["title"] = json!("Invalid candidate");
    invalid["target"]["source"] = json!("unknown");
    assert_eq!(
        client
            .post(&url)
            .bearer_auth(token)
            .json(&invalid)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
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
    let (first, second) = tokio::join!(
        admin(client.post(&decision)).json(&body).send(),
        admin(client.post(&decision)).json(&body).send()
    );
    let result = security::assert_single_decision(first.unwrap(), second.unwrap()).await;
    assert_eq!(result["proposal"]["status"], "approved");
    assert_eq!(result["executionAllowed"], false);
    assert_eq!(result["execution"]["humanDecision"], "approved");
    assert_eq!(result["execution"]["state"], "not_executed");
    assert_eq!(result["execution"]["executionAttempted"], false);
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
