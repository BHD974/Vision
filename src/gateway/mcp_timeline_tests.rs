//! Exercise the real session, MCP and REST boundaries over one synthetic index.
use super::*;
use crate::gateway::test_tools::{invoke, key, MCP, REST};
use crate::gateway::{personal_identity, GatewaySettings};
use axum::http::header;

const ADMIN: &str = "/api/settings/gateway/personal-timeline";

async fn seed(c: &Shared) {
    let identity: PersonalIdentity = serde_json::from_value(json!({"plexAccountId":7})).unwrap();
    let _ = personal_identity::save(State(c.clone()), Json(identity.clone()))
        .await
        .unwrap();
    *c.plex.write().await = Some(crate::models::RadarrSettings {
        url: "http://127.0.0.1:1".into(),
        api_key: "fixture-plex".into(),
    });
    let mut events = vec![json!({"title":"undated","kind":"movie"})];
    for id in 1..=50 {
        events.push(json!({"title":"fixture-observation","kind":"movie","viewedAt":id}));
    }
    file(c, Source::Plex)
        .save(&Index {
            identity,
            connection: connection(c, Source::Plex).await.unwrap(),
            events,
            ..Index::default()
        })
        .await
        .unwrap();
}

async fn call(
    client: &reqwest::Client,
    base: &str,
    path: &str,
    token: &str,
    args: Value,
) -> (StatusCode, Value) {
    invoke(client, base, path, token, "vision_watch_history", args).await
}

#[tokio::test]
async fn timeline_keeps_sessions_and_individual_gateway_grants_separate() {
    let dir = std::env::temp_dir().join(format!("timeline-router-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    seed(&c).await;
    let token = format!("agw_{}", "a".repeat(64));
    let other = format!("agw_{}", "b".repeat(64));
    *c.gateway.settings.write().await = GatewaySettings {
        enabled: true,
        mcp_enabled: true,
        keys: vec![
            key("personal", &token, "personal_history"),
            key("aggregate", &other, "global_history"),
        ],
    };
    let cookie = crate::cookie_header(&c, 1, false, false).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let (base, task) = crate::router_tests::test_server(crate::build_router(c.clone())).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let url = format!("{base}{ADMIN}");
    let guest = client.get(&url).bearer_auth(&token).send().await.unwrap();
    assert_eq!(guest.status(), StatusCode::UNAUTHORIZED);
    let get = |query: &str| {
        client
            .get(format!("{url}{query}"))
            .header(header::COOKIE, cookie)
    };
    for bad in ["?page=200001", "?libraries=true", "?plexAccountId=7"] {
        let response = get(bad).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    let dated = get("?after=1970-01-01").send().await.unwrap();
    let dated: Value = dated.json().await.unwrap();
    assert_eq!(dated["matchedResults"], 50);
    assert!(dated["nextPage"].is_null());
    let first = get("").send().await.unwrap();
    assert_eq!(first.headers()[header::CACHE_CONTROL], "no-store");
    let page: Value = first.json().await.unwrap();
    assert_eq!(page["nextPage"], 1);
    assert_eq!(page["sourceCoverage"][0]["eventsWithUnknownDate"], 1);
    assert_eq!(page["sourceCoverage"][1]["status"], "unavailable");
    assert!(page["sourceCoverage"][1]["events"].is_null());
    let last: Value = get("?page=1").send().await.unwrap().json().await.unwrap();
    assert_eq!(last["items"][0]["title"], "undated");
    assert!(last["nextPage"].is_null());
    let args = json!({"source":"plex","combined":true,"indexed":true});
    for path in [MCP, REST] {
        let (status, report) = call(&client, &base, path, &token, args.clone()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(report["items"], page["items"]);
        let mut forged = args.clone();
        forged["libraries"] = json!(true);
        for (secret, input, expected) in [
            (&other, args.clone(), StatusCode::FORBIDDEN),
            (&token, forged, StatusCode::BAD_REQUEST),
        ] {
            let (status, denied) = call(&client, &base, path, secret, input).await;
            if path == MCP {
                assert_eq!(denied["error"]["code"], -32602);
            } else {
                assert_eq!(status, expected);
            }
            assert!(!denied.to_string().contains("fixture-observation"));
        }
    }
    c.gateway.settings.write().await.keys[0].revoked = true;
    for path in [MCP, REST] {
        let (status, _) = call(&client, &base, path, &token, args.clone()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let changed = serde_json::from_value(json!({"plexAccountId":8})).unwrap();
    let _ = personal_identity::save(State(c.clone()), Json(changed))
        .await
        .unwrap();
    let reset: Value = get("").send().await.unwrap().json().await.unwrap();
    assert_eq!(reset["items"], json!([]));
    assert_eq!(reset["availability"], "unavailable");
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

async fn recommendations_fixture(c: &Shared) -> tokio::task::JoinHandle<()> {
    use axum::routing::get;
    seed(c).await;
    let index = file(c, Source::Plex);
    let mut stored = index.load_or_default().await.unwrap();
    let event = json!({"kind":"movie","title":"private-seed","tmdbId":9001,
        "historyGenres":["Crime"],"completion":"completed"});
    stored.events = vec![event];
    index.save(&stored).await.unwrap();
    let service = axum::Router::new()
        .route("/api/v1/discover/trending", get(trending))
        .route("/api/v3/movie", get(movies));
    let (url, task) = crate::router_tests::test_server(service).await;
    let settings = crate::models::RadarrSettings {
        url,
        api_key: "fixture".into(),
    };
    *c.seerr.write().await = Some(settings.clone());
    *c.settings.write().await = Some(settings);
    let _ = crate::gateway::memory::save(
        State(c.clone()),
        Json(json!({"revision":0,"profileRevision":1,"entry":{
            "preferredGenres":["documentary"],"avoidedGenres":["horror"],"audioLanguage":"fr"
        }})),
    )
    .await
    .unwrap();
    task
}

async fn trending(uri: axum::http::Uri) -> Json<Value> {
    assert_eq!(uri.query(), Some("page=1"));
    Json(json!({"page":1,"totalPages":1,"results":[
        {"id":9001,"mediaType":"movie","title":"Already observed","genreIds":[80]},
        {"id":1,"mediaType":"movie","title":"Crime","genreIds":[80]},
        {"id":2,"mediaType":"movie","title":"Avoid","genreIds":[27,99]},
        {"id":3,"mediaType":"movie","title":"Original only","genreIds":[99],"originalLanguage":"fr"},
        {"id":4,"mediaType":"movie","title":"Local audio","genreIds":[99,99]}
    ]}))
}

async fn movies() -> Json<Value> {
    Json(json!([
        {"id":1,"tmdbId":9001,"title":"Seed","genres":["Crime"]},
        {"id":2,"tmdbId":4,"title":"Local audio","hasFile":true,"genres":["Documentary"],
            "movieFile":{"mediaInfo":{"audioLanguages":"English / French"}}}
    ]))
}

#[tokio::test]
async fn ranking_is_local_and_tracks_grants_and_erasure_across_transports() {
    let dir = std::env::temp_dir().join(format!("memory-ranking-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let provider = recommendations_fixture(&c).await;
    let token = format!("agw_{}", "c".repeat(64));
    let mut assistant = key("ranking", &token, "personal_history");
    assistant.scopes.push("libraries".into());
    assistant.scopes.push("requests".into());
    *c.gateway.settings.write().await = GatewaySettings {
        enabled: true,
        mcp_enabled: true,
        keys: vec![assistant],
    };
    let (base, task) = crate::router_tests::test_server(crate::build_router(c.clone())).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let args = json!({"source":"plex","indexed":true,"group":true,"recommend":true});
    let (status, plain) = call(&client, &base, MCP, &token, args.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(plain["matches"][0]["id"], 1);
    assert!(!plain.to_string().contains("audioLanguage"));
    c.gateway.settings.write().await.keys[0]
        .scopes
        .push("memory_read".into());
    for path in [MCP, REST] {
        let (status, report) = call(&client, &base, path, &token, args.clone()).await;
        assert_eq!(status, StatusCode::OK);
        let matches = report["matches"].as_array().unwrap();
        assert_eq!(matches.len(), 3);
        assert_eq!(matches[0]["id"], 4);
        assert_eq!(matches[0]["preferredAudioObserved"], true);
        assert_eq!(matches[0]["preferredGenreOverlap"], 1);
        assert_eq!(matches[1]["id"], 3);
        assert!(matches[1]["preferredAudioObserved"].is_null());
        assert_eq!(matches[2]["id"], 1);
        assert_eq!(report["personalHistorySentToDiscoveryProvider"], false);
        assert!(!report.to_string().contains("private-seed"));
    }
    let original = c.seerr.write().await.take();
    let (_, local) = call(&client, &base, REST, &token, args.clone()).await;
    assert_eq!(local["rankingScope"], "localMovieCatalogue");
    assert_eq!(local["matches"].as_array().unwrap().len(), 1);
    assert_eq!(local["matches"][0]["id"], 4);
    assert_eq!(local["matches"][0]["preferredAudioObserved"], true);
    assert_eq!(local["matches"][0]["unwatchedVerified"], false);
    *c.seerr.write().await = original;
    let _ = crate::gateway::memory::save(
        State(c.clone()),
        Json(json!({"revision":1,"profileRevision":1,"entry":null})),
    )
    .await
    .unwrap();
    let (_, erased) = call(&client, &base, REST, &token, args).await;
    assert_eq!(erased["matches"], plain["matches"]);
    task.abort();
    provider.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
