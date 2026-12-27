use super::*;
use axum::{
    routing::{get, post},
    Router,
};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};

#[tokio::test]
async fn confirmed_dispatch_is_single_use_state_bound_and_fail_closed() {
    let on = Arc::new(AtomicBool::new(false));
    let calls = Arc::new(AtomicUsize::new(0));
    let uncertain = Arc::new(AtomicBool::new(false));
    let observed = on.clone();
    let count = calls.clone();
    let fail = uncertain.clone();
    let off_count = calls.clone();
    let fixture = Router::new()
        .route(
            "/api/states",
            get(move || {
                let observed = observed.clone();
                async move {
                    Json(json!([{"entity_id":"light.room","state":if observed.load(Ordering::SeqCst) {"on"} else {"off"}}]))
                }
            }),
        )
        .route(
            "/api/services/light/turn_on",
            post(move |headers: HeaderMap, Json(body): Json<Value>| {
                let count = count.clone();
                let fail = fail.clone();
                async move {
                    assert_eq!(headers["authorization"], "Bearer synthetic-ha-token");
                    assert_eq!(body, json!({"entity_id":"light.room"}));
                    count.fetch_add(1, Ordering::SeqCst);
                    if fail.load(Ordering::SeqCst) {
                        StatusCode::BAD_GATEWAY
                    } else {
                        StatusCode::OK
                    }
                }
            }),
        )
        .route(
            "/api/services/light/turn_off",
            post(move |headers: HeaderMap, Json(body): Json<Value>| {
                let off_count = off_count.clone();
                async move {
                    assert_eq!(headers["authorization"], "Bearer synthetic-ha-token");
                    assert_eq!(body, json!({"entity_id":"light.room"}));
                    off_count.fetch_add(1, Ordering::SeqCst);
                    StatusCode::OK
                }
            }),
        );
    let (url, upstream) = crate::router_tests::test_server(fixture).await;
    let c = crate::router_tests::test_state(std::path::Path::new("/unused-ha-execution"));
    let home = &c.gateway.home_assistant;
    let revision = "a".repeat(32);
    *home.stored.write().await = Stored {
        revision: revision.clone(),
        connection: Some(Connection {
            url,
            token: "synthetic-ha-token".into(),
        }),
        allowed_lights: vec!["light.room".into()],
        execution_enabled: true,
    };
    let token = c.access_token.as_deref().unwrap();
    let session = |offset| {
        let payload = format!("1.{}", crate::security::session::now() + offset);
        let sig = crate::security::session::sign(token, &payload).unwrap();
        format!("arr_session={payload}.{sig}")
    };
    let cookie = session(3600);
    let other = session(7200);
    let (base, task) = crate::router_tests::test_server(crate::app::build_router(c.clone())).await;
    let client = reqwest::Client::new();
    let request = |path: &str, body: Value, cookie: &str| {
        client
            .post(format!(
                "{base}/api/settings/home-assistant/commands/{path}"
            ))
            .header("origin", &base)
            .header("cookie", cookie)
            .json(&body)
            .send()
    };
    let prepare_body =
        json!({"confirm":true,"revision":revision,"entityId":"light.room","action":"turnOn"});
    let prepare_ticket = || async {
        let response = request("prepare", prepare_body.clone(), &cookie)
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let data: Value = response.json().await.unwrap();
        data["ticket"].as_str().unwrap().to_owned()
    };
    let mut invalid = prepare_body.clone();
    invalid["entityId"] = json!("light.other");
    assert_eq!(
        request("prepare", invalid, &cookie).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    let id = prepare_ticket().await;
    let confirm = json!({"confirm":true,"ticket":id});
    assert_eq!(
        request("execute", confirm.clone(), &other)
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let response = request("execute", confirm.clone(), &cookie).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let result: Value = response.json().await.unwrap();
    assert_eq!(result["outcome"], "accepted");
    assert_eq!(result["physicalStateVerified"], false);
    assert_eq!(
        request("execute", confirm, &cookie).await.unwrap().status(),
        StatusCode::CONFLICT
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let id = prepare_ticket().await;
    on.store(true, Ordering::SeqCst);
    assert_eq!(
        request("execute", json!({"confirm":true,"ticket":id}), &cookie)
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    let response = request("prepare", prepare_body.clone(), &cookie)
        .await
        .unwrap();
    let satisfied: Value = response.json().await.unwrap();
    assert_eq!(satisfied["alreadySatisfied"], true);
    assert!(satisfied.get("ticket").is_none());
    on.store(false, Ordering::SeqCst);

    let id = prepare_ticket().await;
    home.ticket.lock().await.as_mut().unwrap().issued = Instant::now() - LIFETIME;
    assert_eq!(
        request("execute", json!({"confirm":true,"ticket":id}), &cookie)
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let id = prepare_ticket().await;
    uncertain.store(true, Ordering::SeqCst);
    let confirm = json!({"confirm":true,"ticket":id});
    let response = request("execute", confirm.clone(), &cookie).await.unwrap();
    let result: Value = response.json().await.unwrap();
    assert_eq!(result["outcome"], "uncertain");
    assert_eq!(result["retryAllowed"], false);
    assert_eq!(
        request("execute", confirm, &cookie).await.unwrap().status(),
        StatusCode::CONFLICT
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    let id = prepare_ticket().await;
    let confirm = json!({"confirm":true,"ticket":id});
    let execute_url = format!("{base}/api/settings/home-assistant/commands/execute");
    let anonymous = client
        .post(&execute_url)
        .header("origin", &base)
        .json(&confirm)
        .send()
        .await
        .unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let bearer = client
        .post(&execute_url)
        .header("origin", &base)
        .bearer_auth(token)
        .json(&confirm)
        .send()
        .await
        .unwrap();
    assert_eq!(bearer.status(), StatusCode::UNAUTHORIZED);
    let cross_origin = client
        .post(&execute_url)
        .header("origin", "https://example.invalid")
        .header("cookie", &cookie)
        .json(&confirm)
        .send()
        .await
        .unwrap();
    assert_eq!(cross_origin.status(), StatusCode::FORBIDDEN);
    let mut extra = confirm.clone();
    extra["entityId"] = json!("light.other");
    assert_eq!(
        request("execute", extra, &cookie).await.unwrap().status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    home.stored.write().await.execution_enabled = false;
    assert_eq!(
        request("execute", json!({"confirm":true,"ticket":id}), &cookie)
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    home.stored.write().await.execution_enabled = true;
    on.store(true, Ordering::SeqCst);
    let mut off = prepare_body.clone();
    off["action"] = json!("turnOff");
    let response = request("prepare", off, &cookie).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let prepared: Value = response.json().await.unwrap();
    assert_eq!(prepared["currentState"], "on");
    assert_eq!(prepared["desiredState"], "off");
    let confirm = json!({"confirm":true,"ticket":prepared["ticket"]});
    let (first, second) = tokio::join!(
        request("execute", confirm.clone(), &cookie),
        request("execute", confirm, &cookie)
    );
    let first = first.unwrap();
    let second = second.unwrap();
    let accepted = if first.status() == StatusCode::OK {
        assert_eq!(second.status(), StatusCode::CONFLICT);
        first
    } else {
        assert_eq!(first.status(), StatusCode::CONFLICT);
        assert_eq!(second.status(), StatusCode::OK);
        second
    };
    let result: Value = accepted.json().await.unwrap();
    assert_eq!(result["outcome"], "accepted");
    assert_eq!(result["physicalStateVerified"], false);
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    task.abort();
    upstream.abort();
}
