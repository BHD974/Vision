//! Exercise the real approval journal and a disposable loopback Seerr service.
use super::*;
use axum::{routing::get, Router};
use std::sync::{Arc, Mutex as StdMutex};

type Requests = Arc<StdMutex<Vec<Value>>>;

fn service(requests: Requests) -> Router {
    let history = requests.clone();
    let readback = requests.clone();
    Router::new()
        .route("/api/v1/auth/me", get(|| async { Json(json!({"id":7})) }))
        .route(
            "/api/v1/tv/42",
            get(|| async {
                Json(json!({"id":42,"name":"Demo","seasons":[
                    {"seasonNumber":1},{"seasonNumber":2},{"seasonNumber":3},
                    {"seasonNumber":4},{"seasonNumber":5}
                ],"mediaInfo":{"status":1,"requests":[]}}))
            }),
        )
        .route(
            "/api/v1/service/sonarr",
            get(|| async { Json(json!([{"id":1,"name":"Demo","is4k":false}])) }),
        )
        .route(
            "/api/v1/service/sonarr/1",
            get(|| async {
                let folders = json!([{"path":"/series"}]);
                Json(json!({"server":{"id":1},"rootFolders":folders}))
            }),
        )
        .route(
            "/api/v1/request/:id",
            get(move |Path(id): Path<u64>| {
                let row = readback
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|row| row["id"] == id)
                    .cloned();
                async move {
                    match row {
                        Some(row) if id != 103 => (StatusCode::OK, Json(row)),
                        _ => (StatusCode::NOT_FOUND, Json(json!({}))),
                    }
                }
            }),
        )
        .route(
            "/api/v1/request",
            get(move || {
                let rows = history.lock().unwrap().clone();
                async move { Json(json!({"pageInfo":{"results":rows.len()},"results":rows})) }
            })
            .post(move |Json(body): Json<Value>| {
                let store = requests.clone();
                async move {
                    assert_eq!(body["userId"], 7);
                    assert_eq!(body["rootFolder"], "/series");
                    assert_eq!(body["serverId"], 1);
                    assert_eq!(body["mediaId"], 42);
                    let season = body["seasons"][0].as_u64().unwrap();
                    assert_eq!(body["seasons"], json!([season]));
                    if season == 4 {
                        return (StatusCode::FORBIDDEN, Json(json!({"error":"private"})));
                    }
                    let mut row = json!({"id":100+season,"type":"tv","is4k":false,
                        "serverId":1,"requestedBy":{"id":7},"status":2,
                        "media":{"tmdbId":42,"status":3},
                        "seasons":[{"seasonNumber":season,"status":2}]});
                    if season == 5 {
                        row["seasons"] = json!([]);
                    }
                    store.lock().unwrap().push(row.clone());
                    (StatusCode::CREATED, Json(row))
                }
            }),
        )
}

async fn delegated(c: &Shared, args: Value) -> Result<Value, ApiError> {
    let origin = GrantedOrigin("key-1".into());
    let credential = crate::gateway::auth::GrantedCredential::for_test("test-only-token");
    crate::gateway::operation_confirmation::handle(c, &origin, &credential, args).await
}

async fn approved(c: &Shared, season: u64) -> String {
    let data = json!({"kind":"seerr_request","title":"Demo","justification":"Review",
        "consequences":"Request","seasons":[season],
        "target":{"source":"tmdb","mediaType":"series","externalId":42}});
    let origin = Extension(GrantedOrigin("key-1".into()));
    let input = Json(serde_json::from_value(data).unwrap());
    let Json(saved) = propose(State(c.clone()), origin, input).await.unwrap();
    let id = saved["proposal"]["id"].as_str().unwrap().to_owned();
    let decision = Decision {
        status: ProposalStatus::Approved,
    };
    let _ = decide(State(c.clone()), Path(id.clone()), Json(decision))
        .await
        .unwrap();
    let ready = preflight_seerr(State(c.clone()), Path(id.clone())).await;
    let Json(check) = ready.unwrap();
    assert_eq!(check["readyForHumanConfirmation"], true);
    assert_eq!(check["seasons"], json!([season]));
    id
}

async fn send(c: &Shared, id: &str, season: u64, folder: &str) -> Result<Json<Value>, ApiError> {
    let data = json!({"mediaId":42,"mediaType":"tv","seasons":[season],"is4k":false,
        "serverId":1,"rootFolder":folder,"confirmation":{"accountId":7,"accepted":true}});
    let input = Json(serde_json::from_value(data).unwrap());
    execute_seerr(State(c.clone()), Path(id.into()), input).await
}

#[tokio::test]
async fn scoped_seerr_dispatch_and_readback() {
    let dir = std::env::temp_dir().join(format!("seerr-review-{}", OsRng.next_u64()));
    std::fs::create_dir(&dir).unwrap();
    let c = crate::router_tests::test_state(&dir);
    let requests = Requests::default();
    let app = service(requests.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    *c.seerr.write().await = Some(crate::models::RadarrSettings {
        url: format!("http://{address}"),
        api_key: "test".into(),
    });
    let config = |revoked| origin_tests::settings(true, revoked, vec!["propose", "requests"]);
    *c.gateway.settings.write().await = config(false);
    let first = approved(&c, 1).await;
    let second = approved(&c, 2).await;
    assert!(send(&c, &first, 2, "/series").await.is_err());
    *c.gateway.settings.write().await = config(true);
    assert!(send(&c, &first, 1, "/series").await.is_err());
    *c.gateway.settings.write().await = config(false);
    assert!(requests.lock().unwrap().is_empty());
    let (a, b, replay) = tokio::join!(
        send(&c, &first, 1, "/series"),
        send(&c, &second, 2, "/series"),
        send(&c, &first, 1, "/series")
    );
    assert_ne!(a.is_ok(), replay.is_ok());
    assert_eq!(a.or(replay).unwrap().0["execution"]["requestId"], 101);
    assert_eq!(b.unwrap().0["execution"]["requestId"], 102);
    let page = extended::requests_page(c.clone(), 1).await;
    let rows = page["results"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for (id, season) in [(&first, 1), (&second, 2)] {
        let saved = status_for_origin(&c, "key-1", id).await.unwrap();
        let receipt = &saved["execution"]["requestId"];
        let row = rows.iter().find(|r| r["id"] == *receipt).unwrap();
        assert_eq!(row["tmdbId"], 42);
        assert_eq!(row["seasonCoverageKnown"], true);
        assert_eq!(row["seasons"][0]["seasonNumber"], season);
        assert_eq!(row["statusLabel"], "approved");
        assert_eq!(row["mediaStatus"], 3);
    }
    assert!(!page.to_string().contains("requestedBy"));
    let changed = approved(&c, 3).await;
    assert!(send(&c, &changed, 3, "/changed").await.is_err());
    let state = status_for_origin(&c, "key-1", &changed).await.unwrap();
    assert_eq!(state["execution"]["state"], "not_executed");
    assert_eq!(state["execution"]["reviewPhase"], "approved_not_executed");
    let denied = approved(&c, 4).await;
    let denied_result = send(&c, &denied, 4, "/series").await;
    let (status, Json(body)) = denied_result.unwrap_err();
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!body.to_string().contains("private"));
    let uncertain = approved(&c, 5).await;
    assert!(send(&c, &uncertain, 5, "/series").await.is_err());
    assert!(send(&c, &uncertain, 5, "/series").await.is_err());
    let state = status_for_origin(&c, "key-1", &uncertain).await.unwrap();
    assert_eq!(state["execution"]["state"], "outcome_unknown");
    assert_eq!(requests.lock().unwrap().len(), 3);
    server.abort();
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn conversational_seerr_and_human_dispatch_share_attempt_history() {
    let dir = std::env::temp_dir().join(format!("seerr-delegated-{}", OsRng.next_u64()));
    std::fs::create_dir(&dir).unwrap();
    let c = crate::router_tests::test_state(&dir);
    let requests = Requests::default();
    let app = service(requests.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    *c.seerr.write().await = Some(crate::models::RadarrSettings {
        url: format!("http://{address}"),
        api_key: "test".into(),
    });
    let mut config = origin_tests::settings(
        true,
        false,
        vec!["mcp", "propose", "requests", "execute_seerr_request"],
    );
    config.mcp_enabled = true;
    *c.gateway.settings.write().await = config.clone();
    let human = approved(&c, 1).await;
    let intent = json!({"operation":"series_request","tmdb_id":42,"account_id":7,
        "destination_id":1,"root_folder":"/series","is_4k":false,"seasons":[1]});
    let prepared = delegated(&c, json!({"action":"prepare","intent":intent}))
        .await
        .unwrap();
    assert_eq!(prepared["provider_validated"], true);
    assert_eq!(prepared["execution_available"], true);
    let confirm = json!({"action":"confirm","intent":intent,
        "confirmation_id":prepared["confirmation_id"],
        "assistant_attests_user_confirmation":true});
    let mut negative = confirm.clone();
    negative["assistant_attests_user_confirmation"] = json!(false);
    assert!(delegated(&c, negative).await.is_err());
    let mut changed = confirm.clone();
    changed["intent"]["seasons"] = json!([2]);
    assert!(delegated(&c, changed).await.is_err());
    c.gateway.settings.write().await.keys[0].revoked = true;
    assert!(delegated(&c, confirm.clone()).await.is_err());
    *c.gateway.settings.write().await = config;
    assert!(requests.lock().unwrap().is_empty());
    let (a, b) = tokio::join!(
        delegated(&c, confirm.clone()),
        delegated(&c, confirm.clone())
    );
    assert_ne!(a.is_ok(), b.is_ok());
    let result = a.or(b).unwrap();
    assert_eq!(result["human_approval_verified"], false);
    assert_eq!(result["execution"]["requestId"], 101);
    assert_eq!(
        result["execution"]["authorizationSource"],
        "assistant_attestation"
    );
    assert_eq!(result["execution"]["humanAuthorizationSource"], "none");
    assert!(send(&c, &human, 1, "/series").await.is_err());
    let status = json!({"action":"status","confirmation_id":prepared["confirmation_id"]});
    c.gateway.settings.write().await.keys[0].scopes =
        vec!["mcp".into(), "execute_seerr_request".into()];
    let observed = delegated(&c, status.clone()).await.unwrap();
    assert_eq!(observed["execution"]["requestId"], 101);
    assert_eq!(observed["human_approval_verified"], false);
    c.gateway.settings.write().await.keys[0].scopes =
        vec!["mcp".into(), "execute_radarr_add".into()];
    assert!(delegated(&c, status).await.is_err());
    c.gateway.settings.write().await.keys[0].scopes = vec!["mcp".into(), "propose".into()];
    let confirmation_id = prepared["confirmation_id"].as_str().unwrap();
    assert!(status_for_origin(&c, "key-1", confirmation_id)
        .await
        .is_err());
    let proposals = list_for_origin(&c, "key-1", 0, 20, None, None)
        .await
        .unwrap();
    assert_eq!(proposals["total"], 1);
    assert_eq!(proposals["proposals"][0]["proposalId"], human);
    assert_eq!(requests.lock().unwrap().len(), 1);
    let records = load(&c, crate::security::session::now()).await.unwrap();
    assert_eq!(
        records
            .iter()
            .filter(|item| item.execution_attempted_at.is_some())
            .count(),
        1
    );
    let restored = crate::router_tests::test_state(&dir);
    let records = load(&restored, crate::security::session::now())
        .await
        .unwrap();
    assert!(records.iter().any(|item| {
        item.status == ProposalStatus::Attested && item.execution_request_id == Some(101)
    }));
    server.abort();
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn discovered_seerr_reference_supports_exact_delegated_request_without_paths() {
    let dir = std::env::temp_dir().join(format!("seerr-options-{}", OsRng.next_u64()));
    std::fs::create_dir(&dir).unwrap();
    let c = crate::router_tests::test_state(&dir);
    let requests = Requests::default();
    let (url, server) = crate::router_tests::test_server(service(requests.clone())).await;
    *c.seerr.write().await = Some(crate::models::RadarrSettings {
        url,
        api_key: "test".into(),
    });
    let mut config = origin_tests::settings(true, false, vec!["mcp", "execute_seerr_request"]);
    config.mcp_enabled = true;
    *c.gateway.settings.write().await = config;
    let credential = crate::gateway::auth::GrantedCredential::for_test("test-only-token");
    let options = crate::gateway::seerr_options::read(
        &c,
        &credential,
        json!({"mediaType":"tv","is4k":false}),
    )
    .await
    .unwrap();
    assert_eq!(options["accountId"], 7);
    assert!(!options.to_string().contains("/series"));
    let choice = &options["destinations"][0];
    let intent = json!({"operation":"series_request","tmdb_id":42,
        "account_id":options["accountId"],"destination_id":choice["destinationId"],
        "root_folder":choice["rootFolderRef"],"is_4k":false,"seasons":[2]});
    let prepared = delegated(&c, json!({"action":"prepare","intent":intent}))
        .await
        .unwrap();
    assert!(requests.lock().unwrap().is_empty());
    assert_eq!(prepared["execution_available"], true);
    assert!(prepared["confirmationWarning"]
        .as_str()
        .unwrap()
        .contains("téléchargement"));
    assert!(!prepared.to_string().contains("/series"));
    let confirm = json!({"action":"confirm","intent":intent,
        "confirmation_id":prepared["confirmation_id"],
        "assistant_attests_user_confirmation":true});
    let submitted = delegated(&c, confirm.clone()).await.unwrap();
    assert_eq!(submitted["execution"]["requestId"], 102);
    assert_eq!(submitted["seerrReadback"]["observation"], "confirmed");
    assert_eq!(submitted["seerrReadback"]["requestState"], "approved");
    assert_eq!(
        submitted["seerrReadback"]["mediaAvailability"],
        "not_available"
    );
    assert!(!submitted.to_string().contains("/series"));
    assert!(!submitted.to_string().contains("requestedBy"));
    let status_args = json!({"action":"status",
        "confirmation_id":prepared["confirmation_id"]});
    requests.lock().unwrap()[0]["media"]["status"] = json!(5);
    let status = delegated(&c, status_args.clone()).await.unwrap();
    assert_eq!(status["seerrReadback"]["observation"], "confirmed");
    assert_eq!(status["seerrReadback"]["mediaAvailability"], "available");
    assert!(!status.to_string().contains("/series"));
    let restored = crate::router_tests::test_state(&dir);
    *restored.seerr.write().await = c.seerr.read().await.clone();
    *restored.gateway.settings.write().await = c.gateway.settings.read().await.clone();
    let status = delegated(&restored, status_args.clone()).await.unwrap();
    assert_eq!(status["seerrReadback"]["observation"], "confirmed");
    restored.seerr.write().await.as_mut().unwrap().api_key = "changed".into();
    let status = delegated(&restored, status_args).await.unwrap();
    assert_eq!(status["seerrReadback"]["observation"], "unknown");
    assert_eq!(status["execution"]["requestId"], 102);
    assert!(delegated(&c, confirm).await.is_err());
    assert_eq!(requests.lock().unwrap().len(), 1);
    server.abort();
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn readback_failure_preserves_durable_receipt_without_resubmission() {
    let dir = std::env::temp_dir().join(format!("seerr-readback-{}", OsRng.next_u64()));
    std::fs::create_dir(&dir).unwrap();
    let c = crate::router_tests::test_state(&dir);
    let requests = Requests::default();
    let (url, server) = crate::router_tests::test_server(service(requests.clone())).await;
    *c.seerr.write().await = Some(crate::models::RadarrSettings {
        url,
        api_key: "test".into(),
    });
    let mut config = origin_tests::settings(true, false, vec!["mcp", "execute_seerr_request"]);
    config.mcp_enabled = true;
    *c.gateway.settings.write().await = config;
    let intent = json!({"operation":"series_request","tmdb_id":42,"account_id":7,
        "destination_id":1,"root_folder":"/series","is_4k":false,"seasons":[3]});
    let prepared = delegated(&c, json!({"action":"prepare","intent":intent}))
        .await
        .unwrap();
    let id = prepared["confirmation_id"].clone();
    let confirm = json!({"action":"confirm","intent":intent,"confirmation_id":id,
        "assistant_attests_user_confirmation":true});
    let submitted = delegated(&c, confirm.clone()).await.unwrap();
    assert_eq!(submitted["execution"]["requestId"], 103);
    assert_eq!(submitted["seerrReadback"]["observation"], "unknown");
    let status = delegated(&c, json!({"action":"status","confirmation_id":id}))
        .await
        .unwrap();
    assert_eq!(status["execution"]["requestId"], 103);
    assert!(delegated(&c, confirm).await.is_err());
    assert_eq!(requests.lock().unwrap().len(), 1);
    server.abort();
    std::fs::remove_dir_all(dir).unwrap();
}

#[path = "seerr_preference_tests.rs"]
mod preferences;
