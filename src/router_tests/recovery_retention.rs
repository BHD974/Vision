#![cfg(target_os = "linux")]
use super::*;
use serde_json::{json, Value};

#[tokio::test]
async fn retention_requires_admin_origin_and_opt_in() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let token = state.access_token.clone().unwrap();
    let payload = format!("1.{}", now() + 3600);
    let signature = sign(&token, &payload).unwrap();
    let cookie = format!("arr_session={payload}.{signature}");
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    let url = format!("{base}/api/recovery/retention/preview");
    let policy = json!({
        "destination":"local","expectedRepositoryId":"a".repeat(64),
        "policy":{"daily":7,"weekly":4,"monthly":12}
    });
    let send =
        |origin: &str, body: &Value| client.post(&url).header(header::ORIGIN, origin).json(body);
    assert_eq!(
        send(&base, &policy).send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send("https://example.invalid", &policy)
            .header(header::COOKIE, &cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(&base, &policy)
            .header(header::COOKIE, &cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    for (field, bad) in [
        ("expectedRepositoryId", json!("short")),
        ("policy", json!({"daily":0,"weekly":4,"monthly":12})),
        ("policy", json!({"daily":366,"weekly":4,"monthly":12})),
    ] {
        let mut invalid = policy.clone();
        invalid[field] = bad;
        assert_eq!(
            send(&base, &invalid)
                .header(header::COOKIE, &cookie)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::BAD_REQUEST
        );
    }
    task.abort();
}

pub(super) async fn assert_real_preview(
    client: &reqwest::Client,
    base: &str,
    cookie: &str,
    dir: &std::path::Path,
    receipt: &Value,
) {
    let journal_before = tokio::fs::read(dir.join("recovery-jobs.json"))
        .await
        .unwrap();
    let preview = client
        .post(format!("{base}/api/recovery/retention/preview"))
        .header(header::ORIGIN, base)
        .header(header::COOKIE, cookie)
        .json(&json!({
            "destination":"local","expectedRepositoryId":receipt["repositoryId"],
            "policy":{"daily":7,"weekly":4,"monthly":12}
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(preview.status(), StatusCode::OK);
    let preview: Value = preview.json().await.unwrap();
    assert_eq!(preview["advisoryOnly"], true);
    assert_eq!(preview["deletionAllowed"], false);
    assert_eq!(
        preview["preview"]["keepIds"],
        json!([receipt["snapshotId"]])
    );
    assert_eq!(preview["preview"]["outsidePolicyIds"], json!([]));
    assert_eq!(
        tokio::fs::read(dir.join("recovery-jobs.json"))
            .await
            .unwrap(),
        journal_before
    );
}
