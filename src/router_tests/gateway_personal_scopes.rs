use super::*;

#[tokio::test]
async fn capabilities_discovery_and_history_share_the_same_grants() {
    let dir = std::env::temp_dir().join(format!("gateway-scopes-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let state = test_state(&dir);
    let cookie = cookie_header(&state, 1, false, false).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    let settings = format!("{base}/api/settings/gateway");
    let admin = |path: &str| {
        client
            .post(path)
            .header(header::COOKIE, cookie)
            .header(header::ORIGIN, &base)
    };
    let enabled = admin(&settings)
        .json(&json!({"enabled":true,"mcp_enabled":true}))
        .send()
        .await
        .unwrap();
    assert_eq!(enabled.status(), StatusCode::OK);
    let api = format!("{base}/api/gateway/v1");
    let mut keys = Vec::new();
    let mut ids = Vec::new();
    for allowed in [false, true] {
        let mut scopes = vec!["mcp", "status", "playback"];
        if allowed {
            scopes.push("personal_history");
        }
        let created: Value = admin(&format!("{settings}/keys"))
            .json(&json!({"label":format!("Fixture {allowed}"),"scopes":scopes}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let token = created["key"].as_str().unwrap();
        keys.push(token.to_owned());
        ids.push(created["id"].as_str().unwrap().to_owned());
        let get = |path: &str| client.get(format!("{api}/{path}")).bearer_auth(token);
        let caps: Value = get("capabilities")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(caps["scopeSource"], "authenticatedKey");
        assert_eq!(caps["actions"]["preview"], false);
        assert_eq!(caps["actions"]["execute"], false);
        let grants = caps["scopes"].as_array().unwrap();
        assert_eq!(grants.iter().any(|s| s == "personal_history"), allowed);
        let rest: Value = get("tools").send().await.unwrap().json().await.unwrap();
        let post = || client.post(format!("{api}/mcp")).bearer_auth(token);
        let list: Value = post()
            .json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(list["result"]["tools"], rest["tools"]);
        let tools = rest["tools"].as_array().unwrap();
        assert!(!tools.iter().any(|t| t["name"] == "vision_unwatched_media"));
        let visible = tools.iter().any(|t| t["name"] == "vision_watch_history");
        assert_eq!(visible, allowed);
        let call: Value = post()
            .json(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
                "params":{"name":"vision_watch_history","arguments":{"source":"plex"}}}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let rest_call = client
            .post(format!("{api}/tools/call"))
            .bearer_auth(token)
            .json(&json!({"name":"vision_watch_history","arguments":{"source":"plex"}}))
            .send()
            .await
            .unwrap();
        if allowed {
            assert_eq!(rest_call.status(), StatusCode::OK);
            let rest_result: Value = rest_call.json().await.unwrap();
            assert_eq!(rest_result, call["result"]);
            let text = call["result"]["content"][0]["text"].as_str().unwrap();
            let result: Value = serde_json::from_str(text).unwrap();
            assert_eq!(result["reason"], "personalIdentityNotConfigured");
            assert_eq!(result["serverWide"], false);
            assert_eq!(result["items"], json!([]));
            reject_invalid_history(&client, &api, token).await;
        } else {
            assert_eq!(rest_call.status(), StatusCode::FORBIDDEN);
            assert_eq!(call["error"]["code"], -32602);
            assert!(call.get("result").is_none());
        }
    }
    for personal in [false, true] {
        let mut scopes = vec!["mcp", "global_history"];
        if personal {
            scopes.push("personal_history");
        }
        let created: Value = admin(&format!("{settings}/keys"))
            .json(&json!({"label":format!("Aggregate {personal}"),"scopes":scopes}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let token = created["key"].as_str().unwrap();
        check_global_scope(&client, &api, token, personal).await;
    }
    let url = format!("{api}/mcp");
    let (a, b) = tokio::join!(
        reconnect(&url, &keys[0], "2025-03-26", false),
        reconnect(&url, &keys[1], "2025-11-25", true)
    );
    assert_ne!(a, b);
    let revoked = client
        .delete(format!("{settings}/keys/{}", ids[1]))
        .header(header::COOKIE, cookie)
        .header(header::ORIGIN, &base)
        .send()
        .await
        .unwrap();
    assert_eq!(revoked.status(), StatusCode::OK);
    let list = json!({"jsonrpc":"2.0","id":9,"method":"tools/list"});
    let denied = StatusCode::UNAUTHORIZED;
    let cases = [(&keys[1], denied), (&keys[0], StatusCode::OK)];
    for (key, expected) in cases {
        let reply = client
            .post(&url)
            .bearer_auth(key)
            .json(&list)
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), expected);
    }
    let probe = json!({"jsonrpc":"2.0","id":10,"method":"initialize","params":{
        "protocolVersion":"2025-03-26","capabilities":{},
        "clientInfo":{"name":"fixture-private-name","version":"fixture-private-version"}
    }});
    let reply = client
        .post(&url)
        .bearer_auth(&keys[0])
        .json(&probe)
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), StatusCode::OK);
    let report: Value = client
        .get(format!("{settings}/activity"))
        .header(header::COOKIE, cookie)
        .header(header::ORIGIN, &base)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let attempts = report["mcp"]["attempts"].as_array().unwrap();
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0]["assistantId"], ids[0]);
    assert!(attempts[0]["client"].is_null());
    assert!(attempts[0]["version"].is_null());
    assert!(!report.to_string().contains("fixture-private"));
    assert_eq!(attempts[0]["offered"], "2025-03-26");
    assert_eq!(attempts[0]["tools"], a);
    for key in keys {
        assert!(!report.to_string().contains(&key));
    }
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

async fn reconnect(url: &str, token: &str, version: &str, personal: bool) -> usize {
    let client = reqwest::Client::new();
    let request = || client.post(url).bearer_auth(token);
    let probe = json!({"jsonrpc":"2.0","id":0,"method":"server/discover",
        "params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}});
    let rejected = request()
        .header("MCP-Protocol-Version", "2026-07-28")
        .json(&probe)
        .send()
        .await
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
    let init = json!({"jsonrpc":"2.0","id":"same","method":"initialize","params":{
        "protocolVersion":version,"capabilities":{},"clientInfo":{"name":"Fixture","version":"1"}
    }});
    let response: Value = request()
        .json(&init)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(response["result"]["protocolVersion"], version);
    let ack = request()
        .header("MCP-Protocol-Version", version)
        .json(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .send()
        .await
        .unwrap();
    assert_eq!(ack.status(), StatusCode::ACCEPTED);
    assert!(ack.bytes().await.unwrap().is_empty());

    let fresh = reqwest::Client::new();
    let post = || {
        fresh
            .post(url)
            .bearer_auth(token)
            .header("MCP-Protocol-Version", version)
    };
    let list: Value = post()
        .json(&json!({"jsonrpc":"2.0","id":"list","method":"tools/list"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tools = list["result"]["tools"].as_array().unwrap();
    let visible = tools.iter().any(|t| t["name"] == "vision_watch_history");
    assert_eq!(visible, personal);
    assert!(!list.to_string().contains(token));
    let mut errors = Vec::new();
    for name in ["vision_music_albums", "unknown_fixture_tool"] {
        let id = errors.len() + 2;
        let reply: Value = post()
            .json(&json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name}}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(reply["error"]["code"], -32602);
        errors.push(reply["error"].clone());
    }
    assert_eq!(errors[0], errors[1]);
    tools.len()
}

async fn reject_invalid_history(client: &reqwest::Client, api: &str, token: &str) {
    for arguments in [
        json!({"source":"plex","userId":"foreign"}),
        json!({"source":"plex","serverWide":true}),
        json!({"source":"plex","pages":5}),
        json!({"source":"plex","page":200001}),
        json!({"source":"plex","after":"2026-02-30"}),
        json!({"source":"plex","query":"fixture\ncontrol"}),
    ] {
        let params = json!({"name":"vision_watch_history","arguments":arguments});
        let rest = client
            .post(format!("{api}/tools/call"))
            .bearer_auth(token)
            .json(&params)
            .send()
            .await
            .unwrap();
        assert_eq!(rest.status(), StatusCode::BAD_REQUEST);
        let rpc = json!({"jsonrpc":"2.0","id":11,"method":"tools/call","params":params});
        let response: Value = client
            .post(format!("{api}/mcp"))
            .bearer_auth(token)
            .json(&rpc)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(response["error"]["code"], -32602);
        assert!(response.get("result").is_none());
    }
}

async fn check_global_scope(client: &reqwest::Client, api: &str, token: &str, personal: bool) {
    let name = "vision_unwatched_media";
    let rest: Value = client
        .get(format!("{api}/tools"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tools = rest["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == name));
    let visible = tools.iter().any(|t| t["name"] == "vision_watch_history");
    assert_eq!(visible, personal);
    for mode in [
        "unwatched",
        "all",
        "watched",
        "othersNotMe",
        "onlyMe",
        "notMe",
    ] {
        let params = json!({"name":name,"arguments":{"mode":mode}});
        let rpc: Value = client
            .post(format!("{api}/mcp"))
            .bearer_auth(token)
            .json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":params}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let response = client
            .post(format!("{api}/tools/call"))
            .bearer_auth(token)
            .json(&params)
            .send()
            .await
            .unwrap();
        if personal || matches!(mode, "unwatched" | "all" | "watched") {
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(response.json::<Value>().await.unwrap(), rpc["result"]);
            assert!(!rpc.to_string().contains(token));
        } else {
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
            assert_eq!(rpc["error"]["code"], -32602);
        }
    }
    for arguments in [
        json!({"mode":"notMe","mostPopular":true}),
        json!({"mode":"notMe","inactiveSince":100}),
        json!({"mode":"all","accountId":5}),
        json!({"mode":"all","refresh":true,"advance":false}),
    ] {
        let params = json!({"name":name,"arguments":arguments});
        let rpc: Value = client
            .post(format!("{api}/mcp"))
            .bearer_auth(token)
            .json(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":params}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let response = client
            .post(format!("{api}/tools/call"))
            .bearer_auth(token)
            .json(&params)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(rpc["error"]["code"], -32602);
        assert!(rpc.get("result").is_none());
    }
}
