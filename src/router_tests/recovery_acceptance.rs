#![cfg(target_os = "linux")]
use super::*;
use serde_json::{json, Value};

async fn read_report(client: &reqwest::Client, base: &str, cookie: &str) -> Value {
    client
        .get(format!("{base}/api/recovery/jobs"))
        .header(header::COOKIE, cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap()
}

async fn write_fixture(path: &std::path::Path, journal: &Value) {
    tokio::fs::write(path, serde_json::to_vec(journal).unwrap())
        .await
        .unwrap();
}

// Reproduce persisted pre-receipt state only in the dedicated disposable fixture.
pub(super) async fn assert_reconciliation(dir: &std::path::Path, cookie: &str, receipt: &Value) {
    let path = dir.join("recovery-jobs.json");
    let restarted = test_state(dir);
    restarted.gateway.recovery.enable();
    let (base, task) = test_server(build_router(restarted.clone())).await;
    let client = reqwest::Client::new();
    let report = read_report(&client, &base, cookie).await;
    assert_eq!(report["jobs"][0]["phase"], "verified");
    assert_eq!(report["jobs"][0]["receipt"], *receipt);
    assert_eq!(report["reconciliationRequired"], false);
    let original: Value = serde_json::from_slice(&tokio::fs::read(&path).await.unwrap()).unwrap();
    let mut interrupted = original.clone();
    interrupted["jobs"][0]["phase"] = json!("transferring");
    interrupted["jobs"][0]["receipt"] = Value::Null;
    write_fixture(&path, &interrupted).await;
    let report = read_report(&client, &base, cookie).await;
    assert_eq!(report["jobs"][0]["phase"], "uncertain");
    assert_eq!(report["reconciliationRequired"], true);
    let persisted: Value = serde_json::from_slice(&tokio::fs::read(&path).await.unwrap()).unwrap();
    assert_eq!(persisted, interrupted);
    let request_id = &original["jobs"][0]["id"];
    let send = |route: &str, body: &Value| {
        client
            .post(format!("{base}/api/recovery/jobs/{route}"))
            .header(header::ORIGIN, &base)
            .header(header::COOKIE, cookie)
            .json(body)
    };
    let discover = json!({"requestId":request_id,"confirm":true});
    assert_eq!(
        client
            .post(format!("{base}/api/recovery/jobs/reconcile"))
            .header(header::ORIGIN, &base)
            .json(&discover)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        client
            .post(format!("{base}/api/recovery/jobs/reconcile"))
            .header(header::ORIGIN, "https://example.invalid")
            .header(header::COOKIE, cookie)
            .json(&discover)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let admin = restarted.admin.write().await.take().unwrap();
    assert_eq!(
        send("reconcile", &discover).send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    *restarted.admin.write().await = Some(admin);
    let bad_snapshot = json!({
        "requestId":request_id,"snapshotId":"e".repeat(64),"confirm":true
    });
    assert_eq!(
        send("reconcile", &bad_snapshot)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(
        read_report(&client, &base, cookie).await["jobs"][0]["phase"],
        "uncertain"
    );
    let reconciled: Value = send("reconcile", &discover)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(reconciled["phase"], "verified");
    assert_eq!(reconciled["receipt"], *receipt);
    let mut missing = interrupted["jobs"][0].clone();
    missing["id"] = json!("c".repeat(32));
    missing["phase"] = json!("uncertain");
    let mut two_jobs = json!({"schema":1,"jobs":[reconciled,missing]});
    write_fixture(&path, &two_jobs).await;
    let missing_request = json!({"requestId":"c".repeat(32),"confirm":true});
    let result: Value = send("reconcile", &missing_request)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(result["discovery"]["status"], "missing");
    assert_eq!(result["job"]["phase"], "uncertain");
    // Closure requires no reachable runner, even for an unavailable destination.
    two_jobs["jobs"][1]["destination"] = json!("sftp");
    write_fixture(&path, &two_jobs).await;
    let closure = json!({
        "requestId":"c".repeat(32),"reason":"repositoryUnavailable","confirm":true
    });
    assert_eq!(
        send("reconcile", &missing_request)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    let closed: Value = send("close", &closure)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(closed["phase"], "closedUnverified");
    assert_eq!(closed["dispatch"], two_jobs["jobs"][1]["dispatch"]);
    assert!(closed["receipt"].is_null());
    let duplicate: Value = send("close", &closure)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(duplicate, closed);
    let mut conflicting = closure;
    conflicting["reason"] = json!("operatorAbandoned");
    assert_eq!(
        send("close", &conflicting).send().await.unwrap().status(),
        StatusCode::CONFLICT
    );
    task.abort();
    let _ = task.await;
    let restarted = test_state(dir);
    let axum::Json(report) = crate::storage::recovery_jobs::status(axum::extract::State(restarted))
        .await
        .unwrap();
    assert_eq!(report["jobs"][0]["receipt"], *receipt);
    assert_eq!(report["jobs"][1], closed);
    assert_eq!(report["reconciliationRequired"], false);
}
