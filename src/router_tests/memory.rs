//! Administrator-only edits and explicitly scoped shared memory.
use super::*;

const MEMORY: &str = "/api/settings/gateway/memory";

async fn setup(dir: &std::path::Path) -> (String, String, tokio::task::JoinHandle<()>) {
    let c = test_state(dir);
    let cookie = cookie_header(&c, 1, false, false).unwrap();
    let (base, task) = test_server(build_router(c)).await;
    (base, cookie.split(';').next().unwrap().into(), task)
}

#[tokio::test]
async fn memory_is_typed_versioned_editable_and_durable() {
    let dir = std::env::temp_dir().join(format!("memory-admin-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let (base, cookie, task) = setup(&dir).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let url = format!("{base}{MEMORY}");
    let guest = client.get(&url).send().await.unwrap();
    assert_eq!(guest.status(), StatusCode::UNAUTHORIZED);
    let edit = |body: Value| {
        client
            .post(&url)
            .header(header::COOKIE, &cookie)
            .header(header::ORIGIN, &base)
            .json(&body)
    };
    let initial = client
        .get(&url)
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(initial.headers()[header::CACHE_CONTROL], "no-store");
    let empty: Value = initial.json().await.unwrap();
    assert_eq!(empty["revision"], 0);
    for genre in ["isekai", "ecchi", "vrmmo"] {
        assert!(empty["supportedGenres"]
            .as_array()
            .unwrap()
            .contains(&json!(genre)));
    }
    assert!(empty["entry"].is_null());
    let mut body = json!({"revision":0,"entry":{
        "audioLanguage":"fr","preferredGenres":["documentary","crime","isekai","vrmmo"],
        "avoidedGenres":["horror","ecchi"],"seasonPolicy":"completeOnly"
    }});
    for (field, invalid) in [
        ("authorization", json!(true)),
        ("note", json!("fixture-secret")),
        ("audioLanguage", json!("fixture-secret")),
        ("preferredGenres", json!(["crime", "crime"])),
        ("avoidedGenres", json!(["crime"])),
        ("avoidedGenres", json!(["isekai"])),
        ("preferredGenres", json!(["vrmmo", "vrmmo"])),
        ("preferredGenres", json!(["arbitrary"])),
    ] {
        let mut bad = body.clone();
        bad["entry"][field] = invalid;
        let reply = edit(bad).send().await.unwrap();
        assert!(reply.status().is_client_error());
        assert!(!reply.text().await.unwrap().contains("fixture-secret"));
    }
    let saved = edit(body.clone()).send().await.unwrap();
    assert_eq!(saved.status(), StatusCode::OK);
    let first: Value = saved.json().await.unwrap();
    assert_eq!(first["revision"], 1);
    assert_eq!(first["provenance"], "administrator");
    assert_eq!(first["grantsAuthorization"], false);
    assert!(first["updatedAt"].as_u64().unwrap() > 0);
    let stale = edit(body.clone()).send().await.unwrap();
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    body["revision"] = json!(1);
    body["entry"]["audioLanguage"] = json!("de");
    let changed = edit(body).send().await.unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    task.abort();
    let (base, cookie, task) = setup(&dir).await;
    let url = format!("{base}{MEMORY}");
    let get = || client.get(&url).header(header::COOKIE, &cookie);
    let again: Value = get().send().await.unwrap().json().await.unwrap();
    assert_eq!(again["entry"]["preferredGenres"][2], "isekai");
    assert_eq!(again["entry"]["preferredGenres"][3], "vrmmo");
    assert_eq!(again["entry"]["avoidedGenres"][1], "ecchi");
    assert_eq!(again["entry"]["audioLanguage"], "de");
    assert_eq!(again["revision"], 2);
    let erased = client
        .post(&url)
        .header(header::COOKIE, &cookie)
        .header(header::ORIGIN, &base)
        .json(&json!({"revision":2,"entry":null}))
        .send()
        .await
        .unwrap();
    assert_eq!(erased.status(), StatusCode::OK);
    let current: Value = get().send().await.unwrap().json().await.unwrap();
    assert_eq!(current["revision"], 3);
    assert!(current["entry"].is_null());
    let path = dir.join("personal-memory.json");
    let raw = tokio::fs::read_to_string(&path).await.unwrap();
    assert!(!raw.contains("documentary"));
    tokio::fs::write(&path, r#"{"version":99}"#).await.unwrap();
    let bad = get().send().await.unwrap();
    assert!(bad.status().is_server_error());
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn memory_grant_is_read_only_and_independent_of_playback_and_actions() {
    let dir = std::env::temp_dir().join(format!("memory-grant-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let (base, cookie, task) = setup(&dir).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let post = |path: &str| {
        client
            .post(format!("{base}{path}"))
            .header(header::COOKIE, &cookie)
            .header(header::ORIGIN, &base)
    };
    let settings = post("/api/settings/gateway")
        .json(&json!({"enabled":true,"mcp_enabled":true}))
        .send()
        .await
        .unwrap();
    assert_eq!(settings.status(), StatusCode::OK);
    let mut keys = Vec::new();
    for scope in ["memory_read", "personal_history"] {
        let reply = post("/api/settings/gateway/keys")
            .json(&json!({"label":scope,"scopes":["mcp",scope]}))
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), StatusCode::OK);
        let key: Value = reply.json().await.unwrap();
        keys.push(key["key"].as_str().unwrap().to_owned());
    }
    let edit = post(MEMORY)
        .json(&json!({"revision":0,"entry":{"audioLanguage":"fr"}}))
        .send()
        .await
        .unwrap();
    assert_eq!(edit.status(), StatusCode::OK);
    for path in ["/api/gateway/v1/tools/call", "/api/gateway/v1/mcp"] {
        let rpc = path.ends_with("/mcp");
        let read = |key: &str, name: &str, args: Value| {
            let params = json!({"name":name,"arguments":args});
            let body = if rpc {
                json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":params})
            } else {
                params
            };
            client
                .post(format!("{base}{path}"))
                .bearer_auth(key)
                .header(header::ACCEPT, "application/json, text/event-stream")
                .json(&body)
        };
        let name = "vision_memory";
        let result = read(&keys[0], name, json!({})).send().await.unwrap();
        assert_eq!(result.status(), StatusCode::OK);
        let result: Value = result.json().await.unwrap();
        let data = result.get("result").unwrap_or(&result);
        let raw = data["content"][0]["text"].as_str().unwrap();
        let memory: Value = serde_json::from_str(raw).unwrap();
        assert_eq!(memory["entry"]["audioLanguage"], "fr");
        assert!(memory["supportedGenres"]
            .as_array()
            .unwrap()
            .contains(&json!("ecchi")));
        assert_eq!(memory["entry"]["preferredGenres"], json!([]));
        assert_eq!(memory["grantsAuthorization"], false);
        assert!(memory.get("identity").is_none());
        for request in [
            read(&keys[1], name, json!({})),
            read(&keys[0], name, json!({"entry":null})),
            read(&keys[0], "vision_watch_history", json!({"source":"plex"})),
        ] {
            let reply = request.send().await.unwrap();
            let status = reply.status();
            let denied: Value = reply.json().await.unwrap();
            if rpc {
                assert_eq!(denied["error"]["code"], -32602);
            } else {
                assert!(status.is_client_error());
            }
            assert!(!denied.to_string().contains("audioLanguage"));
        }
    }
    let switched = post("/api/settings/gateway/personal-identity")
        .json(&json!({"plexAccountId":17}))
        .send()
        .await
        .unwrap();
    assert_eq!(switched.status(), StatusCode::OK);
    let report = client
        .get(format!("{base}{MEMORY}"))
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    let report: Value = report.json().await.unwrap();
    assert!(report["entry"].is_null());
    assert_eq!(report["profileChanged"], true);
    let stale = post(MEMORY)
        .json(&json!({"revision":1,"profileRevision":0,"entry":null}))
        .send()
        .await
        .unwrap();
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
