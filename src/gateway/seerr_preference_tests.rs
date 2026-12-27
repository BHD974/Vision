use super::*;
use crate::gateway::seerr_options::{defaults::manage, read};

async fn admin(c: &Shared, options: &Value, change: Value) -> Result<Value, ApiError> {
    let body = json!({"options":options,"change":change});
    let Json(data) = manage(
        State(c.clone()),
        Json(serde_json::from_value(body).unwrap()),
    )
    .await?;
    Ok(data)
}

#[tokio::test]
async fn authenticated_defaults_survive_restart_and_never_grant_execution() {
    let dir = std::env::temp_dir().join(format!("seerr-prefs-{}", OsRng.next_u64()));
    std::fs::create_dir(&dir).unwrap();
    let c = crate::router_tests::test_state(&dir);
    let requests = Requests::default();
    let (url, server) = crate::router_tests::test_server(service(requests.clone())).await;
    *c.seerr.write().await = Some(crate::models::RadarrSettings {
        url,
        api_key: "test".into(),
    });
    let args = json!({"mediaType":"tv","is4k":false,"category":"anime"});
    let inspect = json!({"action":"read"});
    let data = admin(&c, &args, inspect.clone()).await.unwrap();
    assert_eq!(data["accountId"], 7);
    assert!(!data.to_string().contains("/series"));
    let token = &data["choices"][0]["token"];
    let save = json!({"action":"save","token":token});
    let saved = admin(&c, &args, save.clone()).await.unwrap();
    assert_eq!(&saved["selected"], token);
    let restored = crate::router_tests::test_state(&dir);
    *restored.seerr.write().await = c.seerr.read().await.clone();
    let credential = crate::gateway::auth::GrantedCredential::for_test("test-only-token");
    let result = read(&restored, &credential, args.clone()).await.unwrap();
    assert_eq!(result["suggestedDestination"], result["destinations"][0]);
    assert!(!result.to_string().contains(token.as_str().unwrap()));
    for category in ["ambiguous", "regular"] {
        let mut other = args.clone();
        other["category"] = json!(category);
        assert!(admin(&restored, &other, save.clone()).await.is_err());
        let result = read(&restored, &credential, other).await.unwrap();
        assert!(result["suggestedDestination"].is_null());
    }
    restored.seerr.write().await.as_mut().unwrap().api_key = "changed".into();
    assert!(admin(&restored, &args, save).await.is_err());
    let stale = admin(&restored, &args, inspect).await.unwrap();
    assert_eq!(stale["stale"], true);
    let cleared = admin(&restored, &args, json!({"action":"clear"}))
        .await
        .unwrap();
    assert_eq!(cleared["stale"], false);
    assert!(cleared["selected"].is_null());
    assert!(requests.lock().unwrap().is_empty());
    server.abort();
    std::fs::remove_dir_all(dir).unwrap();
}

fn movie_service(requests: Requests) -> Router {
    let history = requests.clone();
    Router::new()
        .route("/api/v1/auth/me", get(|| async { Json(json!({"id":7})) }))
        .route(
            "/api/v1/movie/42",
            get(move || {
                let rows = history.lock().unwrap().clone();
                async move {
                    Json(json!({"id":42,"title":"Demo",
                        "mediaInfo":{"status":5,"status4k":1,"requests":rows}}))
                }
            }),
        )
        .route(
            "/api/v1/service/radarr",
            get(|| async { Json(json!([{"id":1,"name":"Demo","is4k":true}])) }),
        )
        .route(
            "/api/v1/service/radarr/1",
            get(|| async {
                let folders = json!([{"path":"/movies/default"},{"path":"/movies/alternate"}]);
                Json(json!({"server":{"id":1},"rootFolders":folders}))
            }),
        )
        .route(
            "/api/v1/request",
            axum::routing::post(move |Json(body): Json<Value>| async move {
                assert_eq!(body["is4k"], true);
                assert_eq!(body["userId"], 7);
                assert_eq!(body["rootFolder"], "/movies/alternate");
                assert!(body.get("seasons").is_none());
                let row = json!({"id":101,"type":"movie","is4k":true,"serverId":1,
                    "requestedBy":{"id":7},"status":2,"media":{"tmdbId":42}});
                requests.lock().unwrap().push(row.clone());
                (StatusCode::CREATED, Json(row))
            }),
        )
}

#[tokio::test]
async fn explicit_movie_choice_overrides_hint_and_rechecks_4k_before_dispatch() {
    let dir = std::env::temp_dir().join(format!("seerr-movie-{}", OsRng.next_u64()));
    std::fs::create_dir(&dir).unwrap();
    let c = crate::router_tests::test_state(&dir);
    let requests = Requests::default();
    let (url, server) = crate::router_tests::test_server(movie_service(requests.clone())).await;
    *c.seerr.write().await = Some(crate::models::RadarrSettings {
        url,
        api_key: "test".into(),
    });
    let mut config = origin_tests::settings(true, false, vec!["mcp", "execute_seerr_request"]);
    config.mcp_enabled = true;
    *c.gateway.settings.write().await = config;
    let args = json!({"mediaType":"movie","is4k":true,"category":"regular"});
    let data = admin(&c, &args, json!({"action":"read"})).await.unwrap();
    let save = json!({"action":"save","token":data["choices"][0]["token"]});
    admin(&c, &args, save).await.unwrap();
    let credential = crate::gateway::auth::GrantedCredential::for_test("test-only-token");
    let result = read(&c, &credential, args).await.unwrap();
    assert_eq!(result["suggestedDestination"]["folderLabel"], "default");
    let intent = json!({"operation":"movie_request","tmdb_id":42,
        "account_id":7,"destination_id":1,"is_4k":true,
        "root_folder":result["destinations"][1]["rootFolderRef"]});
    let prepare = json!({"action":"prepare","intent":intent});
    let first = delegated(&c, prepare.clone()).await.unwrap();
    let confirm = |data: &Value| {
        json!({"action":"confirm","intent":intent,"confirmation_id":data["confirmation_id"],
            "assistant_attests_user_confirmation":true})
    };
    requests.lock().unwrap().push(json!({"is4k":true}));
    assert!(delegated(&c, confirm(&first)).await.is_err());
    assert_eq!(requests.lock().unwrap().len(), 1);
    requests.lock().unwrap().clear();
    let next = delegated(&c, prepare).await.unwrap();
    let send = confirm(&next);
    let (a, b) = tokio::join!(delegated(&c, send.clone()), delegated(&c, send));
    assert_ne!(a.is_ok(), b.is_ok());
    assert_eq!(a.or(b).unwrap()["execution"]["requestId"], 101);
    assert_eq!(requests.lock().unwrap().len(), 1);
    server.abort();
    std::fs::remove_dir_all(dir).unwrap();
}
