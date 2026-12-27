use super::*;

#[test]
fn caller_cannot_supply_prompt_or_override_privacy() {
    for body in [
        json!({"confirm":true,"revision":"fixture","requestId":"00000000000000000000000000000001","topic":"personalHistory"}),
        json!({"confirm":true,"revision":"fixture","requestId":"00000000000000000000000000000001","topic":"av1Compatibility","prompt":"private"}),
        json!({"confirm":true,"revision":"fixture","requestId":"00000000000000000000000000000001","topic":"mediaMetadata","context":{"history":"private"}}),
        json!({"confirm":true,"revision":"fixture","requestId":"00000000000000000000000000000001","topic":"mediaMetadata","classification":"public"}),
    ] {
        assert!(serde_json::from_value::<Request>(body).is_err());
    }
}

#[test]
fn advisory_selection_is_opt_in_ordered_and_never_uses_ineligible_model() {
    let registry: Registry = serde_json::from_value(json!({"models":[
        {"id":"local","origin":"http://ollama:11434/","model":"example:small"},
        {"id":"remote","adapter":"nvidia","origin":nvidia::ORIGIN,
         "model":"nvidia/example","apiKey":"test-only-provider-key",
         "advisoryTopics":["av1Compatibility"]},
        {"id":"other","origin":"http://ollama:11434/","model":"example:large",
         "advisoryTopics":["av1Compatibility","mediaMetadata"]}
    ]}))
    .unwrap();
    let registry = registry.validated(NetworkPolicy::Production).unwrap();
    let topic = Topic::Av1Compatibility;
    assert_eq!(registry.select_advisory(topic, None).unwrap().0, "remote");
    assert!(registry.select_advisory(topic, Some("local")).is_none());
    assert_eq!(
        registry.select_advisory(topic, Some("other")).unwrap().0,
        "other"
    );
    assert_eq!(
        registry
            .select_advisory(Topic::MediaMetadata, None)
            .unwrap()
            .0,
        "other"
    );
    assert!(registry
        .select_advisory(Topic::MediaMetadata, Some("remote"))
        .is_none());
}

#[test]
fn comparison_admission_and_text_agreement_are_exact() {
    let registry: Registry = serde_json::from_value(json!({"models":[
        {"id":"first","origin":"http://ollama:11434/","model":"example:small",
         "advisoryTopics":["av1Compatibility"]},
        {"id":"second","origin":"http://ollama:11434/","model":"example:large",
         "advisoryTopics":["av1Compatibility"]},
        {"id":"ineligible","origin":"http://ollama:11434/","model":"example:other"}
    ]}))
    .unwrap();
    let registry = registry.validated(NetworkPolicy::Production).unwrap();
    for ids in [
        json!([]),
        json!(["first"]),
        json!(["first", "first"]),
        json!(["first", "missing"]),
        json!(["first", "ineligible"]),
        json!(["first", "second", "ineligible"]),
    ] {
        let input: Request = serde_json::from_value(json!({
            "confirm":true,"revision":"fixture","requestId":"00000000000000000000000000000001","topic":"av1Compatibility","modelIds":ids
        }))
        .unwrap();
        assert!(input.targets(&registry).is_err());
    }
    let input: Request = serde_json::from_value(json!({
        "confirm":true,"revision":"fixture","requestId":"00000000000000000000000000000001","topic":"av1Compatibility","modelIds":["second","first"]
    }))
    .unwrap();
    let targets = input.targets(&registry).unwrap();
    assert_eq!(targets[0].0, "second");
    assert_eq!(targets[1].0, "first");
    let topic = Topic::Av1Compatibility;
    let same = compare(topic, vec![json!({"advice":"a"}), json!({"advice":"a"})]);
    assert_eq!(same["textAgreement"], "identicalText");
    assert_eq!(same["semanticAgreementVerified"], false);
    let different = compare(topic, vec![json!({"advice":"a"}), json!({"advice":"b"})]);
    assert_eq!(different["textAgreement"], "differentText");
    let partial = compare(topic, vec![json!({"advice":"a"}), json!({})]);
    assert_eq!(partial["textAgreement"], "insufficientEvidence");
    assert_eq!(partial["completed"], 1);
}

#[tokio::test]
async fn delegated_advice_requires_current_separate_scope_and_closed_input() {
    use crate::gateway::test_tools;
    use axum::{routing::post, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = std::sync::Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let fixture = Router::new().route(
        "/api/chat",
        post(move |Json(body): Json<Value>| {
            let observed = observed.clone();
            async move {
                assert_eq!(
                    body["messages"],
                    json!([{"role":"user","content":Task::Advisory(Topic::Av1Compatibility).prompt()}])
                );
                observed.fetch_add(1, Ordering::SeqCst);
                assert_ne!(body["model"], "example:other");
                Json(json!({"model":body["model"],"done":true,"done_reason":"stop",
                    "message":{"role":"assistant","content":"Public advice."},"eval_count":8}))
            }
        }),
    );
    let (origin, upstream) = crate::router_tests::test_server(fixture).await;
    let dir = std::env::temp_dir().join(format!(
        "vision-advisory-delegation-{}-{}",
        std::process::id(),
        crate::security::session::now()
    ));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let registry: Registry = serde_json::from_value(json!({"models":[
        {"id":"administrator-only","origin":origin,"model":"example:other",
         "advisoryTopics":["av1Compatibility"]},
        {"id":"private-model-label","origin":origin,"model":"example:small",
         "advisoryTopics":["av1Compatibility"],"delegatedAdvisory":true},
        {"id":"private-second","origin":origin,"model":"example:large",
         "advisoryTopics":["av1Compatibility"],"delegatedAdvisory":true}
    ]}))
    .unwrap();
    *c.gateway.agents.registry.write().await = registry.validated(c.network_policy).unwrap();
    let allowed = format!("agw_{}", "a".repeat(64));
    let denied = format!("agw_{}", "b".repeat(64));
    test_tools::configure(
        &c,
        vec![
            test_tools::key("allowed", &allowed, "public_advisory"),
            test_tools::key("denied", &denied, "intelligence"),
        ],
    )
    .await;
    let (base, task) = crate::router_tests::test_server(crate::app::build_router(c.clone())).await;
    let client = reqwest::Client::new();
    let mut body = json!({"topic":"av1Compatibility","assistantAttestsUserConfirmation":true});
    for (index, path) in [test_tools::MCP, test_tools::REST].into_iter().enumerate() {
        body["requestId"] = json!(format!("{index:032x}"));
        let (_, refusal) = test_tools::invoke(
            &client,
            &base,
            path,
            &denied,
            "vision_public_advisory",
            body.clone(),
        )
        .await;
        assert!(refusal.get("error").is_some());
        assert_eq!(calls.load(Ordering::SeqCst), index);
        let (status, advice) = test_tools::invoke(
            &client,
            &base,
            path,
            &allowed,
            "vision_public_advisory",
            body.clone(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(advice["advice"], "Public advice.");
        assert_eq!(advice["humanConfirmationVerified"], false);
        assert_eq!(advice["privateContextSent"], false);
        assert!(advice.get("model").is_none());
        assert!(advice.get("modelId").is_none());
    }
    let (status, _) = test_tools::invoke(
        &client,
        &base,
        test_tools::MCP,
        &allowed,
        "vision_public_advisory",
        body.clone(),
    )
    .await;
    assert_ne!(status, StatusCode::OK);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let mut invalid = body.clone();
    invalid["context"] = json!("private");
    let (status, _) = test_tools::invoke(
        &client,
        &base,
        test_tools::REST,
        &allowed,
        "vision_public_advisory",
        invalid,
    )
    .await;
    assert_ne!(status, StatusCode::OK);
    let mut comparison = body.clone();
    comparison["compare"] = json!(true);
    comparison["requestId"] = json!("00000000000000000000000000000002");
    let (status, advice) = test_tools::invoke(
        &client,
        &base,
        test_tools::MCP,
        &allowed,
        "vision_public_advisory",
        comparison,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(advice["completed"], 2);
    assert_eq!(advice["contextProvenance"]["source"], "visionPublicCatalog");
    assert_eq!(advice["providerRepliesShared"], false);
    for (index, result) in advice["results"].as_array().unwrap().iter().enumerate() {
        assert_eq!(result["adviserNumber"], index + 1);
        assert!(result.get("model").is_none());
        assert!(result.get("modelId").is_none());
    }
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    let credential = auth::GrantedCredential::for_test(&allowed);
    test_tools::configure(&c, vec![]).await;
    assert!(delegate(
        &c,
        &auth::GrantedOrigin("allowed".into()),
        &credential,
        body
    )
    .await
    .is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    task.abort();
    upstream.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[test]
fn delegated_context_requires_destination_opt_in_for_every_target() {
    let registry: Registry = serde_json::from_value(json!({"models":[
        {"id":"admin","origin":"http://ollama:11434/","model":"example:small",
         "advisoryTopics":["av1Compatibility","mediaMetadata"]},
        {"id":"delegated","origin":"http://ollama:11434/","model":"example:large",
         "advisoryTopics":["av1Compatibility"],"delegatedAdvisory":true}
    ]}))
    .unwrap();
    let registry = registry.validated(NetworkPolicy::Production).unwrap();
    let targets = registry
        .delegated_targets(Topic::Av1Compatibility, false)
        .unwrap();
    assert_eq!(targets[0].0, "delegated");
    assert!(registry
        .delegated_targets(Topic::Av1Compatibility, true)
        .is_none());
    assert!(registry
        .delegated_targets(Topic::MediaMetadata, false)
        .is_none());
    let report = registry.public(false);
    assert_eq!(report["delegatedTopics"], json!(["av1Compatibility"]));
    assert_eq!(report["delegatedComparisonTopics"], json!([]));
}
