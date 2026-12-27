use super::*;
use axum::{
    routing::{get, post},
    Router,
};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

fn confirmed(account_id: u64) -> RequestIntent {
    RequestIntent {
        media_type: "tv".into(),
        media_id: 42,
        is4k: false,
        server_id: None,
        root_folder: None,
        seasons: None,
        confirmation: Some(Confirmation {
            account_id,
            accepted: true,
        }),
    }
}

#[tokio::test]
async fn simultaneous_confirmations_submit_once() {
    let sent = Arc::new(AtomicUsize::new(0));
    let seen = sent.clone();
    let posted = sent.clone();
    let app = Router::new()
        .route("/api/v1/auth/me", get(|| async { Json(json!({"id": 7})) }))
        .route(
            "/api/v1/tv/42",
            get(move || {
                let counter = seen.clone();
                async move {
                    let info = if counter.load(Ordering::SeqCst) == 0 {
                        Value::Null
                    } else {
                        json!({"status": 2, "requests": [{"is4k": false}]})
                    };
                    Json(json!({"id": 42, "mediaInfo": info}))
                }
            }),
        )
        .route(
            "/api/v1/request",
            get(|| async {
                Json(json!({"pageInfo":{"page":1,"pageSize":50,"results":0},"results":[]}))
            })
            .post(move |Json(body): Json<Value>| {
                let counter = posted.clone();
                async move {
                    assert_eq!(body["mediaType"], "tv");
                    assert_eq!(body["seasons"], "all");
                    assert_eq!(body["userId"], 7);
                    counter.fetch_add(1, Ordering::SeqCst);
                    (
                        StatusCode::CREATED,
                        Json(json!({
                            "id": 99,
                            "requestedBy": {"id": 7},
                            "media": {"tmdbId": 42}
                        })),
                    )
                }
            }),
        )
        .route(
            "/api/v1/media",
            get(|| async {
                Json(json!({"pageInfo":{"page":1,"pageSize":100,"results":0},"results":[]}))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let config = crate::router_tests::test_state(std::path::Path::new("/unused-seerr-tests"));
    *config.seerr.write().await = Some(RadarrSettings {
        url: format!("http://{address}"),
        api_key: "test-key".into(),
    });
    let (first, second) = tokio::join!(
        create_request(State(config.clone()), Json(confirmed(7))),
        create_request(State(config), Json(confirmed(7)))
    );
    assert_eq!(u8::from(first.is_ok()) + u8::from(second.is_ok()), 1);
    assert_eq!(sent.load(Ordering::SeqCst), 1);
    task.abort();
}

#[tokio::test]
async fn changed_account_rejects_request_before_post() {
    let sent = Arc::new(AtomicUsize::new(0));
    let posted = sent.clone();
    let app = Router::new()
        .route("/api/v1/auth/me", get(|| async { Json(json!({"id": 8})) }))
        .route(
            "/api/v1/request",
            post(move || {
                let counter = posted.clone();
                async move {
                    counter.fetch_add(1, Ordering::SeqCst);
                    StatusCode::CREATED
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let config = crate::router_tests::test_state(std::path::Path::new("/unused-seerr-tests"));
    *config.seerr.write().await = Some(RadarrSettings {
        url: format!("http://{address}"),
        api_key: "test-key".into(),
    });
    assert!(create_request(State(config), Json(confirmed(7)))
        .await
        .is_err());
    assert_eq!(sent.load(Ordering::SeqCst), 0);
    task.abort();
}

#[tokio::test]
async fn missing_media_info_with_conflicting_request_never_posts() {
    let sent = Arc::new(AtomicUsize::new(0));
    let posted = sent.clone();
    let app = Router::new()
        .route("/api/v1/auth/me", get(|| async { Json(json!({"id": 7})) }))
        .route("/api/v1/tv/42", get(|| async { Json(json!({"id": 42})) }))
        .route(
            "/api/v1/request",
            get(|| async { Json(json!({"pageInfo":{"page":1,"pageSize":50,"results":1},"results":[{"id":1,"type":"tv","media":{"tmdbId":42}}]})) }).post(
                move || {
                    let sent = posted.clone();
                    async move {
                        sent.fetch_add(1, Ordering::SeqCst);
                        StatusCode::CREATED
                    }
                },
            ),
        )
        .route(
            "/api/v1/media",
            get(|| async {
                Json(json!({"pageInfo":{"page":1,"pageSize":100,"results":0},"results":[]}))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let config = crate::router_tests::test_state(std::path::Path::new("/unused-seerr-tests"));
    *config.seerr.write().await = Some(RadarrSettings {
        url: format!("http://{address}"),
        api_key: "test-key".into(),
    });
    assert!(create_request(State(config), Json(confirmed(7)))
        .await
        .is_err());
    assert_eq!(sent.load(Ordering::SeqCst), 0);
    task.abort();
}

#[tokio::test]
async fn incomplete_request_identity_never_posts() {
    let sent = Arc::new(AtomicUsize::new(0));
    let posted = sent.clone();
    let app = Router::new()
        .route("/api/v1/auth/me", get(|| async { Json(json!({"id": 7})) }))
        .route("/api/v1/tv/42", get(|| async { Json(json!({"id": 42})) }))
        .route(
            "/api/v1/request",
            get(|| async { Json(json!({"pageInfo":{"page":1,"pageSize":50,"results":1},"results":[{"id":1,"type":"tv","media":{}}]})) }).post(move || {
                let sent = posted.clone();
                async move {
                    sent.fetch_add(1, Ordering::SeqCst);
                    StatusCode::CREATED
                }
            }),
        )
        .route(
            "/api/v1/media",
            get(|| async {
                Json(json!({"pageInfo":{"page":1,"pageSize":100,"results":0},"results":[]}))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let config = crate::router_tests::test_state(std::path::Path::new("/unused-seerr-tests"));
    *config.seerr.write().await = Some(RadarrSettings {
        url: format!("http://{address}"),
        api_key: "test-key".into(),
    });
    assert!(create_request(State(config), Json(confirmed(7)))
        .await
        .is_err());
    assert_eq!(sent.load(Ordering::SeqCst), 0);
    task.abort();
}

#[tokio::test]
async fn missing_media_info_without_request_is_still_unknown() {
    let sent = Arc::new(AtomicUsize::new(0));
    let posted = sent.clone();
    let app = Router::new()
        .route("/api/v1/auth/me", get(|| async { Json(json!({"id": 7})) }))
        .route("/api/v1/tv/42", get(|| async { Json(json!({"id": 42})) }))
        .route(
            "/api/v1/request",
            get(|| async {
                Json(json!({"pageInfo":{"page":1,"pageSize":50,"results":1},"results":[]}))
            })
            .post(move || {
                let sent = posted.clone();
                async move {
                    sent.fetch_add(1, Ordering::SeqCst);
                    StatusCode::CREATED
                }
            }),
        )
        .route(
            "/api/v1/media",
            get(|| async {
                Json(json!({"pageInfo":{"page":1,"pageSize":100,"results":0},"results":[]}))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let config = crate::router_tests::test_state(std::path::Path::new("/unused-seerr-tests"));
    *config.seerr.write().await = Some(RadarrSettings {
        url: format!("http://{address}"),
        api_key: "test-key".into(),
    });
    assert!(create_request(State(config), Json(confirmed(7)))
        .await
        .is_err());
    assert_eq!(sent.load(Ordering::SeqCst), 0);
    task.abort();
}

#[tokio::test]
async fn missing_media_info_with_complete_empty_registry_can_preview() {
    let app = Router::new()
        .route("/api/v1/auth/me", get(|| async { Json(json!({"id": 7})) }))
        .route("/api/v1/tv/42", get(|| async { Json(json!({"id": 42})) }))
        .route(
            "/api/v1/request",
            get(|| async {
                Json(json!({"pageInfo":{"page":1,"pageSize":50,"results":0},"results":[]}))
            }),
        )
        .route(
            "/api/v1/media",
            get(|| async {
                Json(json!({"pageInfo":{"page":1,"pageSize":100,"results":0},"results":[]}))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let config = crate::router_tests::test_state(std::path::Path::new("/unused-seerr-tests"));
    *config.seerr.write().await = Some(RadarrSettings {
        url: format!("http://{address}"),
        api_key: "test-key".into(),
    });
    let result = validate_intent(State(config), Json(confirmed(7))).await;
    assert!(result.is_ok());
    task.abort();
}

#[tokio::test]
async fn incomplete_or_conflicting_media_registry_is_never_treated_as_available() {
    let cases = [
        (
            json!({"pageInfo":{"page":1,"pageSize":100,"results":1},
                "results":[{"id":11,"tmdbId":42,"mediaType":"tv"}]}),
            false,
        ),
        (
            json!({"pageInfo":{"page":1,"pageSize":100,"results":2},
                "results":[{"id":11,"tmdbId":99,"mediaType":"movie"}]}),
            false,
        ),
        (
            json!({"pageInfo":{"page":1,"pageSize":100,"results":2},
            "results":[
                {"id":11,"tmdbId":99,"mediaType":"movie"},
                {"id":11,"tmdbId":88,"mediaType":"tv"}
            ]}),
            false,
        ),
        (
            json!({"pageInfo":{"page":1,"pageSize":100,"results":1},
                "results":[{"id":11,"tmdbId":99,"mediaType":"movie"}]}),
            true,
        ),
    ];
    for (registry, available) in cases {
        let app = Router::new()
            .route("/api/v1/auth/me", get(|| async { Json(json!({"id": 7})) }))
            .route("/api/v1/tv/42", get(|| async { Json(json!({"id": 42})) }))
            .route(
                "/api/v1/request",
                get(|| async {
                    Json(json!({"pageInfo":{"page":1,"pageSize":50,"results":0},"results":[]}))
                }),
            )
            .route(
                "/api/v1/media",
                get(move || {
                    let response = registry.clone();
                    async move { Json(response) }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let config = crate::router_tests::test_state(std::path::Path::new("/unused-seerr-tests"));
        *config.seerr.write().await = Some(RadarrSettings {
            url: format!("http://{address}"),
            api_key: "test-key".into(),
        });
        assert_eq!(
            validate_intent(State(config), Json(confirmed(7)))
                .await
                .is_ok(),
            available
        );
        task.abort();
    }
}
