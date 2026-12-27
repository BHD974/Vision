use super::*;
use axum::{routing::get, Router};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[tokio::test]
async fn authenticated_edit_is_explicit_stale_safe_and_encrypted() {
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let entity_calls = Arc::new(AtomicUsize::new(0));
    let observed_entities = entity_calls.clone();
    let fixture = Router::new()
        .route(
            "/api/",
            get(move || {
                let observed = observed.clone();
                async move {
                    observed.fetch_add(1, Ordering::SeqCst);
                    Json(json!({"message":"API running."}))
                }
            }),
        )
        .route(
            "/api/states",
            get(move |headers: HeaderMap| {
                let observed = observed_entities.clone();
                async move {
                    assert_eq!(headers["authorization"], "Bearer synthetic-ha-token");
                    observed.fetch_add(1, Ordering::SeqCst);
                    Json(json!([
                        {"entity_id":"light.room","state":"off"},
                        {"entity_id":"sensor.temperature","state":"23.5",
                         "attributes":{"unit_of_measurement":"°C","private":"fixture-secret"}}
                    ]))
                }
            }),
        );
    let (url, upstream) = crate::router_tests::test_server(fixture).await;
    let dir = std::env::temp_dir().join(format!(
        "vision-ha-settings-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    tokio::fs::create_dir(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let token = c.access_token.as_deref().unwrap();
    let payload = format!("1.{}", crate::security::session::now() + 3600);
    let signature = crate::security::session::sign(token, &payload).unwrap();
    let cookie = format!("arr_session={payload}.{signature}");
    let (base, task) = crate::router_tests::test_server(crate::app::build_router(c.clone())).await;
    let client = reqwest::Client::new();
    let endpoint = format!("{base}/api/settings/home-assistant");
    let edit = json!({"confirm":true,"revision":INITIAL_REVISION,
        "change":{"action":"replace","url":url,"token":"synthetic-ha-token"}});
    let send = |body: Value| {
        client
            .post(&endpoint)
            .header("origin", &base)
            .header("cookie", &cookie)
            .json(&body)
            .send()
    };
    let no_origin = client.post(&endpoint).json(&edit).send().await.unwrap();
    assert_eq!(no_origin.status(), StatusCode::FORBIDDEN);
    let anonymous = client
        .post(&endpoint)
        .header("origin", &base)
        .json(&edit)
        .send()
        .await
        .unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let missing = send(json!({"confirm":true,"revision":INITIAL_REVISION}))
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let response = send(edit.clone()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let saved: Value = response.json().await.unwrap();
    assert_eq!(saved["configured"], true);
    assert!(!saved.to_string().contains("synthetic-ha-token"));
    assert_ne!(saved["revision"], INITIAL_REVISION);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let bytes = tokio::fs::read(&c.gateway.home_assistant.file)
        .await
        .unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("synthetic-ha-token"));
    let stored = crypto::decrypt_typed::<Stored>(&bytes, token, PURPOSE).unwrap();
    assert_eq!(stored.connection.unwrap().token, "synthetic-ha-token");
    assert!(crypto::decrypt_typed::<Stored>(&bytes, "wrong-token", PURPOSE).is_none());
    assert_eq!(send(edit).await.unwrap().status(), StatusCode::CONFLICT);
    let catalogue_url = format!("{endpoint}/entities");
    let list = |body: Value| {
        client
            .post(&catalogue_url)
            .header("origin", &base)
            .header("cookie", &cookie)
            .json(&body)
            .send()
    };
    let stale = list(json!({"confirm":true,"revision":INITIAL_REVISION}))
        .await
        .unwrap();
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    assert_eq!(entity_calls.load(Ordering::SeqCst), 0);
    let response = list(json!({"confirm":true,"revision":saved["revision"]}))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let result: Value = response.json().await.unwrap();
    assert_eq!(result["entities"][1]["state"], 23.5);
    assert!(!result.to_string().contains("fixture-secret"));
    assert_eq!(entity_calls.load(Ordering::SeqCst), 1);
    let preview_url = format!("{endpoint}/commands/preview");
    let preview = |revision: Value| {
        client
            .post(&preview_url)
            .header("origin", &base)
            .header("cookie", &cookie)
            .json(&json!({
                "confirm":true,"revision":revision,"entityId":"light.room","action":"turnOn"
            }))
            .send()
    };
    assert_eq!(
        preview(saved["revision"].clone()).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    let allowed = send(json!({"confirm":true,"revision":saved["revision"],
        "change":{"action":"allowLights","entityIds":["light.room"]}}))
    .await
    .unwrap();
    assert_eq!(allowed.status(), StatusCode::OK);
    let allowed: Value = allowed.json().await.unwrap();
    assert_eq!(allowed["allowedLights"], json!(["light.room"]));
    assert_ne!(allowed["revision"], saved["revision"]);
    assert_eq!(
        preview(saved["revision"].clone()).await.unwrap().status(),
        StatusCode::CONFLICT
    );
    let prepared = preview(allowed["revision"].clone()).await.unwrap();
    assert_eq!(prepared.status(), StatusCode::OK);
    let prepared: Value = prepared.json().await.unwrap();
    assert_eq!(prepared["service"], "turn_on");
    assert_eq!(prepared["dispatched"], false);
    assert_eq!(entity_calls.load(Ordering::SeqCst), 3);
    let prepare_url = format!("{endpoint}/commands/prepare");
    let response = client
        .post(&prepare_url)
        .header("origin", &base)
        .header("cookie", &cookie)
        .json(&json!({
            "confirm":true,"revision":allowed["revision"],"entityId":"light.room","action":"turnOn"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(entity_calls.load(Ordering::SeqCst), 3);
    let enabled = send(json!({"confirm":true,"revision":allowed["revision"],
        "change":{"action":"execution","enabled":true}}))
    .await
    .unwrap();
    assert_eq!(enabled.status(), StatusCode::OK);
    let enabled: Value = enabled.json().await.unwrap();
    assert_eq!(enabled["commandsEnabled"], true);
    let bytes = tokio::fs::read(&c.gateway.home_assistant.file)
        .await
        .unwrap();
    let persisted = crypto::decrypt_typed::<Stored>(&bytes, token, PURPOSE).unwrap();
    assert!(!persisted.execution_enabled);
    let ticket = client
        .post(&prepare_url)
        .header("origin", &base)
        .header("cookie", &cookie)
        .json(&json!({
            "confirm":true,"revision":enabled["revision"],"entityId":"light.room","action":"turnOn"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(ticket.status(), StatusCode::OK);
    let ticket: Value = ticket.json().await.unwrap();
    let revoked = send(json!({"confirm":true,"revision":enabled["revision"],
        "change":{"action":"allowLights","entityIds":[]}}))
    .await
    .unwrap();
    assert_eq!(revoked.status(), StatusCode::OK);
    let revoked: Value = revoked.json().await.unwrap();
    assert_eq!(revoked["commandsEnabled"], false);
    let replay = client
        .post(format!("{endpoint}/commands/execute"))
        .header("origin", &base)
        .header("cookie", &cookie)
        .json(&json!({"confirm":true,"ticket":ticket["ticket"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(replay.status(), StatusCode::CONFLICT);
    let disabled = send(json!({"confirm":true,"revision":revoked["revision"],
        "change":{"action":"disable"}}))
    .await
    .unwrap();
    assert_eq!(disabled.status(), StatusCode::OK);
    let disabled: Value = disabled.json().await.unwrap();
    assert_eq!(disabled["configured"], false);
    assert_eq!(disabled["allowedLights"], json!([]));
    let response = list(json!({"confirm":true,"revision":disabled["revision"]}))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(entity_calls.load(Ordering::SeqCst), 4);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let fresh = HomeState::new(c.gateway.home_assistant.file.clone());
    fresh.load(token).await.unwrap();
    assert!(fresh.stored.read().await.connection.is_none());
    // Simulate an older on-disk configuration after a failed or interrupted revocation.
    let legacy = json!({
        "revision":"a".repeat(32),
        "connection":{"url":"http://192.168.1.10:8123","token":"synthetic-ha-token"},
        "allowed_lights":["light.room"],"execution_enabled":true
    });
    let encrypted = crypto::encrypt_typed(&legacy, token, PURPOSE).unwrap();
    tokio::fs::write(&fresh.file, encrypted).await.unwrap();
    let restarted = HomeState::new(fresh.file.clone());
    restarted.load(token).await.unwrap();
    let loaded = restarted.stored.read().await;
    assert!(loaded.connection.is_some());
    assert_eq!(loaded.allowed_lights, vec!["light.room"]);
    assert!(!loaded.execution_enabled);
    task.abort();
    upstream.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
