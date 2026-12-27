use super::*;

fn fixture_reply() -> Value {
    json!({"model":"example:small","done":true,"done_reason":"stop",
        "message":{"role":"assistant","content":"VISION_READY"},"eval_count":4})
}

#[test]
fn rejects_public_origins_cloud_tags_and_unbound_replies() {
    let policy = NetworkPolicy::Production;
    for (origin, model) in [
        ("https://example.com/", "example:small"),
        ("http://127.0.0.1:11434/", "example:small"),
        ("http://ollama:11434/api/chat", "example:small"),
        ("http://user:secret@ollama:11434/", "example:small"),
        ("http://ollama:11434/", "example:cloud"),
        ("http://ollama:11434/", "example"),
        ("http://ollama:11434/", "example:bad name"),
    ] {
        assert!(LocalModel::new(origin.into(), model.into(), policy).is_none());
    }
    let model = LocalModel::new(
        "http://ollama:11434/".into(),
        "example:small".into(),
        policy,
    )
    .unwrap();
    assert!(model.evidence(&fixture_reply(), Task::Probe).is_ok());
    for (field, value) in [
        ("model", json!("other:small")),
        ("done", json!(false)),
        ("done_reason", json!("length")),
        ("eval_count", json!(65)),
        ("message", json!({"role":"assistant","content":"secret"})),
        (
            "message",
            json!({"role":"assistant","content":"VISION_READY","tool_calls":[{}]}),
        ),
    ] {
        let mut reply = fixture_reply();
        reply[field] = value;
        assert!(model.evidence(&reply, Task::Probe).is_err());
    }
}

#[tokio::test]
async fn actual_http_probe_uses_fixed_request_and_refuses_oversized_reply() {
    use axum::{routing::post, Router};
    let app = Router::new().route(
        "/api/chat",
        post(|Json(body): Json<Value>| async move {
            assert_eq!(body["model"], "example:small");
            assert_eq!(body["stream"], false);
            assert_eq!(body["options"]["num_predict"], MAX_TOKENS);
            assert_eq!(body["messages"].as_array().unwrap().len(), 1);
            assert!(body.get("tools").is_none());
            Json(fixture_reply())
        }),
    );
    let (base, task) = crate::router_tests::test_server(app).await;
    let policy = NetworkPolicy::LoopbackTest;
    let model = LocalModel::new(base, "example:small".into(), policy).unwrap();
    let result = model.call(policy, Task::Probe).await.unwrap();
    assert_eq!(result["syntheticProbeVerified"], true);
    assert_eq!(result["modelIdentityVerified"], false);
    assert_eq!(result["privateContextSent"], false);
    assert!(!result.to_string().contains(MARKER));
    task.abort();

    let app = Router::new().route("/api/chat", post(|| async { "x".repeat(MAX_REPLY + 1) }));
    let (base, task) = crate::router_tests::test_server(app).await;
    let model = LocalModel::new(base, "example:small".into(), policy).unwrap();
    assert!(model.call(policy, Task::Probe).await.is_err());
    task.abort();
}

// The protected route must refuse bootstrap/anonymous access and unconfirmed or
// caller-selected network targets before consulting the deployment configuration.
#[tokio::test]
async fn administrator_probe_rejects_unconfirmed_and_untrusted_requests() {
    let c = crate::router_tests::test_state(std::path::Path::new("/unused-test-config"));
    let payload = format!("1.{}", crate::security::session::now() + 3600);
    let signature =
        crate::security::session::sign(c.access_token.as_deref().unwrap(), &payload).unwrap();
    let cookie = format!("arr_session={payload}.{signature}");
    let (base, task) = crate::router_tests::test_server(crate::app::build_router(c)).await;
    let client = reqwest::Client::new();
    let url = format!("{base}/api/settings/gateway/agents/probe");
    for (origin, body, authenticated, expected) in [
        (
            base.as_str(),
            json!({"confirm":true,"revision":"fixture"}),
            false,
            StatusCode::UNAUTHORIZED,
        ),
        (
            "https://example.invalid",
            json!({"confirm":true,"revision":"fixture"}),
            true,
            StatusCode::FORBIDDEN,
        ),
        (
            base.as_str(),
            json!({"confirm":false,"revision":"fixture"}),
            true,
            StatusCode::BAD_REQUEST,
        ),
        (
            base.as_str(),
            json!({"confirm":true,"revision":"fixture","origin":"http://other/"}),
            true,
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        let mut request = client.post(&url).header("origin", origin).json(&body);
        if authenticated {
            request = request.header("cookie", &cookie);
        }
        assert_eq!(request.send().await.unwrap().status(), expected);
    }
    task.abort();
}

#[tokio::test]
async fn registry_persists_exact_selection_and_empty_override() {
    let registry: Registry = serde_json::from_value(json!({"models":[
        {"id":"small","origin":"http://ollama:11434/","model":"example:small"},
        {"id":"large","origin":"http://ollama:11434/","model":"example:large"}
    ]}))
    .unwrap();
    let registry = registry.validated(NetworkPolicy::Production).unwrap();
    assert!(registry.select(None).is_none());
    assert!(registry.select(Some("unknown")).is_none());
    assert_eq!(
        registry.select(Some("large")).unwrap().1.model,
        "example:large"
    );
    let dir = std::env::temp_dir().join(format!(
        "vision-agent-registry-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    tokio::fs::create_dir(&dir).await.unwrap();
    let file = dir.join("agent-models.enc");
    let token = "test-registry-token-at-least-32-characters";
    assert!(Registry::load(&file, token).await.unwrap().is_none());
    registry.persist(&file, token).await.unwrap();
    let bytes = tokio::fs::read(&file).await.unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("example:large"));
    assert!(Registry::load(&file, "wrong-token").await.is_err());
    let restored = Registry::load(&file, token).await.unwrap().unwrap();
    assert_eq!(restored.public(false), registry.public(false));
    Registry::default().persist(&file, token).await.unwrap();
    let empty = Registry::load(&file, token).await.unwrap().unwrap();
    assert!(empty.select(None).is_none());
    assert_eq!(empty.public(false)["configured"], false);
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[test]
fn registry_rejects_duplicate_ids_targets_and_credential_fields() {
    let entry = json!({"id":"local","origin":"http://ollama:11434/","model":"example:small"});
    let duplicate: Registry =
        serde_json::from_value(json!({"models":[entry.clone(),entry.clone()]})).unwrap();
    assert!(duplicate.validated(NetworkPolicy::Production).is_none());
    let mut other = entry.clone();
    other["id"] = json!("other");
    let duplicate: Registry =
        serde_json::from_value(json!({"models":[entry.clone(),other]})).unwrap();
    assert!(duplicate.validated(NetworkPolicy::Production).is_none());
    let mut secret = entry;
    secret["apiKey"] = json!("secret");
    let registry: Registry = serde_json::from_value(json!({"models":[secret]})).unwrap();
    assert!(registry.validated(NetworkPolicy::Production).is_none());
}

#[test]
fn remote_registry_is_explicit_and_never_exposes_provider_key() {
    let entry = json!({"id":"nemotron","adapter":"nvidia",
        "origin":"https://integrate.api.nvidia.com/","model":"nvidia/example",
        "apiKey":"test-only-provider-key"});
    let registry: Registry = serde_json::from_value(json!({"models":[entry.clone()]})).unwrap();
    let registry = registry.validated(NetworkPolicy::Production).unwrap();
    let public = registry.public(false);
    assert_eq!(public["models"][0]["adapter"], "nvidia");
    assert_eq!(public["models"][0]["credentialConfigured"], true);
    assert!(!public.to_string().contains("test-only-provider-key"));
    assert_eq!(registry.select(None).unwrap().1.adapter(), "nvidia");
    let mut invalid = entry;
    invalid["origin"] = json!("https://example.com/");
    let registry: Registry = serde_json::from_value(json!({"models":[invalid]})).unwrap();
    assert!(registry.validated(NetworkPolicy::Production).is_none());
}

#[tokio::test]
async fn registry_edit_preserves_exact_key_and_rejects_stale_revision() {
    let dir = std::env::temp_dir().join(format!(
        "vision-agent-edit-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    tokio::fs::create_dir(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let payload = format!("1.{}", crate::security::session::now() + 3600);
    let signature =
        crate::security::session::sign(c.access_token.as_deref().unwrap(), &payload).unwrap();
    let cookie = format!("arr_session={payload}.{signature}");
    let (base, task) = crate::router_tests::test_server(crate::app::build_router(c.clone())).await;
    let client = reqwest::Client::new();
    let url = format!("{base}/api/settings/gateway/agents");
    let initial: Value = client
        .get(&url)
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let mut entry = json!({"id":"remote","adapter":"nvidia",
        "origin":"https://integrate.api.nvidia.com/","model":"nvidia/example",
        "apiKey":"test-only-provider-key"});
    let save = |body: Value| {
        client
            .post(&url)
            .header("origin", &base)
            .header("cookie", &cookie)
            .json(&body)
            .send()
    };
    let created = save(json!({"revision":initial["revision"],"models":[entry.clone()]}))
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::OK);
    let created: Value = created.json().await.unwrap();
    assert!(!created.to_string().contains("test-only-provider-key"));
    entry.as_object_mut().unwrap().remove("apiKey");
    entry["advisoryTopics"] = json!(["av1Compatibility"]);
    let update = json!({"revision":created["revision"],"models":[entry.clone()]});
    let changed = save(update.clone()).await.unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    let changed: Value = changed.json().await.unwrap();
    assert_ne!(changed["revision"], created["revision"]);
    assert_eq!(changed["models"][0]["credentialConfigured"], true);
    assert_eq!(save(update).await.unwrap().status(), StatusCode::CONFLICT);
    entry["model"] = json!("nvidia/other");
    let invalid = json!({"revision":changed["revision"],"models":[entry.clone()]});
    assert_eq!(
        save(invalid).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    entry["apiKey"] = json!("replacement-test-provider-key");
    let replaced = save(json!({"revision":changed["revision"],"models":[entry]}))
        .await
        .unwrap();
    assert_eq!(replaced.status(), StatusCode::OK);
    let replaced: Value = replaced.json().await.unwrap();
    assert!(!replaced
        .to_string()
        .contains("replacement-test-provider-key"));
    let persisted = Registry::load(&c.gateway.agents.file, c.access_token.as_deref().unwrap())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        persisted
            .editable(c.access_token.as_deref().unwrap(), false)
            .unwrap(),
        replaced
    );
    let cleared = save(json!({"revision":replaced["revision"],"models":[]}))
        .await
        .unwrap();
    assert_eq!(cleared.status(), StatusCode::OK);
    assert_eq!(cleared.json::<Value>().await.unwrap()["models"], json!([]));
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
