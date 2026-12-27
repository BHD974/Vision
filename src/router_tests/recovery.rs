use super::*;

#[cfg(target_os = "linux")]
#[path = "recovery_drill.rs"]
mod drill;

#[tokio::test]
async fn recovery_preview_is_admin_only_and_rejects_arbitrary_sources() {
    let dir = std::path::Path::new("/unused-test-config");
    let state = test_state(dir);
    let payload = format!("1.{}", now() + 3600);
    let signature = sign(state.access_token.as_deref().unwrap(), &payload).unwrap();
    let cookie = format!("arr_session={payload}.{signature}");
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    let catalog = format!("{base}/api/recovery/catalog");
    let preview = format!("{base}/api/recovery/plan");
    assert_eq!(
        client.get(&catalog).send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    let response = client
        .get(&catalog)
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let report: serde_json::Value = response.json().await.unwrap();
    assert_eq!(report["sources"].as_array().unwrap().len(), 7);
    assert_eq!(report["executionAllowed"], false);
    assert_eq!(report["externalSourcesSupported"], false);
    let selection =
        serde_json::json!({"sources":["personalMemory","globalPlayback","personalHistory"]});
    let send = |origin: &str, body: &serde_json::Value| {
        client
            .post(&preview)
            .header(header::ORIGIN, origin)
            .json(body)
    };
    assert_eq!(
        send(&base, &selection).send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send("https://example.invalid", &selection)
            .header(header::COOKIE, &cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    for body in [
        serde_json::json!({"sources":[]}),
        serde_json::json!({"sources":["personalMemory","personalMemory"]}),
        serde_json::json!({"sources":["../../private"]}),
        serde_json::json!({"sources":["personalMemory"],"path":"/private"}),
        serde_json::json!({"sources":["dockerSocket"]}),
        serde_json::json!({"sources":["personalMemory"],"execute":true}),
    ] {
        let response = send(&base, &body)
            .header(header::COOKIE, &cookie)
            .send()
            .await
            .unwrap();
        assert!(response.status().is_client_error());
    }
    let response = send(&base, &selection)
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let report: serde_json::Value = response.json().await.unwrap();
    assert_eq!(report["sources"][0]["id"], "personalMemory");
    assert_eq!(report["sources"][1]["snapshotMethod"], "sqliteSnapshot");
    assert_eq!(report["sources"][1]["availability"], "unknown");
    assert_eq!(report["sources"][1]["requiresVerifiedBinding"], true);
    let members = report["memberIds"].as_array().unwrap();
    assert_eq!(members.len(), 7);
    assert_eq!(
        members
            .iter()
            .filter(|member| **member == "personalIdentity")
            .count(),
        1
    );
    assert!(members.contains(&serde_json::json!("verifiedPlaybackDatabase")));
    assert_eq!(report["requiresOriginalDeploymentKey"], false);
    assert_eq!(report["credentialsExported"], false);
    let settings = send(
        &base,
        &serde_json::json!({"sources":["arrSettings","mediaSettings"]}),
    )
    .header(header::COOKIE, &cookie)
    .send()
    .await
    .unwrap();
    assert_eq!(settings.status(), StatusCode::OK);
    let settings: serde_json::Value = settings.json().await.unwrap();
    assert_eq!(settings["memberIds"].as_array().unwrap().len(), 9);
    assert_eq!(settings["requiresOriginalDeploymentKey"], true);
    assert_eq!(settings["credentialsExported"], false);
    assert_eq!(report["executionAllowed"], false);
    assert_eq!(report["backupCreated"], false);
    assert_eq!(report["consistentSnapshot"], false);
    assert_eq!(report["liveRestoreAllowed"], false);
    assert!(!report.to_string().contains("/unused-test-config"));
    task.abort();
}

#[tokio::test]
async fn recovery_rejects_bootstrap_and_bounds_preview_body() {
    let state = test_state(std::path::Path::new("/unused-test-config"));
    let token = state.access_token.clone().unwrap();
    let payload = format!("1.{}", now() + 3600);
    let signature = sign(&token, &payload).unwrap();
    let cookie = format!("arr_session={payload}.{signature}");
    let admin = state.admin.write().await.take().unwrap();
    let (base, task) = test_server(build_router(state.clone())).await;
    let client = reqwest::Client::new();
    let catalog = format!("{base}/api/recovery/catalog");
    let preview = format!("{base}/api/recovery/plan");
    let selection = serde_json::json!({"sources":["personalMemory"]});
    assert_eq!(
        client
            .get(&catalog)
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        client
            .post(&preview)
            .header(header::ORIGIN, &base)
            .bearer_auth(&token)
            .json(&selection)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    *state.admin.write().await = Some(admin);
    let response = client
        .post(&preview)
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/json")
        .body(format!("{}{}", " ".repeat(1024), selection))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let response = client
        .post(&preview)
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, &cookie)
        .json(&selection)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    task.abort();
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn recovery_execution_requires_registered_admin_origin_and_explicit_opt_in() {
    let dir = std::env::temp_dir().join(format!(
        "vision-recovery-disabled-{}-{}",
        std::process::id(),
        now()
    ));
    tokio::fs::create_dir(&dir).await.unwrap();
    let state = test_state(&dir);
    let token = state.access_token.clone().unwrap();
    let payload = format!("1.{}", now() + 3600);
    let signature = sign(&token, &payload).unwrap();
    let cookie = format!("arr_session={payload}.{signature}");
    let (base, task) = test_server(build_router(state)).await;
    let client = reqwest::Client::new();
    let url = format!("{base}/api/recovery/jobs");
    let request = serde_json::json!({
        "requestId":"a".repeat(32),"sources":["personalMemory"],"confirm":true
    });
    let send = |origin: &str, body: &serde_json::Value| {
        client.post(&url).header(header::ORIGIN, origin).json(body)
    };
    assert_eq!(
        send(&base, &request).send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send("https://example.invalid", &request)
            .header(header::COOKIE, &cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    for (destination, expected) in [
        ("sftp", StatusCode::SERVICE_UNAVAILABLE),
        ("s3", StatusCode::SERVICE_UNAVAILABLE),
        ("/tmp/repository", StatusCode::UNPROCESSABLE_ENTITY),
        ("https://example.invalid", StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let mut hostile = request.clone();
        hostile["destination"] = serde_json::json!(destination);
        assert_eq!(
            send(&base, &hostile)
                .header(header::COOKIE, &cookie)
                .send()
                .await
                .unwrap()
                .status(),
            expected
        );
    }
    let mut unconfirmed = request.clone();
    unconfirmed["confirm"] = serde_json::json!(false);
    assert_eq!(
        send(&base, &unconfirmed)
            .header(header::COOKIE, &cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send(&base, &request)
            .header(header::COOKIE, &cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    let response: serde_json::Value = client
        .get(&url)
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(response["executionEnabled"], false);
    assert_eq!(response["destinations"][0]["id"], "local");
    assert_eq!(response["destinations"][1]["id"], "sftp");
    assert_eq!(response["destinations"][2]["id"], "s3");
    assert_eq!(response["destinations"][0]["repositoryVerified"], false);
    assert_eq!(response["destinations"][0]["repositoryStatus"], "unknown");
    let probe = format!("{base}/api/recovery/destinations/probe");
    for (origin, authenticated, expected) in [
        (&base[..], false, StatusCode::UNAUTHORIZED),
        ("https://example.invalid", true, StatusCode::FORBIDDEN),
        (&base[..], true, StatusCode::SERVICE_UNAVAILABLE),
    ] {
        let mut call = client
            .post(&probe)
            .header(header::ORIGIN, origin)
            .json(&serde_json::json!({"destination":"local"}));
        if authenticated {
            call = call.header(header::COOKIE, &cookie);
        }
        assert_eq!(call.send().await.unwrap().status(), expected);
    }
    assert_eq!(response["jobs"], serde_json::json!([]));
    assert!(!dir.join("recovery-jobs.json").exists());
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[cfg(target_os = "linux")]
#[tokio::test]
#[ignore = "requires dedicated non-root isolated restic CI container"]
async fn recovery_real_runner_admin_end_to_end() {
    assert_eq!(
        std::env::var("VISION_RECOVERY_TEST_ISOLATED").as_deref(),
        Ok("1")
    );
    let dir = std::path::Path::new("/tmp/vision-recovery-integration");
    tokio::fs::create_dir(dir).await.unwrap();
    let state = test_state(dir);
    state.gateway.recovery.enable();
    tokio::fs::write(
        dir.join("personal-identity.json"),
        br#"{"plexAccountId":42,"quvenViewerId":null,"jellyfinUserId":null}"#,
    )
    .await
    .unwrap();
    let token = state.access_token.clone().unwrap();
    let payload = format!("1.{}", now() + 3600);
    let signature = sign(&token, &payload).unwrap();
    let cookie = format!("arr_session={payload}.{signature}");
    let (base, task) = test_server(build_router(state.clone())).await;
    let client = reqwest::Client::new();
    let url = format!("{base}/api/recovery/jobs");
    let mut request = serde_json::json!({
        "requestId":"b".repeat(32),"sources":["personalMemory"],"confirm":true
    });
    let send = |body: &serde_json::Value| {
        client
            .post(&url)
            .header(header::ORIGIN, &base)
            .header(header::COOKIE, &cookie)
            .json(body)
    };
    let probe = client
        .post(format!("{base}/api/recovery/destinations/probe"))
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, &cookie)
        .json(&serde_json::json!({"destination":"local"}))
        .send()
        .await
        .unwrap();
    assert_eq!(probe.status(), StatusCode::OK);
    let probe: serde_json::Value = probe.json().await.unwrap();
    assert_eq!(probe["repositoryVerified"], true);
    assert_eq!(probe["backupCreated"], false);
    assert_eq!(
        probe["identity"]["repositoryId"].as_str().unwrap().len(),
        64
    );
    assert!(!dir.join("recovery-jobs.json").exists());
    assert_eq!(
        send(&request).send().await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    request["expectedRepositoryId"] = probe["identity"]["repositoryId"].clone();
    assert_eq!(
        send(&request).send().await.unwrap().status(),
        StatusCode::ACCEPTED
    );
    let report = tokio::time::timeout(std::time::Duration::from_secs(90), async {
        loop {
            let report: serde_json::Value = client
                .get(&url)
                .header(header::COOKIE, &cookie)
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            let phase = report["jobs"][0]["phase"].as_str().unwrap();
            match phase {
                "verified" => break report,
                "accepted" | "transferring" => {
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
                _ => panic!("Synthetic job failed before verified receipt"),
            }
        }
    })
    .await
    .unwrap();
    let receipt = &report["jobs"][0]["receipt"];
    assert_eq!(report["jobs"][0]["destination"], "local");
    assert_eq!(report["jobs"][0]["dispatch"]["sha256"], receipt["sha256"]);
    assert_eq!(report["jobs"][0]["dispatch"]["bytes"], receipt["bytes"]);
    assert_eq!(report["jobs"][0]["dispatch"]["requestTagged"], true);
    assert_eq!(
        report["jobs"][0]["dispatch"]["repositoryId"],
        probe["identity"]["repositoryId"]
    );
    assert_eq!(receipt["repositoryId"], probe["identity"]["repositoryId"]);
    assert_eq!(receipt["snapshotId"].as_str().unwrap().len(), 64);
    assert_eq!(receipt["sha256"].as_str().unwrap().len(), 64);
    assert!(receipt["bytes"].as_u64().unwrap() > 0);
    super::recovery_retention::assert_real_preview(&client, &base, &cookie, dir, receipt).await;
    drill::assert_real_drill(&client, &base, &cookie, dir).await;
    let duplicate = send(&request).send().await.unwrap();
    assert_eq!(duplicate.status(), StatusCode::OK);
    let duplicate: serde_json::Value = duplicate.json().await.unwrap();
    assert_eq!(duplicate["receipt"], *receipt);
    let mut conflicting = request.clone();
    conflicting["expectedRepositoryId"] = serde_json::json!("e".repeat(64));
    assert_eq!(
        send(&conflicting).send().await.unwrap().status(),
        StatusCode::CONFLICT
    );
    let mut conflicting = request;
    conflicting["sources"] = serde_json::json!(["personalHistory"]);
    assert_eq!(
        send(&conflicting).send().await.unwrap().status(),
        StatusCode::CONFLICT
    );
    task.abort();
    let _ = task.await;
    super::recovery_acceptance::assert_reconciliation(dir, &cookie, receipt).await;
}
