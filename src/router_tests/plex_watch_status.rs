//! Current Plex flags remain independent of observations and explicit memory.
use super::*;
use axum::extract::Query;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

const INDEX: &str = "/api/plex/watch-status/index/7";
const MEMORY: &str = "/api/settings/gateway/memory";

async fn fixture() -> (String, tokio::task::JoinHandle<()>, Arc<AtomicBool>) {
    let watched = Arc::new(AtomicBool::new(true));
    let state = watched.clone();
    let direct = watched.clone();
    let router = Router::new()
        .merge(collection::provider())
        .merge(tv::provider())
        .route(
            "/identity",
            get(|| async {
                Json(json!({"MediaContainer":{
                    "claimed":true,"machineIdentifier":"fixture-server"
                }}))
            }),
        )
        .route(
            "/myplex/account",
            get(|headers: axum::http::HeaderMap| async move {
                if headers
                    .get("x-plex-token")
                    .is_some_and(|token| token == "owner-fixture")
                {
                    Ok(Json(
                        json!({"MyPlex":{"signInState":"ok","username":"owner"}}),
                    ))
                } else {
                    Err(StatusCode::FORBIDDEN)
                }
            }),
        )
        .route(
            "/accounts",
            get(|| async { Json(json!({"MediaContainer":{"Account":[{"id":1},{"id":17}]}})) }),
        )
        .route(
            "/library/sections",
            get(|| async {
                Json(json!({"MediaContainer":{"Directory":[
                    {"key":"7","type":"movie","title":"Movies"},
                    {"key":"8","type":"show","title":"TV"}
                ]}}))
            }),
        )
        .route(
            "/library/sections/7/filters",
            get(|| async {
                Json(json!({"MediaContainer":{"Directory":[
                    {"filter":"unwatched","filterType":"boolean"}
                ]}}))
            }),
        )
        .route(
            "/library/metadata/12",
            get(move || {
                let direct = direct.clone();
                async move {
                    Json(json!({"MediaContainer":{"size":1,"librarySectionID":7,
                        "Metadata":[{"ratingKey":"12","type":"movie","title":"Iron Fixture",
                            "viewCount":u64::from(direct.load(Ordering::SeqCst)),
                            "Media":[{"Part":[{"file":"/private/media"}]}]}]
                    }}))
                }
            }),
        )
        .route(
            "/library/metadata/21",
            get(|| async {
                Json(json!({"MediaContainer":{"size":1,"librarySectionID":8,
                    "Metadata":[{"ratingKey":"21","type":"show","title":"Fixture TV",
                    "leafCount":10,"viewedLeafCount":4,"viewCount":1}]}
                }))
            }),
        )
        .route(
            "/library/metadata/13",
            get(|| async {
                Json(json!({"MediaContainer":{"size":1,"librarySectionID":"7",
                    "Metadata":[{"ratingKey":"13","type":"movie","title":"Marvel in a title"}]
                }}))
            }),
        )
        .route(
            "/library/sections/7/all",
            get(move |Query(query): Query<HashMap<String, String>>| {
                let state = state.clone();
                async move {
                    let is_watched = state.load(Ordering::SeqCst);
                    let mut first = json!({
                        "ratingKey":"12","type":"movie","title":"Iron Fixture",
                        "studio":"Marvel Studios","year":2024,"Genre":[{"tag":"Adventure"}],
                        "Collection":[{"tag":"Marvel Cinematic Universe"}],
                        "Guid":[{"id":"tmdb://123"}],
                        "Media":[{"Part":[{"file":"/private/media"}]}]
                    });
                    if is_watched {
                        first["viewCount"] = json!(1);
                    }
                    let second = json!({
                        "ratingKey":"13","type":"movie","title":"Marvel in a title",
                        "studio":"Other Studio","Collection":[],
                        "Guid":[{"id":"tmdb://456"}]
                    });
                    let rows = match query.get("unwatched").map(String::as_str) {
                        Some("0") if is_watched => vec![first],
                        Some("0") => vec![],
                        Some("1") if is_watched => vec![second],
                        Some("1") => vec![first, second],
                        _ => vec![first, second],
                    };
                    Json(json!({"MediaContainer":{
                        "size":rows.len(),"totalSize":rows.len(),"offset":0,
                        "librarySectionID":7,"Metadata":rows
                    }}))
                }
            }),
        );
    let (url, task) = test_server(router).await;
    (url, task, watched)
}

#[tokio::test]
async fn plex_flags_flip_without_history_or_memory_mutation_and_gateway_scopes_hold() {
    let dir = std::env::temp_dir().join(format!("plex-watch-recipe-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let (provider, provider_task, watched) = fixture().await;
    let c = test_state(&dir);
    *c.plex.write().await = Some(RadarrSettings {
        url: provider,
        api_key: "owner-fixture".into(),
    });
    let cookie = cookie_header(&c, 1, false, false).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let (base, task) = test_server(build_router(c.clone())).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let post = |path: &str| {
        client
            .post(format!("{base}{path}"))
            .header(header::COOKIE, cookie)
            .header(header::ORIGIN, &base)
    };
    let get = |path: &str| {
        client
            .get(format!("{base}{path}"))
            .header(header::COOKIE, cookie)
    };
    let guest = client.get(format!("{base}{INDEX}")).send().await.unwrap();
    assert_eq!(guest.status(), StatusCode::UNAUTHORIZED);
    let response = post("/api/settings/gateway/personal-identity")
        .json(&json!({"plexAccountId":1}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let memory: Value = get(MEMORY).send().await.unwrap().json().await.unwrap();
    let response = post(MEMORY)
        .json(
            &json!({"revision":memory["revision"],"profileRevision":memory["profileRevision"],
            "entry":{"audioLanguage":"fr","preferredGenres":["scienceFiction"]}}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let memory_path = dir.join("personal-memory.json");
    let explicit = tokio::fs::read(&memory_path).await.unwrap();
    let historical = dir.join("personal-plex-index.json");
    // Opaque historical bytes deliberately remain untouched by the current-state path.
    tokio::fs::write(&historical, b"history-fixture")
        .await
        .unwrap();
    let settings = post("/api/settings/gateway")
        .json(&json!({"enabled":true,"mcp_enabled":true}))
        .send()
        .await
        .unwrap();
    assert_eq!(settings.status(), StatusCode::OK);
    let mut keys = Vec::new();
    for scope in [
        "personal_history",
        "memory_read",
        "global_history",
        "libraries",
    ] {
        let reply = post("/api/settings/gateway/keys")
            .json(&json!({"label":scope,"scopes":["mcp",scope]}))
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), StatusCode::OK);
        let key: Value = reply.json().await.unwrap();
        keys.push(key["key"].as_str().unwrap().to_owned());
    }
    // Obsolete persisted data must not be used or activate a collector.
    let old_index = dir.join("personal-plex-watch-index.json");
    let old_schedule = dir.join("personal-plex-watch-schedule.json");
    tokio::fs::write(&old_index, b"obsolete-index")
        .await
        .unwrap();
    tokio::fs::write(&old_schedule, b"obsolete-schedule")
        .await
        .unwrap();
    // The title alone never establishes franchise membership or a profile flag.
    for path in ["/api/gateway/v1/tools/call", "/api/gateway/v1/mcp"] {
        collection::verify(&client, &base, path, &keys).await;
        let (code, live) = crate::gateway::test_tools::invoke(
            &client,
            &base,
            path,
            &keys[0],
            "vision_plex_watch_status",
            json!({"section":7,"ratingKey":13}),
        )
        .await;
        assert_eq!(code, StatusCode::OK);
        assert_eq!(live["items"][0]["watchStatus"], "unknown");
        assert_eq!(live["availability"], "inconclusive");
        assert_eq!(live["manualOriginKnown"], false);
        assert_eq!(live["establishesPlaybackEvent"], false);
        assert_eq!(live["persisted"], false);
        let (code, filtered) = crate::gateway::test_tools::invoke(
            &client,
            &base,
            path,
            &keys[0],
            "vision_plex_watch_status",
            json!({"section":7,"liveFilter":"unwatched","externalId":"tmdb://456",
                "collection":"Marvel Cinematic Universe"}),
        )
        .await;
        assert_eq!(code, StatusCode::OK);
        assert_eq!(filtered["providerRowsObserved"], 1);
        assert_eq!(filtered["items"], json!([]));
        assert_eq!(filtered["absenceProvesUnwatched"], false);
    }
    for (flag, expected) in [(true, "watched"), (false, "unwatched"), (true, "watched")] {
        watched.store(flag, Ordering::SeqCst);
        let index_existed = dir.join("personal-plex-watch-index.json").exists();
        for path in ["/api/gateway/v1/tools/call", "/api/gateway/v1/mcp"] {
            let (code, live) = crate::gateway::test_tools::invoke(
                &client,
                &base,
                path,
                &keys[0],
                "vision_plex_watch_status",
                json!({"section":7,"ratingKey":12}),
            )
            .await;
            assert_eq!(code, StatusCode::OK);
            assert_eq!(live["items"][0]["watchStatus"], expected);
            assert_eq!(live["persisted"], false);
            assert_eq!(live["snapshotComplete"], false);
            assert!(!live.to_string().contains("/private/media"));
            let (code, filtered) = crate::gateway::test_tools::invoke(
                &client,
                &base,
                path,
                &keys[0],
                "vision_plex_watch_status",
                json!({"section":7,"liveFilter":expected,"studio":"Marvel Studios","genre":"adventure"}),
            )
            .await;
            assert_eq!(code, StatusCode::OK);
            assert_eq!(filtered["items"].as_array().unwrap().len(), 1);
            assert_eq!(filtered["items"][0]["id"], "12");
            assert_eq!(filtered["items"][0]["watchStatus"], expected);
            assert_eq!(
                filtered["items"][0]["metadata"]["genres"],
                json!(["Adventure"])
            );
            assert_eq!(filtered["manualOriginKnown"], false);
            assert_eq!(filtered["establishesPlaybackEvent"], false);
            assert_eq!(filtered["crossPartitionVerified"], false);
            assert_eq!(filtered["snapshotComplete"], false);
            assert_eq!(filtered["persisted"], false);
            assert!(!filtered.to_string().contains("/private/media"));
            assert_eq!(
                dir.join("personal-plex-watch-index.json").exists(),
                index_existed
            );
        }
        for path in ["/api/gateway/v1/tools/call", "/api/gateway/v1/mcp"] {
            let args = json!({"section":7,"studio":"Marvel Studios"});
            let (code, live) = crate::gateway::test_tools::invoke(
                &client,
                &base,
                path,
                &keys[0],
                "vision_plex_watch_status",
                args.clone(),
            )
            .await;
            assert_eq!(code, StatusCode::OK);
            assert_eq!(live["items"].as_array().unwrap().len(), 1);
            assert_eq!(live["items"][0]["id"], "12");
            assert_eq!(
                live["items"][0]["watchStatus"],
                if flag { "watched" } else { "unknown" }
            );
            assert_eq!(live["persisted"], false);
            assert_eq!(live["manualOriginKnown"], false);
            assert_eq!(live["establishesPreference"], false);
            assert!(!live.to_string().contains("owner-fixture"));
            for key in &keys[1..] {
                let (status, denied) = crate::gateway::test_tools::invoke(
                    &client,
                    &base,
                    path,
                    key,
                    "vision_plex_watch_status",
                    args.clone(),
                )
                .await;
                if path.ends_with("/mcp") {
                    assert_eq!(denied["error"]["code"], -32602);
                } else {
                    assert_eq!(status, StatusCode::FORBIDDEN);
                }
            }
        }
        assert_eq!(
            tokio::fs::read(&old_index).await.unwrap(),
            b"obsolete-index"
        );
        assert_eq!(
            tokio::fs::read(&old_schedule).await.unwrap(),
            b"obsolete-schedule"
        );
        assert_eq!(tokio::fs::read(&memory_path).await.unwrap(), explicit);
        assert_eq!(
            tokio::fs::read(&historical).await.unwrap(),
            b"history-fixture"
        );
    }
    for route in [
        INDEX,
        "/api/plex/watch-status/schedule",
        "/api/plex/watch-status/snapshot/7",
    ] {
        let guest = client.get(format!("{base}{route}")).send().await.unwrap();
        assert_eq!(guest.status(), StatusCode::UNAUTHORIZED);
        let response = get(route).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::GONE);
    }
    for route in [INDEX, "/api/plex/watch-status/schedule"] {
        let response = post(route)
            .json(&json!({"action":"enable","section":7}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::GONE);
    }
    assert_eq!(
        tokio::fs::read(&old_index).await.unwrap(),
        b"obsolete-index"
    );
    assert_eq!(
        tokio::fs::read(&old_schedule).await.unwrap(),
        b"obsolete-schedule"
    );
    let switched = post("/api/settings/gateway/personal-identity")
        .json(&json!({"plexAccountId":17}))
        .send()
        .await
        .unwrap();
    assert_eq!(switched.status(), StatusCode::OK);
    assert!(!dir.join("personal-plex-watch-index.json").exists());
    assert!(!old_schedule.exists());
    let (_, refused) = crate::gateway::test_tools::invoke(
        &client,
        &base,
        "/api/gateway/v1/tools/call",
        &keys[0],
        "vision_plex_watch_status",
        json!({"section":7,"ratingKey":12}),
    )
    .await;
    assert_eq!(refused["availability"], "unavailable");
    task.abort();
    provider_task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[path = "plex_watch_tv_tests.rs"]
mod tv;

#[path = "plex_collection.rs"]
mod collection;
