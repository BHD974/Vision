use super::*;
use axum::{routing::get, Json, Router};
use serde_json::json;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[test]
fn template_lines_are_literal_and_allowlisted() {
    assert_eq!(
        render_line("𝐓𝐢𝐭𝐫𝐞 : {title}", &[("title", "{kind}")]).unwrap(),
        Some("𝐓𝐢𝐭𝐫𝐞 : {kind}".into())
    );
    assert_eq!(render_line("{title}", &[("title", "")]).unwrap(), None);
    for invalid in ["{token}", "{title", "}", "{{title}}", "{title}{secret}"] {
        assert!(render_line(invalid, &[("title", "")]).is_err());
    }
}

#[tokio::test]
async fn first_poll_is_silent_and_preserves_later_candidates() {
    let dir = std::env::temp_dir().join(format!(
        "arrmanager-gotify-poll-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let requests = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route(
        "/library/recentlyAdded",
        get({
            let requests = requests.clone();
            move || {
                let requests = requests.clone();
                async move {
                    let call = requests.fetch_add(1, Ordering::SeqCst);
                    let mut items = vec![json!({
                        "ratingKey":"1","title":"Initial","type":"movie","addedAt":100
                    })];
                    if call > 0 {
                        items.push(json!({
                            "ratingKey":"2","title":"Nouveau","type":"movie","addedAt":101
                        }));
                    }
                    Json(json!({"MediaContainer":{"Metadata":items}}))
                }
            }
        }),
    );
    let (base, task) = crate::router_tests::test_server(app).await;
    let state = crate::router_tests::test_state(&dir);
    *state.plex.write().await = Some(crate::models::RadarrSettings {
        url: base,
        api_key: "test-plex".into(),
    });
    *state.gotify.write().await = Some(crate::models::RadarrSettings {
        url: "http://127.0.0.1:1".into(),
        api_key: "never-sent".into(),
    });
    let preferences = NotificationPreferences {
        enabled: true,
        ..NotificationPreferences::default()
    };
    scan_once(&state, &preferences).await.unwrap();
    let before = snapshot_file(&state).load_or_default().await.unwrap();
    assert!(before.initialized);
    assert_eq!(before.items.len(), 1);
    scan_once(&state, &preferences).await.unwrap();
    let after = snapshot_file(&state).load_or_default().await.unwrap();
    assert_eq!(before.items, after.items);
    let ledger = delivery_file(&state).load_or_default().await.unwrap();
    assert!(ledger.records.is_empty());
    scan_once(&state, &preferences).await.unwrap();
    let ledger = delivery_file(&state).load_or_default().await.unwrap();
    assert!(ledger.records.is_empty());
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
