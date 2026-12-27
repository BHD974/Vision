use super::*;
use reqwest::{Client, RequestBuilder};

fn post(client: &Client, url: &str, token: &str) -> RequestBuilder {
    client
        .post(url)
        .bearer_auth(token)
        .header(header::ACCEPT, "application/json, text/event-stream")
}

async fn rpc(request: RequestBuilder, body: Value) -> Value {
    let reply = request.json(&body).send().await.unwrap();
    assert_eq!(reply.status(), StatusCode::OK);
    assert!(!reply.headers().contains_key("mcp-session-id"));
    reply.json().await.unwrap()
}

fn initialize(id: &str, version: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":"initialize","params":{
        "protocolVersion":version,"capabilities":{},
        "clientInfo":{"name":"Fixture","version":"1"}
    }})
}

/// Exercises the authenticated stateless transport through the application router.
pub(super) async fn check(client: &Client, url: &str, token: &str) {
    let request = || post(client, url, token);
    let other = Client::new();
    let (legacy, current) = tokio::join!(
        rpc(request(), initialize("legacy", "2025-03-26")),
        rpc(
            post(&other, url, token),
            initialize("current", "2025-06-18")
        )
    );
    for (reply, id, revision) in [
        (legacy, "legacy", "2025-03-26"),
        (current, "current", "2025-06-18"),
    ] {
        assert_eq!(reply["id"], id);
        assert_eq!(reply["result"]["protocolVersion"], revision);
        assert_eq!(reply["result"]["capabilities"], json!({"tools":{}}));
        assert!(!reply.to_string().contains(token));
    }
    let bad = rpc(request(), initialize("invalid", "2025-02-29")).await;
    assert_eq!(bad["error"]["code"], -32602);
    for value in [json!(""), json!("  "), json!("bad\nname"), json!(42)] {
        let mut init = initialize("bad-client", "2025-11-25");
        init["params"]["clientInfo"]["name"] = value;
        let reply = rpc(request(), init).await;
        assert_eq!(reply["error"]["code"], -32602);
        assert!(reply.get("result").is_none());
    }
    check_headers(client, url, token).await;
    check_discovery(client, url, token).await;
}

async fn check_headers(client: &Client, url: &str, token: &str) {
    let request = || post(client, url, token);
    let ping = json!({"jsonrpc":"2.0","id":"probe","method":"ping"});
    let stream = client
        .get(url)
        .bearer_auth(token)
        .header(header::ACCEPT, "text/event-stream")
        .send()
        .await
        .unwrap();
    assert_eq!(stream.status(), StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(stream.headers()[header::ALLOW], "POST");
    let stream_only = client
        .post(url)
        .bearer_auth(token)
        .header(header::ACCEPT, "text/event-stream")
        .json(&ping)
        .send()
        .await
        .unwrap();
    assert_eq!(stream_only.status(), StatusCode::NOT_ACCEPTABLE);
    let key = "mcp-protocol-version";
    for (builder, expected) in [
        (client.post(url), StatusCode::UNAUTHORIZED),
        (post(client, url, "invalid"), StatusCode::UNAUTHORIZED),
        (request().header(key, "2099-01-01"), StatusCode::BAD_REQUEST),
    ] {
        let reply = builder.json(&ping).send().await.unwrap();
        assert_eq!(reply.status(), expected);
    }
    let modern = || request().header(key, "2025-06-18");
    let latest = || request().header(key, "2025-11-25");
    let handshake = rpc(request(), initialize("latest", "2025-11-25")).await;
    assert_eq!(handshake["result"]["protocolVersion"], "2025-11-25");
    let list = json!({"jsonrpc":"2.0","id":11,"method":"tools/list"});
    let previous = rpc(modern(), list.clone()).await;
    let catalog = rpc(latest(), list).await;
    assert_eq!(catalog["result"], previous["result"]);
    assert!(catalog["result"]["tools"].is_array());
    let call = json!({"jsonrpc":"2.0","id":12,"method":"tools/call",
        "params":{"name":"vision_status"}});
    let status = rpc(latest(), call).await;
    let denied = json!({"jsonrpc":"2.0","id":13,"method":"tools/call",
        "params":{"name":"vision_watch_history"}});
    let forbidden = rpc(latest(), denied).await;
    assert_eq!(forbidden["error"]["code"], -32602);
    let incompatible = json!({"jsonrpc":"2.0","id":14,"method":"tools/list",
        "params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}});
    let rejected = request().json(&incompatible).send().await.unwrap();
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
    assert_eq!(status["result"]["isError"], false);
    let reply = rpc(request().header(key, "2025-03-26"), ping).await;
    assert_eq!(reply["id"], "probe");
    assert_eq!(reply["result"], json!({}));
    let malformed = request()
        .header(header::CONTENT_TYPE, "application/json")
        .body("{")
        .send()
        .await
        .unwrap();
    assert_eq!(malformed.status(), StatusCode::BAD_REQUEST);
    let error = malformed.json::<Value>().await.unwrap();
    assert_eq!(error["error"]["code"], -32700);
    assert!(error["id"].is_null());
    let plain = request().body("{}").send().await.unwrap();
    assert_eq!(plain.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

async fn check_discovery(client: &Client, url: &str, token: &str) {
    let request = || post(client, url, token);
    let notification = request()
        .json(&json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}))
        .send()
        .await
        .unwrap();
    assert_eq!(notification.status(), StatusCode::ACCEPTED);
    assert!(notification.bytes().await.unwrap().is_empty());
    for (method, id, params, code) in [
        ("resources/list", json!(1), json!({}), -32601),
        ("resources/templates/list", json!(2), json!({}), -32601),
        ("tools/list", json!(3), json!({"cursor":"unknown"}), -32602),
        ("tools/list", json!(4), json!({"_meta":[]}), -32602),
        ("tools/call", json!(5), json!({"name":""}), -32602),
        ("ping", json!(1.5), json!({}), -32600),
    ] {
        let body = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        let reply = rpc(request(), body).await;
        assert_eq!(reply["error"]["code"], code);
    }
    for body in [
        json!({"jsonrpc":"2.0","id":40,"method":"ping","result":{}}),
        json!({"jsonrpc":"2.0","id":41,"method":"tools/list","error":null}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized","params":{"_meta":[]}}),
    ] {
        let reply = rpc(request(), body).await;
        assert_eq!(reply["error"]["code"], -32600);
        assert!(reply.get("result").is_none());
    }
    let fresh = Client::new();
    let list = json!({"jsonrpc":"2.0","id":4,"method":"tools/list"});
    let reply = rpc(post(&fresh, url, token), list).await;
    assert!(reply["result"].get("nextCursor").is_none());
    let tools = reply["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "vision_status"));
    assert!(!tools.iter().any(|t| t["name"] == "vision_watch_history"));
    let call = json!({"jsonrpc":"2.0","id":5,"method":"tools/call",
        "params":{"name":"vision_status","arguments":{}}});
    let status = rpc(post(&fresh, url, token), call).await;
    assert_eq!(status["result"]["isError"], false);
    assert!(!status.to_string().contains(token));
}

/// The admin snapshot must not turn a counterproposal into a successful handshake.
pub(super) async fn check_diagnostics(request: RequestBuilder, token: &str) {
    let report: Value = request.send().await.unwrap().json().await.unwrap();
    let mcp = &report["mcp"];
    let revisions = json!(["2025-11-25", "2025-06-18", "2025-03-26"]);
    assert_eq!(mcp["supported"], revisions);
    let attempts = mcp["attempts"].as_array().unwrap();
    assert_eq!(attempts.len(), 1);
    let entry = &attempts[0];
    assert_eq!(entry["outcome"], "proposed");
    assert_eq!(entry["requested"], "2030-01-01");
    assert_eq!(entry["offered"], "2025-11-25");
    assert!(entry["matchedAt"].is_number());
    assert!(entry["client"].is_null());
    assert!(entry["tools"].as_u64().unwrap() > 0);
    assert!(!report.to_string().contains(token));
}
