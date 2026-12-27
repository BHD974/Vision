use super::*;

async fn call(c: &Shared, name: &str, args: Value) -> Value {
    let Json(response) = dispatch::dispatch(
        c.clone(),
        GrantedScopes(vec!["libraries".into()]),
        GrantedOrigin("test".into()),
        crate::gateway::auth::GrantedCredential::for_test("test-only"),
        json!({"method":"tools/call","params":{"name":name,"arguments":args}}),
        json!(1),
    )
    .await
    .unwrap();
    let raw = response["result"]["content"][0]["text"].as_str().unwrap();
    assert!(!raw.contains("private"));
    serde_json::from_str(raw).unwrap()
}

#[tokio::test]
async fn artist_and_album_pages_continue_through_scoped_dispatch() {
    use axum::{routing::get, Router};

    let app = Router::new()
        .route(
            "/api/v1/artist",
            get(|| async {
                let rows: Vec<_> = (1..=21)
                    .rev()
                    .map(|id| json!({"id":id,"artistName":format!("Group {id}"),"path":"private"}))
                    .collect();
                Json(rows)
            }),
        )
        .route(
            "/api/v1/album",
            get(
                |axum::extract::RawQuery(query): axum::extract::RawQuery| async move {
                    if query.as_deref() != Some("artistId=21") {
                        return Json(vec![]);
                    }
                    let mut rows: Vec<_> = (1..=26)
                        .rev()
                        .map(|id| json!({"id":id,"title":"Studio","artistId":21,"path":"private"}))
                        .collect();
                    rows.push(json!({"id":27,"title":"Live","artistId":21}));
                    rows.push(json!({"id":28,"title":"private","artistId":22}));
                    Json(rows)
                },
            ),
        );
    let (url, task) = crate::router_tests::test_server(app).await;
    let c = crate::router_tests::test_state(&std::env::temp_dir());
    *c.lidarr.write().await = Some(crate::models::RadarrSettings {
        url,
        api_key: "test-token".into(),
    });
    let tool = "vision_music_search";
    let mut args = json!({"query":"group"});
    let first = call(&c, tool, args.clone()).await;
    assert_eq!(first["nextOffset"], 20);
    args["offset"] = first["nextOffset"].clone();
    let last = call(&c, tool, args).await;
    assert!(last["nextOffset"].is_null());
    let id = &last["matches"][0]["id"];
    assert_eq!(id, 21);

    let tool = "vision_music_albums";
    let mut args = json!({"artistId":id,"query":"STUDIO"});
    let first = call(&c, tool, args.clone()).await;
    assert_eq!(first["matchingAlbums"], 26);
    assert_eq!(first["skipped"], 1);
    args["offset"] = first["nextOffset"].clone();
    let last = call(&c, tool, args).await;
    assert_eq!(last["matches"][0]["id"], 26);
    assert!(last["nextOffset"].is_null());
    assert_eq!(last["albumCompletionEstablished"], false);
    task.abort();
}

#[tokio::test]
async fn music_tools_reject_cross_scope_and_untrusted_arguments() {
    let c = crate::router_tests::test_state(&std::env::temp_dir());
    for (scope, name, args) in [
        ("libraries", "vision_music_history", json!({})),
        (
            "personal_history",
            "vision_music_history",
            json!({"lidarr":true}),
        ),
        (
            "personal_history",
            "vision_music_discography",
            json!({"deezerArtistId":7}),
        ),
        (
            "personal_history",
            "vision_music_albums",
            json!({"artistId":2}),
        ),
        (
            "libraries",
            "vision_music_discography",
            json!({"deezerArtistId":7,"url":"private"}),
        ),
    ] {
        let Json(response) = dispatch::dispatch(
            c.clone(),
            GrantedScopes(vec![scope.into()]),
            GrantedOrigin("test".into()),
            crate::gateway::auth::GrantedCredential::for_test("test-only"),
            json!({"method":"tools/call","params":{"name":name,"arguments":args}}),
            json!(1),
        )
        .await
        .unwrap();
        assert_eq!(response["error"]["code"], -32602);
        assert!(response.get("result").is_none());
    }
}
