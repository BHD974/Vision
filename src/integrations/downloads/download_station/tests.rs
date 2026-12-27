use super::*;

#[tokio::test]
async fn manual_link_creates_one_task_in_the_selected_dsm_folder() {
    use std::collections::HashMap;
    let app = Router::new()
            .route(INFO, post(|| async { Json(json!({"success":true,"data":{"SYNO.API.Auth":{"path":"entry.cgi","minVersion":1,"maxVersion":7},"SYNO.DownloadStation.Task":{"path":"DownloadStation/task.cgi","minVersion":1,"maxVersion":3}}})) }))
            .route(
                "/webapi/entry.cgi",
                post(|body: String| async move {
                    let fields: HashMap<_, _> = url::form_urlencoded::parse(body.as_bytes())
                        .into_owned()
                        .collect();
                    assert_eq!(fields.get("version").map(String::as_str), Some("6"));
                    match fields.get("method").map(String::as_str) {
                        Some("login") => {
                            Json(json!({"success":true,"data":{"sid":"test-session"}}))
                        }
                        Some("logout") => Json(json!({"success":true})),
                        _ => panic!("unexpected authentication request"),
                    }
                }),
            )
            .route(
                "/webapi/DownloadStation/task.cgi",
                post(|body: String| async move {
                    let fields: HashMap<_, _> = url::form_urlencoded::parse(body.as_bytes())
                        .into_owned()
                        .collect();
                    assert_eq!(fields["method"], "create");
                    assert_eq!(fields["_sid"], "test-session");
                    assert_eq!(fields["destination"], "Video/Imports");
                    assert_eq!(fields["uri"], "https://example.test/clip.mp4");
                    Json(json!({"success":true}))
                }),
            );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let dir = std::env::temp_dir().join(format!(
        "arrmanager-dsm-{}-{}",
        std::process::id(),
        address.port()
    ));
    let config = crate::router_tests::test_state(&dir);
    SETTINGS
        .save(
            &config,
            &Settings {
                url: format!("http://{address}"),
                username: "test".into(),
                password: "password".into(),
                destinations: vec!["Download".into(), "Video/Imports".into()],
            },
        )
        .await
        .unwrap();
    let payload = |destination: &str| {
        Json(AddLink {
            url: "https://example.test/clip.mp4".into(),
            destination: destination.into(),
        })
    };
    assert!(add(State(config.clone()), payload("Other")).await.is_err());
    let response = add(State(config), payload("Video/Imports")).await.unwrap();
    assert_eq!(response.0["created"], true);
    server.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[test]
fn destinations_are_dsm_shared_folder_paths() {
    assert!(valid_destination("Download"));
    assert!(valid_destination("Video/Imports"));
    for invalid in ["/volume1/Video", "Video/../Download", "Video//Imports"] {
        assert!(!valid_destination(invalid));
    }
}

#[tokio::test]
async fn dsm_method_not_found_is_reported_without_retry() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let attempts = calls.clone();
    let app = Router::new()
        .route(INFO, post(|| async { Json(json!({"success":true,"data":{"SYNO.API.Auth":{"path":"entry.cgi","minVersion":1,"maxVersion":7},"SYNO.DownloadStation.Task":{"path":"DownloadStation/task.cgi","minVersion":1,"maxVersion":3}}})) }))
        .route("/webapi/entry.cgi", post(move || {
            let calls = attempts.clone();
            async move {
                calls.fetch_add(1, Ordering::SeqCst);
                Json(json!({"success":false,"error":{"code":103}}))
            }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let config = crate::router_tests::test_state(std::path::Path::new("/unused-dsm-error-test"));
    let result = Session::connect(
        &config,
        &Settings {
            url: format!("http://{address}"),
            username: "test".into(),
            password: "secret".into(),
            destinations: vec!["Download".into()],
        },
    )
    .await;
    assert!(result.is_err());
    let message = result.err().unwrap().1 .0["error"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(message.contains("103"));
    assert!(message.contains("méthode API introuvable"));
    assert!(!message.contains("secret"));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    server.abort();
}

#[tokio::test]
async fn second_page_failure_keeps_first_page_without_leaking_task_ids() {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let app = Router::new().route(
        "/tasks",
        post(move |body: String| {
            let calls = calls.clone();
            async move {
                let fields: HashMap<_, _> = url::form_urlencoded::parse(body.as_bytes())
                    .into_owned()
                    .collect();
                assert_eq!(fields["method"], "list");
                let offset = calls.fetch_add(1, Ordering::SeqCst);
                assert_eq!(fields["offset"], offset.to_string());
                if offset == 0 {
                    Json(json!({"success":true,"data":{"offset":0,"total":2,"tasks":[
                        {"id":"private","title":"sample","size":10,"status":"waiting"}
                    ]}}))
                } else {
                    Json(json!({"success":false,"error":{"code":105}}))
                }
            }
        }),
    );
    let (base, task) = crate::router_tests::test_server(app).await;
    let config = crate::router_tests::test_state(&std::env::temp_dir());
    let client = safe_client_with_policy(&base, config.network_policy)
        .await
        .unwrap();
    let session = Session {
        client,
        base,
        sid: "test".into(),
        auth: (String::new(), String::new()),
        task_api: ("/tasks".into(), "3".into()),
    };
    let (state, items) = pagination::collect(&session).await;
    task.abort();
    assert_eq!(observed.load(Ordering::SeqCst), 2);
    assert_eq!(state, "partial");
    assert_eq!(items.len(), 1);
    assert!(!json!(items).to_string().contains("private"));
}
