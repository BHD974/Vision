//! Direct Plex reads over both real Gateway transports with no index.
use super::*;
use crate::gateway::test_tools::{configure, invoke, key, MCP, REST};
use axum::{extract::Query, http::HeaderMap, routing::get};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

const TOOL: &str = "vision_plex_live_catalogue";
const TOKEN: &str = "agw_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const LIMITED: &str = "agw_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

#[tokio::test]
async fn plex_live_catalogue_reads_without_indexes_and_withholds_personal_fields() {
    let calls = Arc::new(AtomicUsize::new(0));
    let sections = calls.clone();
    let pages = calls.clone();
    let details = calls.clone();
    let provider = Router::new()
        .route("/", get(|| async {
            Json(json!({"MediaContainer":{"friendlyName":"Fixture","version":"1.0",
                "machineIdentifier":"private-id","claimed":true}}))
        }))
        .route("/library/sections/7/collections", get(|| async {
            Json(json!({"MediaContainer":{"size":1,"offset":0,"totalSize":1,
                "librarySectionID":7,"Metadata":[{"ratingKey":200,"type":"collection","title":"Fixture saga"}]}}))
        }))
        .route("/library/metadata/200", get(|| async {
            Json(json!({"MediaContainer":{"size":1,"librarySectionID":7,
                "Metadata":[{"ratingKey":200,"type":"collection","childCount":1}]}}))
        }))
        .route("/library/metadata/201", get(|| async {
            Json(json!({"MediaContainer":{"size":1,"librarySectionID":7,
                "Metadata":[{"ratingKey":201,"type":"show"}]}}))
        }))
        .route("/library/metadata/201/children", get(|| async {
            Json(json!({"MediaContainer":{"size":1,"parentRatingKey":"201",
                "Metadata":[{"ratingKey":202,"type":"season"}]}}))
        }))
        .route("/library/metadata/300", get(|| async {
            Json(json!({"MediaContainer":{"size":1,"librarySectionID":7,
                "Metadata":[{"ratingKey":300,"type":"collection","childCount":1}]}}))
        }))
        .route("/library/metadata/300/children", get(|| async {
            Json(json!({"MediaContainer":{"size":0,"librarySectionID":7}}))
        }))
        .route("/library/metadata/301", get(|| async {
            Json(json!({"MediaContainer":{"size":1,"librarySectionID":7,
                "Metadata":[{"ratingKey":301,"type":"collection","childCount":0}]}}))
        }))
        .route("/library/metadata/301/children", get(|| async {
            Json(json!({"MediaContainer":{"size":0,"Metadata":null,"librarySectionID":7}}))
        }))
        .route("/library/metadata/302", get(|| async {
            Json(json!({"MediaContainer":{"size":1,"librarySectionID":7,
                "Metadata":[{"ratingKey":302,"type":"collection","childCount":1}]}}))
        }))
        .route("/library/metadata/302/children", get(|| async {
            Json(json!({"MediaContainer":{"size":0,"totalSize":0,"librarySectionID":7}}))
        }))
        .route("/library/metadata/200/children", get(|| async {
            Json(json!({"MediaContainer":{"size":1,"offset":0,"totalSize":1,
                "librarySectionID":7,"Metadata":[{"ratingKey":101,"type":"movie","title":"Fixture",
                    "viewCount":5} ]}}))
        }))
        .route("/library/sections", get(move |headers: HeaderMap| {
            let calls = sections.clone();
            async move {
                assert_eq!(headers["X-Plex-Token"], "fixture-token");
                calls.fetch_add(1, Ordering::SeqCst);
                Json(json!({"MediaContainer":{"size":1,"Directory":[{"key":"7","title":"Fixture","type":"movie","Location":[{"path":"/private"}]}]}}))
            }
        }))
        .route("/library/sections/7/all", get(move |Query(query): Query<HashMap<String, String>>| {
            let calls = pages.clone();
            async move {
                calls.fetch_add(1, Ordering::SeqCst);
                let offset = query["X-Plex-Container-Start"].parse::<u64>().unwrap();
                assert_eq!(query["X-Plex-Container-Size"], "50");
                if let Some(title) = query.get("title") {
                    assert_eq!(title, "Film & test");
                }
                let end = (offset + 50).min(101);
                let rows: Vec<_> = (offset..end).map(|id| json!({"ratingKey":id+1,"type":"movie",
                    "title":"Fixture","librarySectionID":7,"viewCount":4,"lastViewedAt":123,
                    "file":"/private","token":"fixture-token"})).collect();
                Json(json!({"MediaContainer":{"size":rows.len(),"offset":offset,"totalSize":101,
                    "librarySectionID":7,"Metadata":rows}}))
            }
        }))
        .route("/library/metadata/101,102", get(|| async {
            Json(json!({"MediaContainer":{"size":2,"librarySectionID":7,
                "Metadata":[{"ratingKey":101,"type":"movie","viewCount":3,
                    "Media":[{"videoCodec":"av1","Part":[{"file":"/private"}]}]},
                    {"ratingKey":102,"type":"movie"}]}}))
        }))
        .route("/library/metadata/101", get(move || {
            let calls = details.clone();
            async move {
                calls.fetch_add(1, Ordering::SeqCst);
                Json(json!({"MediaContainer":{"size":1,"librarySectionID":7,"Metadata":[{
                    "ratingKey":101,"type":"movie","title":"Fixture","Role":[{"tag":"Actor"}],
                    "viewCount":1,"Media":[{"videoCodec":"av1","Part":[{"file":"/private"}]}]}]}}))
            }
        }));
    let (url, provider_task) = test_server(provider).await;
    let dir = std::env::temp_dir().join(format!("plex-live-catalogue-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let state = test_state(&dir);
    *state.plex.write().await = Some(RadarrSettings {
        url,
        api_key: "fixture-token".into(),
    });
    configure(
        &state,
        vec![
            key("catalogue", TOKEN, "libraries"),
            key("limited", LIMITED, "status"),
        ],
    )
    .await;
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    for path in [MCP, REST] {
        let (_, server) = invoke(
            &client,
            &base,
            path,
            TOKEN,
            TOOL,
            json!({"operation":"server"}),
        )
        .await;
        assert_eq!(server["server"]["version"], "1.0");
        assert!(!server.to_string().contains("private-id"));
        let (_, collections) = invoke(
            &client,
            &base,
            path,
            TOKEN,
            TOOL,
            json!({"operation":"collections","section":7}),
        )
        .await;
        assert_eq!(collections["items"][0]["ratingKey"], "200");
        let (_, children) = invoke(
            &client,
            &base,
            path,
            TOKEN,
            TOOL,
            json!({"operation":"children","section":7,"ratingKey":200}),
        )
        .await;
        let (_, batch) = invoke(
            &client,
            &base,
            path,
            TOKEN,
            TOOL,
            json!({"operation":"detailsBatch","section":7,"ratingKeys":[101,102]}),
        )
        .await;
        assert_eq!(batch["observed"], 2);
        assert_eq!(
            batch["items"][0]["details"]["media"][0]["videoCodec"],
            "av1"
        );
        assert!(!batch.to_string().contains("viewCount"));
        assert!(!batch.to_string().contains("/private"));
        assert_eq!(children["items"][0]["ratingKey"], "101");
        assert!(!children.to_string().contains("viewCount"));
        for id in [300, 301, 302] {
            let (_, empty) = invoke(
                &client,
                &base,
                path,
                TOKEN,
                TOOL,
                json!({"operation":"children","section":7,"ratingKey":id}),
            )
            .await;
            assert!(empty["nextOffset"].is_null());
            if id == 300 {
                assert_eq!(empty["reason"], "invalidStructure");
            } else if id == 302 {
                assert_eq!(empty["reason"], "memberCountMismatch");
                assert_eq!(empty["memberCountEvidence"]["declaredMemberCount"], 1);
                assert_eq!(empty["memberCountEvidence"]["providerTotal"], 0);
                assert_eq!(empty["membersComplete"], false);
            } else {
                assert_eq!(empty["emptyMembersVerified"], true);
                assert_eq!(empty["membersComplete"], true);
                assert_eq!(empty["total"], 0);
            }
        }
        let (_, seasons) = invoke(
            &client,
            &base,
            path,
            TOKEN,
            TOOL,
            json!({"operation":"children","section":7,"ratingKey":201}),
        )
        .await;
        assert_eq!(seasons["items"][0]["ratingKey"], "202");
    }
    let (_, libraries) = invoke(
        &client,
        &base,
        REST,
        TOKEN,
        TOOL,
        json!({"operation":"libraries"}),
    )
    .await;
    assert_eq!(libraries["libraries"][0]["section"], 7);
    let (_, first) = invoke(
        &client,
        &base,
        MCP,
        TOKEN,
        TOOL,
        json!({"operation":"search","section":7,"query":"Film & test"}),
    )
    .await;
    assert_eq!(first["items"].as_array().unwrap().len(), 100);
    assert_eq!(first["nextOffset"], 100);
    assert_eq!(first["providerRequests"], 2);
    let (_, last) = invoke(
        &client,
        &base,
        REST,
        TOKEN,
        TOOL,
        json!({"operation":"inventory","section":7,"offset":100}),
    )
    .await;
    assert_eq!(last["items"][0]["ratingKey"], "101");
    assert!(last["nextOffset"].is_null());
    let args = json!({"operation":"details","section":7,"ratingKey":101});
    for path in [MCP, REST] {
        let (_, item) = invoke(&client, &base, path, TOKEN, TOOL, args.clone()).await;
        assert_eq!(item["items"][0]["details"]["media"][0]["videoCodec"], "av1");
        assert_eq!(item["items"][0]["details"]["actors"], json!(["Actor"]));
        for marker in ["viewCount", "lastViewedAt", "/private", "fixture-token"] {
            assert!(!item.to_string().contains(marker));
            assert!(!first.to_string().contains(marker));
        }
        let (status, denied) = invoke(&client, &base, path, LIMITED, TOOL, args.clone()).await;
        if path == MCP {
            assert_eq!(denied["error"]["code"], -32602);
        } else {
            assert_eq!(status, StatusCode::FORBIDDEN);
        }
        let (status, invalid) = invoke(
            &client,
            &base,
            path,
            TOKEN,
            TOOL,
            json!({"operation":"details","section":7,"ratingKey":101,"url":"invalid"}),
        )
        .await;
        if path == MCP {
            assert_eq!(invalid["error"]["code"], -32602);
        } else {
            assert_eq!(status, StatusCode::BAD_REQUEST);
        }
    }
    assert_eq!(calls.load(Ordering::SeqCst), 6);
    let (_, mismatch) = invoke(
        &client,
        &base,
        REST,
        TOKEN,
        TOOL,
        json!({"operation":"details","section":8,"ratingKey":101}),
    )
    .await;
    assert_eq!(mismatch["availability"], "unavailable");
    assert!(!dir.join("personal-plex-watch-index.json").exists());
    task.abort();
    provider_task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
