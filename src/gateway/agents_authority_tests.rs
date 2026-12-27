//! Exercise cancellation and revocation across actual isolated HTTP dispatch.
use super::*;
use crate::gateway::test_tools;
use axum::{routing::post, Router};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use tokio::sync::Notify;

#[tokio::test]
async fn revoked_or_interrupted_advice_never_dispatches_again() {
    let calls = Arc::new(AtomicUsize::new(0));
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let fixture_calls = calls.clone();
    let fixture_entered = entered.clone();
    let fixture_release = release.clone();
    let fixture = Router::new().route(
        "/api/chat",
        post(move |Json(body): Json<Value>| {
            let calls = fixture_calls.clone();
            let entered = fixture_entered.clone();
            let release = fixture_release.clone();
            async move {
                assert_eq!(
                    body["messages"],
                    json!([{"role":"user","content":Task::Advisory(Topic::Av1Compatibility).prompt()}])
                );
                calls.fetch_add(1, Ordering::SeqCst);
                entered.notify_one();
                release.notified().await;
                Json(json!({"model":body["model"],"done":true,"done_reason":"stop",
                    "message":{"role":"assistant","content":"Public advice."},"eval_count":8}))
            }
        }),
    );
    let (endpoint, upstream) = crate::router_tests::test_server(fixture).await;
    let dir = std::env::temp_dir().join(format!(
        "vision-agent-revocation-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    tokio::fs::create_dir(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let registry: Registry = serde_json::from_value(json!({"models":[
        {"id":"first","origin":endpoint,"model":"example:small",
         "advisoryTopics":["av1Compatibility"],"delegatedAdvisory":true},
        {"id":"second","origin":endpoint,"model":"example:large",
         "advisoryTopics":["av1Compatibility"],"delegatedAdvisory":true}
    ]}))
    .unwrap();
    let registry = registry.validated(c.network_policy).unwrap();
    *c.gateway.agents.registry.write().await = registry.clone();
    let token = format!("agw_{}", "a".repeat(64));
    let key = test_tools::key("allowed", &token, "public_advisory");
    test_tools::configure(&c, vec![key.clone()]).await;
    let credential = auth::GrantedCredential::for_test(&token);
    let origin = auth::GrantedOrigin("allowed".into());
    let body = json!({"requestId":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "topic":"av1Compatibility","assistantAttestsUserConfirmation":true,"compare":true});

    let first = tokio::spawn({
        let c = c.clone();
        let credential = credential.clone();
        let origin = origin.clone();
        let body = body.clone();
        async move { delegate(&c, &origin, &credential, body).await }
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), entered.notified())
        .await
        .unwrap();
    test_tools::configure(&c, vec![]).await;
    release.notify_one();
    assert!(first.await.unwrap().is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // Regranting the same key cannot replay the already reserved request.
    test_tools::configure(&c, vec![key.clone()]).await;
    assert!(delegate(&c, &origin, &credential, body.clone())
        .await
        .is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let mut interrupted = body;
    interrupted["requestId"] = json!("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    let second = tokio::spawn({
        let c = c.clone();
        let credential = credential.clone();
        let origin = origin.clone();
        let interrupted = interrupted.clone();
        async move { delegate(&c, &origin, &credential, interrupted).await }
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), entered.notified())
        .await
        .unwrap();
    second.abort();
    assert!(matches!(second.await, Err(error) if error.is_cancelled()));
    release.notify_one();
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    // Fresh process state over the same persisted owner directory.
    let restarted = crate::router_tests::test_state(&dir);
    *restarted.gateway.agents.registry.write().await = registry;
    test_tools::configure(&restarted, vec![key]).await;
    assert!(delegate(&restarted, &origin, &credential, interrupted)
        .await
        .is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    upstream.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
