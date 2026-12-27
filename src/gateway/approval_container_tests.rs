use super::*;
use crate::downloads::remote::SettingsFile;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

async fn exercise(start: bool, uncertain: bool) {
    let calls = Arc::new(AtomicUsize::new(0));
    let elevated = Arc::new(AtomicBool::new(false));
    let privileged = elevated.clone();
    let list = calls.clone();
    let inspect = calls.clone();
    let write = calls.clone();
    let state = move |count: usize| {
        if start && (count == 0 || uncertain) {
            if uncertain {
                "created"
            } else {
                "exited"
            }
        } else {
            "running"
        }
    };
    let verb = if start { "start" } else { "restart" };
    let app = Router::new()
        .route(
            "/api/endpoints/2/docker/containers/json",
            get(move || async move {
                let current = state(list.load(Ordering::SeqCst));
                Json(
                    json!([{"Id":"a".repeat(64),"Names":["/demo"],"Image":"demo",
                    "State":current,"Status":"Demo"}]),
                )
            }),
        )
        .route(
            "/api/endpoints/2/docker/containers/:id/json",
            get(move |Path(id): Path<String>| async move {
                let count = inspect.load(Ordering::SeqCst);
                let current = state(count);
                let stamp = if start && uncertain {
                    NEVER_STARTED_STAMP
                } else if count == 0 || uncertain {
                    "2026-01-02T03:04:05Z"
                } else {
                    "2026-01-02T03:04:06Z"
                };
                Json(json!({"Id":id,"Name":"/demo","Config":{"Image":"demo"},
                    "HostConfig":{"Privileged":privileged.load(Ordering::SeqCst),"PidMode":""},"Mounts":[],
                    "RestartCount":0,"State":{"Status":current,"Running":current=="running",
                    "Paused":false,"Restarting":false,"Health":{"Status":"healthy"},
                    "StartedAt":stamp}}))
            }),
        )
        .route(
            "/api/endpoints/2/docker/containers/:id/:verb",
            post(
                move |Path((id, command)): Path<(String, String)>| async move {
                    assert_eq!(id, "a".repeat(64));
                    assert_eq!(command, verb);
                    write.fetch_add(1, Ordering::SeqCst);
                    if uncertain {
                        StatusCode::BAD_GATEWAY
                    } else {
                        StatusCode::NO_CONTENT
                    }
                },
            ),
        );
    let (url, task) = crate::router_tests::test_server(app).await;
    let dir = std::env::temp_dir().join(format!("vision-control-{}", OsRng.next_u64()));
    let c = crate::router_tests::test_state(&dir);
    let config = SettingsFile {
        filename: "portainer.enc",
        purpose: b"portainer-settings",
    };
    let store = SettingsFile {
        filename: "portainer-delegation.enc",
        purpose: b"portainer-delegation",
    };
    let settings = json!({"url":url,"api_key":"test-token"});
    config.save(&c, &settings).await.unwrap();
    let policy = json!({"binding":digest_token(&json!([url,"test-token"]).to_string()),
        "allowed":[{"environment":2,"containerId":"a".repeat(64)}]});
    let origin = GrantedOrigin("key-1".into());
    let credential = GrantedCredential::for_test("test-only-token");
    let run = |args| operation_confirmation::handle(&c, &origin, &credential, args);
    let intent = json!({"operation":"container_control","action":verb,
        "environment_id":2,"container_id":"a".repeat(64)});
    let prepare = json!({"action":"prepare","intent":intent});
    let scopes = vec!["mcp", "portainer", "execute_portainer_restart"];
    let mut keys = origin_tests::settings(true, false, scopes);
    keys.mcp_enabled = true;
    *c.gateway.settings.write().await = keys.clone();
    assert!(run(prepare.clone()).await.is_err());
    store.save(&c, &policy).await.unwrap();
    keys.keys[0].scopes.push("execute_portainer_start".into());
    *c.gateway.settings.write().await = keys;
    let confirm = json!({"action":"confirm","intent":intent,"confirmation_id":"f".repeat(32),
        "assistant_attests_user_confirmation":true});
    for request in [prepare, confirm.clone(), confirm] {
        let (code, Json(body)) = run(request).await.unwrap_err();
        assert_eq!(code, StatusCode::GONE);
        assert_eq!(body["capabilityRetired"], true);
        assert_eq!(body["retryAllowed"], false);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        elevated.store(true, Ordering::SeqCst);
    }
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn old_grants_and_bound_policies_never_dispatch() {
    for start in [true, false] {
        exercise(start, false).await;
        exercise(start, true).await;
    }
}
