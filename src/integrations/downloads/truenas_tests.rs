use super::*;
use tokio_tungstenite::tungstenite::protocol::Role;

fn fixture() -> Connection {
    Connection {
        url: "https://nas".into(),
        username: "reader".into(),
        api_key: "test-only".into(),
    }
}

#[test]
fn rejects_plaintext_and_unusable_capacity() {
    let mut input = fixture();
    assert!(valid(&input));
    input.url = "http://nas".into();
    assert!(!valid(&input));
    for data in [
        json!([]),
        json!([{"size":0,"free":0}]),
        json!([{"size":1,"free":2}]),
        json!([{"size":100,"free":null}]),
        json!([{"size":100,"free":1},{"size":false}]),
        json!([{"size":MAX_SAFE_INTEGER+1,"free":1}]),
    ] {
        assert!(project(&data).is_none());
    }
    let many = vec![json!({"size":100,"free":0}); MAX_POOLS + 1];
    assert!(project(&json!(many)).is_none());
}

async fn mock(auth: Value) -> Option<Value> {
    let (a, b) = tokio::io::duplex(8192);
    let mut client = WebSocketStream::from_raw_socket(a, Role::Client, None).await;
    let mut server = WebSocketStream::from_raw_socket(b, Role::Server, None).await;
    let provider = tokio::spawn(async move {
        let first = server.next().await.unwrap().unwrap().into_text().unwrap();
        let login: Value = serde_json::from_str(&first).unwrap();
        assert_eq!(login["method"], "auth.login_ex");
        assert_eq!(login["params"][0]["mechanism"], "API_KEY_PLAIN");
        assert_eq!(login["params"][0]["login_options"]["user_info"], false);
        server.send(Message::text(auth.to_string())).await.unwrap();
        if let Some(Ok(Message::Text(second))) = server.next().await {
            let query: Value = serde_json::from_str(&second).unwrap();
            assert_eq!(auth["id"], 1);
            assert_eq!(auth["result"]["response_type"], "SUCCESS");
            assert_eq!(query["method"], "pool.query");
            assert_eq!(
                query["params"],
                json!([[],{"select":["size","free"],"limit":129}])
            );
            let pool = json!({"size":10,"free":0,"name":"private"});
            let reply = json!({"jsonrpc":"2.0","id":2,"result":[pool]});
            server.send(Message::text(reply.to_string())).await.unwrap();
        }
    });
    let result = exchange(&mut client, &fixture()).await;
    drop(client);
    provider.await.unwrap();
    result
}

#[tokio::test]
async fn pool_read_requires_matching_authenticated_session_and_redacts_names() {
    let ok = json!({"jsonrpc":"2.0","id":1,"result":{"response_type":"SUCCESS"}});
    let report = mock(ok.clone()).await.unwrap();
    assert_eq!(report["data"], json!([{"size":10,"free":0}]));
    let mut mismatch = ok;
    mismatch["id"] = json!(2);
    assert!(mock(mismatch).await.is_none());
    let denied = json!({"jsonrpc":"2.0","id":1,"result":{"response_type":"AUTH_ERR"}});
    assert_eq!(mock(denied).await.unwrap()["state"], "denied");
}
