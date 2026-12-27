use super::*;
use crate::gateway::test_tools::{configure, invoke, key, MCP, REST};

pub(super) fn provider() -> Router {
    Router::new()
        .route(
            "/library/sections/8/all",
            get(|Query(query): Query<HashMap<String, String>>| async move {
                assert_eq!(query["type"], "2");
                Json(json!({"MediaContainer":{"size":2,"offset":0,"totalSize":2,"librarySectionID":8,
                    "Metadata":[{"ratingKey":21,"type":"show","leafCount":10,"viewedLeafCount":4,
                        "Genre":[{"tag":"Fantasy"}]},
                        {"ratingKey":22,"type":"show","leafCount":8}]}}))
            }),
        )
        .route(
            "/library/metadata/21,22",
            get(|| async {
                Json(json!({"MediaContainer":{"size":2,"librarySectionID":8,"Metadata":[
                    {"ratingKey":21,"type":"show","Genre":[{"tag":"Isekaï"}],"Country":[{"tag":"Japan"}]},
                    {"ratingKey":22,"type":"show","Genre":[{"tag":"Ecchi"}],"viewCount":4}
                ]}}))
            }),
        )
        .route(
            "/library/metadata/21/children",
            get(|| async {
                Json(json!({"MediaContainer":{"size":1,"offset":0,"totalSize":1,"parentRatingKey":21,
                    "Metadata":[{"ratingKey":31,"type":"season","index":2,"parentIndex":1,"leafCount":2,"viewedLeafCount":1}]}}))
            }),
        )
        .route(
            "/library/metadata/31",
            get(|| async {
                Json(json!({"MediaContainer":{"size":1,"librarySectionID":8,
                    "Metadata":[{"ratingKey":31,"type":"season"}]}}))
            }),
        )
        .route(
            "/library/metadata/31/children",
            get(|| async {
                Json(json!({"MediaContainer":{"size":2,"offset":0,"totalSize":2,"parentRatingKey":31,
                    "Metadata":[{"ratingKey":41,"type":"episode","index":1,"parentIndex":2,"viewCount":1},
                        {"ratingKey":42,"type":"episode","index":2,"parentIndex":2}]}}))
            }),
        )
}

#[tokio::test]
async fn exact_tv_status_is_live_and_owner_scoped_over_both_transports() {
    let dir = std::env::temp_dir().join(format!("plex-watch-tv-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let (url, provider, _) = fixture().await;
    let c = test_state(&dir);
    *c.plex.write().await = Some(RadarrSettings {
        url,
        api_key: "owner-fixture".into(),
    });
    let cookie = cookie_header(&c, 1, false, false).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let (base, task) = test_server(build_router(c.clone())).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let reply = client
        .post(format!("{base}/api/settings/gateway/personal-identity"))
        .header(header::COOKIE, cookie)
        .header(header::ORIGIN, &base)
        .json(&json!({"plexAccountId":1}))
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), StatusCode::OK);
    let token = "agw_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let limited = "agw_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    configure(
        &c,
        vec![
            key("tv", token, "personal_history"),
            key("limited", limited, "libraries"),
        ],
    )
    .await;
    for path in [MCP, REST] {
        let (status, data) = invoke(
            &client,
            &base,
            path,
            token,
            "vision_plex_watch_status",
            json!({"section":8,"ratingKey":21}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(data["items"][0]["watchStatus"], "partiallyWatched");
        assert_eq!(data["items"][0]["viewedLeafCount"], 4);
        assert_eq!(data["items"][0]["leafCount"], 10);
        assert_eq!(data["persisted"], false);
        assert_eq!(data["establishesCompletion"], false);
        let (_, series) = invoke(
            &client,
            &base,
            path,
            token,
            "vision_plex_watch_status",
            json!({"section":8,"seriesInventory":true,"genres":["Fantasy"]}),
        )
        .await;
        assert_eq!(series["items"][0]["watchStatus"], "partiallyWatched");
        assert_eq!(series["items"][0]["genreMatch"], true);
        assert!(series["items"][1]["genreMatch"].is_null());
        let (_, exact_genres) = invoke(
            &client,
            &base,
            path,
            token,
            "vision_plex_watch_status",
            json!({"section":8,"seriesInventory":true,"genreDetails":true,
                "genres":["Isekai","Isekaï","Fantasy","Fantastique","Ecchi","VRMMO","Manga","Animation"]}),
        )
        .await;
        assert_eq!(exact_genres["items"][0]["genreMatch"], true);
        assert_eq!(
            exact_genres["items"][0]["metadata"]["genres"],
            json!(["Isekaï"])
        );
        assert_eq!(
            exact_genres["items"][0]["inventoryGenres"],
            json!(["Fantasy"])
        );
        assert_eq!(exact_genres["items"][0]["watchStatus"], "partiallyWatched");
        assert_eq!(exact_genres["items"][1]["watchStatus"], "unknown");
        assert_eq!(exact_genres["items"][1]["genreMatch"], true);
        assert_eq!(exact_genres["genreMatchScope"], "exactMetadata");
        assert_eq!(exact_genres["providerRequests"], 10);
        assert_eq!(exact_genres["metadataFilterCoverageComplete"], true);
        let (_, seasons) = invoke(
            &client,
            &base,
            path,
            token,
            "vision_plex_watch_status",
            json!({"section":8,"parentRatingKey":21}),
        )
        .await;
        assert_eq!(seasons["items"][0]["watchStatus"], "partiallyWatched");
        assert_eq!(seasons["items"][0]["seasonNumber"], 2);
        let (_, episodes) = invoke(
            &client,
            &base,
            path,
            token,
            "vision_plex_watch_status",
            json!({"section":8,"parentRatingKey":31}),
        )
        .await;
        assert_eq!(episodes["items"][0]["watchStatus"], "watched");
        assert_eq!(episodes["items"][1]["watchStatus"], "unknown");
        assert_eq!(episodes["items"][1]["index"], 2);
        assert_eq!(episodes["items"][1]["seasonNumber"], 2);
        for args in [
            json!({"section":8,"seriesInventory":true}),
            json!({"section":8,"parentRatingKey":31}),
        ] {
            let (_, denied) = invoke(
                &client,
                &base,
                path,
                limited,
                "vision_plex_watch_status",
                args,
            )
            .await;
            assert!(!denied.to_string().contains("watchStatus"));
        }
        let (_, wrong_section) = invoke(
            &client,
            &base,
            path,
            token,
            "vision_plex_watch_status",
            json!({"section":7,"ratingKey":21}),
        )
        .await;
        assert_eq!(wrong_section["availability"], "unavailable");
    }
    assert!(!dir.join("personal-plex-watch-index.json").exists());
    task.abort();
    provider.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
