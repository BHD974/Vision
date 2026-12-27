use super::*;

/// Called only from the actual isolated Restic administrator fixture.
pub(super) async fn assert_real_drill(
    client: &reqwest::Client,
    base: &str,
    cookie: &str,
    dir: &std::path::Path,
) {
    let url = format!("{base}/api/recovery/jobs/drill");
    let request = serde_json::json!({"requestId":"b".repeat(32),"confirm":true});
    let send = |origin: &str, body: &serde_json::Value| {
        client.post(&url).header(header::ORIGIN, origin).json(body)
    };
    assert_eq!(
        send(base, &request).send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send("https://example.invalid", &request)
            .header(header::COOKIE, cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let mut unconfirmed = request.clone();
    unconfirmed["confirm"] = serde_json::json!(false);
    assert_eq!(
        send(base, &unconfirmed)
            .header(header::COOKIE, cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    for (body, expected) in [
        (
            serde_json::json!({"requestId":"c".repeat(32),"confirm":true}),
            StatusCode::CONFLICT,
        ),
        (
            serde_json::json!({"requestId":"b".repeat(32),"confirm":true,"path":"/config"}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        assert_eq!(
            send(base, &body)
                .header(header::COOKIE, cookie)
                .send()
                .await
                .unwrap()
                .status(),
            expected
        );
    }
    let path = dir.join("personal-identity.json");
    let active = tokio::fs::read(&path).await.unwrap();
    let status: serde_json::Value = client
        .get(format!("{base}/api/recovery/jobs"))
        .header(header::COOKIE, cookie)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(status["restoreDrillEnabled"], true);
    assert_eq!(
        status["restoreDrillEligibleIds"],
        serde_json::json!(["b".repeat(32)])
    );
    let journal_path = dir.join("recovery-jobs.json");
    let journal = tokio::fs::read(&journal_path).await.unwrap();
    let response = send(base, &request)
        .header(header::COOKIE, cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let response: serde_json::Value = response.json().await.unwrap();
    assert_eq!(
        response["evidence"]["members"],
        serde_json::json!(["personalIdentity"])
    );
    assert_eq!(response["evidence"]["isolatedReadbackVerified"], true);
    assert_eq!(response["evidence"]["liveRestoreAllowed"], false);
    assert_eq!(response["persistentRestore"], false);
    assert!(!response.to_string().contains("plexAccountId"));
    assert_eq!(tokio::fs::read(&path).await.unwrap(), active);
    assert_eq!(tokio::fs::read(journal_path).await.unwrap(), journal);
}
