use super::*;

fn approved() -> Proposal {
    serde_json::from_value(json!({
        "id":"proposal","origin":"key-1","createdAt":10,"expiresAt":30,
        "status":"approved","decidedAt":12,"portainerRecord":{"binding":"b".repeat(64)},
        "input":{"kind":"portainer_restart","title":"Test","justification":"Test",
        "consequences":"Interruption","target":{"source":"portainer",
        "externalId":2,"mediaType":format!("container:{}", "a".repeat(64))}}
    }))
    .unwrap()
}

#[test]
fn historical_pending_and_attempted_items_are_not_dispatchable() {
    let mut pending = approved();
    pending.status = ProposalStatus::Pending;
    assert_eq!(next_step(&pending, 14), "portainer_read_only");
    let mut prior = approved();
    prior.execution_attempted_at = Some(13);
    assert_eq!(next_step(&prior, 14), "investigate_unknown_outcome");
    assert!(!can_evict(&prior, 14));
}

#[test]
fn legacy_unbound_and_forged_receipts_cannot_authorize_dispatch() {
    let mut item = approved();
    let record = item.portainer_record.take().unwrap();
    assert!(valid_record(&item));
    assert!(item.execution_target(14).is_none());
    item.portainer_record = Some(record);
    item.portainer_record.as_mut().unwrap().receipt = Some(PortainerReceipt {
        command: PortainerCommand::Accepted,
        running: Some(true),
        health: Some("healthy".into()),
        started_at: None,
    });
    assert!(!valid_record(&item));
    item.execution_attempted_at = Some(14);
    assert!(valid_record(&item));
    assert!(accepted(&item));
    assert!(item.execution_target(15).is_none());
}

#[tokio::test]
async fn old_approval_cannot_dispatch_and_uncertain_receipt_survives_reload() {
    use crate::downloads::remote::SettingsFile;
    use axum::{routing::get, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let inspect_counter = calls.clone();
    let app = Router::new()
        .route(
            "/api/endpoints/2/docker/containers/json",
            get(|| async {
                Json(
                    json!([{"Id":"a".repeat(64),"Names":["/example"],"Image":"example",
                    "State":"running","Status":"Up"}]),
                )
            }),
        )
        .route(
            "/api/endpoints/2/docker/containers/:id/json",
            get(move |Path(id): Path<String>| {
                let inspect_counter = inspect_counter.clone();
                async move {
                    assert_eq!(id, "a".repeat(64));
                    let started_at = if inspect_counter.load(Ordering::SeqCst) == 0 {
                        "2026-01-02T03:04:05.1Z"
                    } else {
                        "2026-01-02T03:04:06Z"
                    };
                    Json(
                        json!({"Id":id,"Name":"/example","Config":{"Image":"example"},
                        "HostConfig":{"Privileged":false,"PidMode":""},"Mounts":[],
                        "RestartCount":0,"State":{"Status":"running","Running":true,
                        "Paused":false,"Restarting":false,"Health":{"Status":"healthy"},
                        "StartedAt":started_at}}),
                    )
                }
            }),
        )
        .route(
            "/api/endpoints/2/docker/containers/:id/restart",
            axum::routing::post(move |Path(id): Path<String>| async move {
                assert_eq!(id, "a".repeat(64));
                counter.fetch_add(1, Ordering::SeqCst);
                StatusCode::NO_CONTENT
            }),
        );
    let (url, task) = crate::router_tests::test_server(app).await;
    let dir = std::env::temp_dir().join(format!("vision-restart-{}", OsRng.next_u64()));
    let c = crate::router_tests::test_state(&dir);
    let settings_file = SettingsFile {
        filename: "portainer.enc",
        purpose: b"portainer-settings",
    };
    let policy_file = SettingsFile {
        filename: "portainer-restart-policy.enc",
        purpose: b"portainer-restart-policy",
    };
    let config = json!({"url":url,"api_key":"test-token"});
    settings_file.save(&c, &config).await.unwrap();
    let policy = json!({"binding":digest_token(&json!([url,"test-token"]).to_string()),
        "allowed":[{"environment":2,"containerId":"a".repeat(64)}]});
    policy_file.save(&c, &policy).await.unwrap();
    *c.gateway.settings.write().await =
        origin_tests::settings(true, false, vec!["propose", "portainer"]);

    let input = approved().input;
    let (code, _) = propose(
        State(c.clone()),
        Extension(GrantedOrigin("key-1".into())),
        Json(input),
    )
    .await
    .unwrap_err();
    assert_eq!(code, StatusCode::GONE);
    let mut old = approved();
    let mut attempted = approved();
    attempted.id = "attempted".into();
    attempted.execution_attempted_at = Some(14);
    let inspected = approved_restart::prepare(&c, 2, &"a".repeat(64))
        .await
        .unwrap();
    attempted.portainer_record.as_mut().unwrap().binding = inspected.binding;
    old.expires_at = u64::MAX;
    let saved = vec![old, attempted.clone()];
    file(&c).save(&saved).await.unwrap();
    for _ in 0..2 {
        let records = load(&c, 16).await.unwrap();
        assert_eq!(records[0].status, ProposalStatus::Cancelled);
        assert_eq!(records[1], attempted);
        file(&c).save(&records).await.unwrap();
        assert_eq!(disabled().await.0, StatusCode::GONE);
    }
    let id = Path(attempted.id);
    let Json(view) = resolution::inspect(State(c.clone()), id).await.unwrap();
    assert_eq!(view["executionAllowed"], false);
    assert_eq!(view["retryAllowed"], false);
    assert_eq!(view["causationVerified"], false);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[test]
fn resolution_does_not_replay_old_approvals_or_invent_restart_evidence() {
    let mut item = approved();
    item.execution_attempted_at = Some(14);
    let record = item.portainer_record.as_mut().unwrap();
    record.baseline_started_at = Some("2026-01-02T03:04:05.000000000Z".into());
    record.resolution = Some(PortainerResolution {
        reviewed_at: 20,
        started_at: "2026-01-02T03:04:05.000000000Z".into(),
        health: "healthy".into(),
    });
    assert!(valid_record(&item));
    assert!(!restart_observed(&item));
    let mut next = approved();
    next.id = "new".into();
    next.created_at = 20;
    assert!(!closed_before(&item, Some(&next)));
    next.created_at = 21;
    assert!(closed_before(&item, Some(&next)));
    assert!(item.execution_target(21).is_none());
}

#[test]
fn previously_approved_restart_is_never_an_executable_target() {
    let old = approved();
    assert!(old.execution_target(14).is_none());
    assert_eq!(next_step(&old, 14), "portainer_read_only");
}
