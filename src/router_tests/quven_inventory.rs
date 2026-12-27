//! Real Gateway transports against an isolated synthetic Quven provider.
use super::*;
use crate::gateway::test_tools::{configure, invoke, key, MCP, REST};
use axum::{extract::Query, http::HeaderMap, routing::get};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

const LIBRARY: &str = "12345678-1234-1234-1234-123456789abc";
const TOOL: &str = "vision_libraries";
const TOKEN: &str = "agw_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const LIMITED: &str = "agw_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn authorized(headers: &HeaderMap) -> bool {
    headers
        .get("X-Quven-Key")
        .and_then(|value| value.to_str().ok())
        == Some("qvn_fixture")
}

#[tokio::test]
async fn quven_catalogue_transport_cache_scope_and_pagination() {
    let calls = Arc::new(AtomicUsize::new(0));
    let library_calls = calls.clone();
    let item_calls = calls.clone();
    let provider = Router::new()
        .route(
            "/api/integration/v1/libraries",
            get(move |headers: HeaderMap| {
                let calls = library_calls.clone();
                async move {
                    assert!(authorized(&headers));
                    calls.fetch_add(1, Ordering::SeqCst);
                    Json(json!({"items":[{
                        "id":LIBRARY,"name":"Fixture","kind":"Movie","fileCount":101,
                        "path":"/private/fixture"
                    }]}))
                }
            }),
        )
        .route(
            "/api/integration/v1/items",
            get(
                move |headers: HeaderMap, Query(query): Query<HashMap<String, String>>| {
                    let calls = item_calls.clone();
                    async move {
                        assert!(authorized(&headers));
                        calls.fetch_add(1, Ordering::SeqCst);
                        assert_eq!(query["libraryId"], LIBRARY);
                        assert_eq!(query["kind"], "movie");
                        assert_eq!(query["pageSize"], "100");
                        let page = query["page"].parse::<u64>().unwrap();
                        if page == 3 {
                            return (StatusCode::TOO_MANY_REQUESTS, Json(json!({})));
                        }
                        let rows: Vec<_> = if page == 1 { 1..=100 } else { 101..=101 }
                            .map(|id| {
                                json!({"mediaId":format!("movie-{id}"),"kind":"Movie",
                                "title":"Fixture","fileCount":1,"path":"/private/fixture",
                                "viewer":{"name":"private-viewer"},"apiKey":"qvn_fixture"})
                            })
                            .collect();
                        (
                            StatusCode::OK,
                            Json(json!({"items":rows,"page":page,"pageSize":100,"totalCount":101})),
                        )
                    }
                },
            ),
        );
    let (url, provider_task) = test_server(provider).await;
    let dir = std::env::temp_dir().join(format!("quven-inventory-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let state = test_state(&dir);
    *state.quven.write().await = Some(RadarrSettings {
        url,
        api_key: "qvn_fixture".into(),
    });
    configure(
        &state,
        vec![
            key("catalogue", TOKEN, "libraries"),
            key("history", LIMITED, "personal_history"),
        ],
    )
    .await;
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let query = json!({"source":"quven","libraryId":LIBRARY,"kind":"movie"});
    let (code, libraries) =
        invoke(&client, &base, REST, TOKEN, TOOL, json!({"source":"quven"})).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(libraries["libraries"]["items"][0]["id"], LIBRARY);
    assert_eq!(libraries["freshness"]["source"], "providerChecked");
    assert!(!libraries.to_string().contains("/private/fixture"));
    let (code, first) = invoke(&client, &base, REST, TOKEN, TOOL, query.clone()).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(first["items"].as_array().unwrap().len(), 100);
    assert_eq!(first["nextPage"], 2);
    assert_eq!(first["freshness"]["providerRequests"], 1);
    let (code, cached) = invoke(&client, &base, MCP, TOKEN, TOOL, query.clone()).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(cached["items"], first["items"]);
    assert_eq!(cached["freshness"]["source"], "freshCache");
    assert_eq!(cached["freshness"]["providerRequests"], 0);
    for marker in ["/private/fixture", "private-viewer", "qvn_fixture"] {
        assert!(!cached.to_string().contains(marker));
    }
    let mut next = query.clone();
    next["page"] = json!(2);
    let (code, last) = invoke(&client, &base, MCP, TOKEN, TOOL, next).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(last["items"][0]["mediaId"], "movie-101");
    assert!(last["nextPage"].is_null());
    assert_eq!(last["absenceProvesMissing"], false);
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    for path in [MCP, REST] {
        let (code, denied) = invoke(&client, &base, path, LIMITED, TOOL, query.clone()).await;
        if path == MCP {
            assert_eq!(denied["error"]["code"], -32602);
        } else {
            assert_eq!(code, StatusCode::FORBIDDEN);
        }
        let (code, invalid) = invoke(
            &client,
            &base,
            path,
            TOKEN,
            TOOL,
            json!({"source":"quven","url":"invalid"}),
        )
        .await;
        if path == MCP {
            assert_eq!(invalid["error"]["code"], -32602);
        } else {
            assert_eq!(code, StatusCode::BAD_REQUEST);
        }
    }
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    let mut limited = query.clone();
    limited["page"] = json!(3);
    let (_, unavailable) = invoke(&client, &base, MCP, TOKEN, TOOL, limited.clone()).await;
    assert_eq!(unavailable["reason"], "providerRateLimited");
    let (_, blocked) = invoke(&client, &base, REST, TOKEN, TOOL, limited).await;
    assert_eq!(blocked["reason"], "providerRateLimited");
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    task.abort();
    provider_task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
