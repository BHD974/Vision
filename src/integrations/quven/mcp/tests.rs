use super::*;
use crate::security::crypto::{decrypt_typed, encrypt_typed};

#[test]
fn denies_untrusted_tools_and_never_promises_execution() {
    let payload = json!({"tools":[
        {"name":"search_titles","inputSchema":{"type":"object"}},
        {"name":"add_to_watchlist","inputSchema":{"type":"object"}},
        {"name":"delete_file"},
        {"name":"get_watchlist"}
    ]});
    let allowed = project_tools(&payload).unwrap();
    assert_eq!(allowed["tools"], json!(["search_titles", "get_watchlist"]));
    assert_eq!(allowed["blockedTools"], 2);
    assert_eq!(allowed["executionAllowed"], false);
    assert!(project_tools(&json!({"tools":[],"nextCursor":"next"})).is_err());
}

#[test]
fn only_accepts_exact_secret_free_mcp_endpoints() {
    let mut s = McpSettings {
        api_key: "qva_test-only-profile-key-123456".into(),
        url: "http://192.168.50.10:5181/mcp".into(),
        enabled: true,
        tools: Vec::new(),
    };
    assert!(s.validate().is_ok());
    assert_eq!(s.origin().unwrap(), "http://192.168.50.10:5181/");
    for url in [
        "",
        "http://192.168.50.10:5181/",
        "http://192.168.50.10:5181/mcp/mcp",
        "http://user:pass@192.168.50.10:5181/mcp",
        "http://192.168.50.10:5181/mcp?token=abc",
    ] {
        s.url = url.into();
        assert!(s.validate().is_err(), "{url}");
    }
    let legacy: McpSettings = serde_json::from_value(json!({
        "apiKey":"qva_test-only-profile-key-123456","enabled":true
    }))
    .unwrap();
    assert!(legacy.url.is_empty());
    assert!(legacy.validate().is_err());
}

#[test]
fn stream_parser_finds_response_by_id_without_waiting_for_eof() {
    let event =
        b"event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[]}}\n\n";
    assert!(has_sse_message(event, 2));
    assert!(!has_sse_message(event, 3));
    assert!(parse_reply("text/event-stream", event, 2).is_ok());
}

#[tokio::test]
async fn uses_bearer_auth_at_the_exact_mcp_path_and_rejects_bad_keys() {
    let app = axum::Router::new().route(
        "/mcp",
        axum::routing::post(
            |headers: axum::http::HeaderMap, Json(input): Json<Value>| async move {
                let allowed = headers
                    .get(header::AUTHORIZATION)
                    .and_then(|header| header.to_str().ok())
                    == Some("Bearer qva_validtoken12345678");
                if !allowed {
                    return (StatusCode::UNAUTHORIZED, Json(json!({"error":"denied"})));
                }
                (
                    StatusCode::OK,
                    Json(json!({
                        "jsonrpc":"2.0", "id":input["id"], "result":{"tools":[]}
                    })),
                )
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let input = json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}});
    let url = format!("http://{address}/mcp");
    let good = HeaderValue::from_static("Bearer qva_validtoken12345678");
    assert!(exchange(&client, &url, &good, None, None, input.clone())
        .await
        .is_ok());
    let bad = HeaderValue::from_static("Bearer qva_wrongtoken123456");
    assert!(exchange(&client, &url, &bad, None, None, input.clone())
        .await
        .is_err());
    assert!(
        exchange(&client, &format!("{url}/mcp"), &good, None, None, input)
            .await
            .is_err()
    );
    server.abort();
}

#[test]
fn preserves_separate_encrypted_profile_key() {
    let settings = McpSettings {
        api_key: "qva_test-only-profile-key-123456".to_owned(),
        url: "http://192.168.50.10:5181/mcp".to_owned(),
        enabled: false,
        tools: Vec::new(),
    };
    settings.validate().unwrap();
    let secret = "test-admin-secret-long-enough-123456";
    let encrypted = encrypt_typed(&settings, secret, b"quven-mcp-settings").unwrap();
    assert!(!String::from_utf8_lossy(&encrypted).contains(&settings.api_key));
    let stored: McpSettings = decrypt_typed(&encrypted, secret, b"quven-mcp-settings").unwrap();
    assert!(!stored.enabled);
    let wrong: Option<McpSettings> = decrypt_typed(&encrypted, secret, b"lastfm-settings");
    assert!(wrong.is_none());
    assert!(McpSettings {
        api_key: "qvn_other-service-key".to_owned(),
        url: "http://192.168.50.10:5181/mcp".to_owned(),
        enabled: true,
        tools: Vec::new()
    }
    .validate()
    .is_err());
}
