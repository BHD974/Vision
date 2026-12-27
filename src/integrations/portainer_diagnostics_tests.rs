use super::*;

fn container(id: char, state: &str, status: &str) -> Container {
    Container {
        id: id.to_string().repeat(64),
        names: vec!["/example".into()],
        image: "private.registry/example:latest".into(),
        state: state.into(),
        status: status.into(),
    }
}

#[test]
fn list_health_is_not_inferred_from_running_state() {
    let items = vec![
        container('a', "running", "Up 3 minutes"),
        container('b', "running", "Up 2 minutes (unhealthy)"),
        container('c', "exited", "Exited (137)"),
    ];
    let result = container_page(2, items, 1);
    assert_eq!(result["total"], 3);
    assert_eq!(result["diagnosticCounts"]["runningHealthUnknown"], 1);
    assert_eq!(result["diagnosticCounts"]["runningUnhealthy"], 1);
    assert_eq!(result["diagnosticCounts"]["stopped"], 1);
    assert_eq!(result["items"][0]["health"], "unhealthy");
    assert_eq!(result["executionAllowed"], false);
    assert!(!result.to_string().contains("private.registry"));
}

#[test]
fn inspect_requires_exact_identity_and_omits_raw_provider_fields() {
    let item = container('a', "running", "Up");
    let raw = json!({"Id":item.id,"RestartCount":3,"State":{
        "Status":"running","Running":true,"OOMKilled":false,"ExitCode":0,
        "Error":"private","Health":{"Status":"unhealthy","Log":[{"Output":"private"}]}},
        "Config":{"Env":["private"]},"Mounts":[{"Source":"private"}]});
    let result = detail(2, &item, &raw).unwrap();
    assert_eq!(result["container"]["status"], "runningUnhealthy");
    assert_eq!(result["restartCount"], 3);
    assert_eq!(result["runtimeErrorReported"], true);
    assert_eq!(result["restartOutcomeVerified"], false);
    assert!(!result.to_string().contains("private"));
    let mut conflicting = raw.clone();
    conflicting["State"]["Running"] = json!(false);
    assert_eq!(
        detail(2, &item, &conflicting).unwrap()["stateConflict"],
        true
    );
    assert!(detail(2, &item, &json!({"Id":"wrong","State":{}})).is_none());
    assert!(parse(json!({"containerId":"a".repeat(64)})).is_none());
    assert!(parse(json!({"environment":2,"containerId":"a".repeat(64),"offset":1})).is_none());
}

#[tokio::test]
async fn exact_diagnosis_only_reads_selected_container() {
    use axum::{routing::get, Router};

    let app = Router::new()
        .route(
            "/api/endpoints/2/docker/containers/json",
            get(|| async {
                Json(
                    json!([{"Id":"a".repeat(64),"Names":["/example"],"Image":"example",
                    "State":"running","Status":"Up"}]),
                )
            }),
        )
        .route(
            "/api/endpoints/2/docker/containers/:id/json",
            get(|Path(id): Path<String>| async move {
                assert_eq!(id, "a".repeat(64));
                Json(
                    json!({"Id":id,"RestartCount":1,"State":{"Status":"running","Running":true,
                    "Health":{"Status":"healthy"},"Error":"private"}}),
                )
            }),
        );
    let (url, task) = crate::router_tests::test_server(app).await;
    let dir = std::env::temp_dir().join(format!(
        "vision-portainer-diagnostics-{}-{}",
        std::process::id(),
        url.rsplit(':').next().unwrap()
    ));
    let c = crate::router_tests::test_state(&dir);
    SETTINGS
        .save(
            &c,
            &Settings {
                url,
                api_key: "test-token".into(),
            },
        )
        .await
        .unwrap();
    let args = parse(json!({"environment":2,"containerId":"a".repeat(64)})).unwrap();
    let result = read(&c, args).await;
    assert_eq!(result["container"]["health"], "healthy");
    assert_eq!(result["executionAllowed"], false);
    assert!(result.get("restartPreflight").is_none());
    assert!(result.get("delegationPreflight").is_none());
    assert!(result.get("networkRisk").is_none());
    assert_eq!(result["readOnly"], true);
    assert_eq!(result["stopIntent"], "unknown");
    assert!(result["riskLevel"].is_string());
    assert!(!result.to_string().contains("private"));
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[test]
fn start_time_is_canonical_and_preserves_fractional_order() {
    let before = start_stamp("2026-01-02T03:04:05.1Z").unwrap();
    let after = start_stamp("2026-01-02T03:04:05.11Z").unwrap();
    assert_eq!(before, "2026-01-02T03:04:05.100000000Z");
    assert!(after > before);
    assert_eq!(
        start_stamp("2026-01-02T03:04:05Z").as_deref(),
        Some("2026-01-02T03:04:05.000000000Z")
    );
    for raw in [
        "0001-01-01T00:00:00Z",
        "2026-02-29T00:00:00Z",
        "2026-01-02T24:00:00Z",
        "2026-01-02T03:04:05+04:00",
        "2026-01-02T03:04:05.1234567890Z",
        "2026-01-02T03:04:05.xZ",
    ] {
        assert!(start_stamp(raw).is_none());
    }
}

fn graph_row(id: char, service: &str, dependency: &str) -> Value {
    json!({"Id":id.to_string().repeat(64),"Names":[format!("/{service}")],
        "Image":"private.registry/example:latest","State":"running","Status":"Up (healthy)",
        "Labels":{"com.docker.compose.project":"private-project",
            "com.docker.compose.service":service,"com.docker.compose.depends_on":dependency,
            "private-label":"private-token"},
        "NetworkSettings":{"Networks":{"private-network":{
            "NetworkID":"e".repeat(64),"IPAddress":"private-address"}}},
        "Mounts":[{"Type":"volume","Name":"private-volume","Source":"/private/path"},
            {"Type":"bind","Source":"/private/host","Destination":"/config"}]})
}

async fn graph_fixture() -> Json<Value> {
    let a = graph_row('a', "frontend", "backend:service_started:false");
    let b = graph_row('b', "backend", "frontend:service_started:false");
    let duplicate = graph_row('c', "ambiguous", "");
    let missing = json!({"Id":"d".repeat(64),"Names":["/other"],"Image":"example",
        "State":"exited","Status":"Exited (1)"});
    Json(json!([b, duplicate, a, duplicate, missing]))
}

#[tokio::test]
async fn topology_keeps_environment_and_provenance_without_exposing_provider_fields() {
    assert!(parse(json!({"topology":true})).is_none());
    let detail = json!({"topology":true,"environment":1,"containerId":"a".repeat(64)});
    assert!(parse(detail).is_none());
    let args = parse(json!({"environment":2,"topology":true})).unwrap();
    let app = Router::new()
        .route(
            "/api/endpoints/2/docker/containers/json",
            get(graph_fixture),
        )
        .route(
            "/api/endpoints/3/docker/containers/json",
            get(graph_fixture),
        );
    let (url, task) = crate::router_tests::test_server(app).await;
    let client = Client {
        client: reqwest::Client::builder().no_proxy().build().unwrap(),
        base: url,
        key: HeaderValue::from_static("test-token"),
    };
    let report = observe(&client, args, None).await.unwrap();
    assert_eq!(report["total"], 3);
    assert_eq!(report["skipped"], 2);
    assert_eq!(report["availability"], "partial");
    assert_eq!(report["readOnly"], true);
    assert_eq!(report["executionAllowed"], false);
    assert!(report["observedAt"].as_u64().unwrap() > 0);
    let rows = &report["items"];
    assert_eq!(rows[0]["id"], "a".repeat(64));
    assert_eq!(rows[0]["links"][0]["kind"], "network");
    assert_eq!(rows[0]["links"][0]["evidence"], "confirmed");
    assert_eq!(rows[0]["links"][0]["target"], rows[1]["links"][0]["target"]);
    assert_eq!(rows[0]["links"][1]["kind"], "volume");
    assert_eq!(rows[0]["links"][2]["kind"], "service");
    assert_eq!(rows[0]["links"][3]["kind"], "dependsOn");
    assert_eq!(rows[0]["links"][3]["evidence"], "declared");
    assert_eq!(rows[0]["links"][3]["target"], rows[1]["links"][2]["target"]);
    assert_eq!(rows[1]["links"][3]["target"], rows[0]["links"][2]["target"]);
    assert_eq!(rows[0]["hiddenMounts"], 1);
    assert_eq!(rows[2]["networksKnown"], false);
    assert_eq!(rows[2]["mountsKnown"], false);
    assert_eq!(rows[2]["links"], json!([]));
    assert!(!report.to_string().contains("private"));
    let args = parse(json!({"environment":3,"topology":true})).unwrap();
    let other = observe(&client, args, None).await.unwrap();
    let network = &other["items"][0]["links"][0]["target"];
    assert_ne!(network, &rows[0]["links"][0]["target"]);
    task.abort();
}

#[test]
fn impacts_follow_declarations_across_pages_without_inventing_outages() {
    let a = graph_row('a', "front", "api:service_started:false");
    let b = graph_row('b', "api", "db:service_healthy:false");
    let mut db = graph_row('f', "db", "front:service_started:false");
    db["State"] = json!("exited");
    db["Status"] = json!("Exited (1)");
    let mut rows = vec![a, b, db];
    for n in 0..2000 {
        let mut row = graph_row('e', "other", "missing");
        row["Id"] = json!(format!("e{n:063x}"));
        rows.push(row);
    }
    let report = topology::page(2, rows.clone(), 0);
    assert_eq!(report["total"], 2003);
    assert_eq!(report["incidentSignals"], 1);
    let items = &report["items"];
    assert_eq!(items[0]["possibleImpact"]["hops"], 2);
    assert_eq!(items[1]["possibleImpact"]["hops"], 1);
    assert_eq!(items[0]["possibleImpact"]["causeVerified"], false);
    assert_eq!(items[0]["possibleImpact"]["source"], "2/service/4");
    assert_eq!(items[2]["unresolvedDependencies"], 1);
    assert!(items[2]["possibleImpact"].is_null());
    let last = topology::page(2, rows.clone(), 2000);
    assert_eq!(last["items"][2]["incidentSignal"], "stopped");
    assert_eq!(last["items"][2]["stopIntent"], "unknown");
    assert!(last["items"][2]["possibleImpact"].is_null());
    rows.push(graph_row('c', "db", ""));
    let mixed = topology::page(2, rows, 0);
    assert!(mixed["items"][0]["possibleImpact"].is_null());
    assert_eq!(mixed["items"][2]["replicaEvidenceMixed"], true);
    assert_eq!(mixed["executionAllowed"], false);
}

#[test]
fn topology_separates_manual_and_hypothetical_links_from_observed_impacts() {
    let mut front = graph_row('a', "front", "");
    front["Labels"]["vision.depends_on"] = json!("api,private-orphan");
    front["Labels"]["vision.possible_depends_on"] = json!("db");
    let api = graph_row('b', "api", "");
    let mut db = graph_row('c', "db", "");
    db["State"] = json!("dead");
    let page = topology::page(2, vec![front, api, db], 0);
    let row = &page["items"][0];
    assert_eq!(row["links"][3]["source"], "manualLabel");
    assert_eq!(row["links"][3]["target"], "2/service/2");
    assert_eq!(row["links"][4]["evidence"], "hypothesis");
    assert_eq!(row["links"][4]["target"], "2/service/3");
    assert_eq!(row["unresolvedDependencies"], 1);
    assert!(row["possibleImpact"].is_null());
    assert!(!page.to_string().contains("private"));
}

#[tokio::test]
async fn map_requires_individual_permissions_and_handles_provider_failure() {
    use crate::gateway::test_tools::{configure, invoke, key, MCP, REST};
    use axum::http::header;
    const TOOL: &str = "vision_portainer";
    let app = Router::new().route(
        "/api/endpoints/2/docker/containers/json",
        get(graph_fixture),
    );
    let (url, provider) = crate::router_tests::test_server(app).await;
    let dir = std::env::temp_dir().join(format!("map-router-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    SETTINGS
        .save(
            &c,
            &Settings {
                url,
                api_key: "test-token".into(),
            },
        )
        .await
        .unwrap();
    let token = format!("agw_{}", "a".repeat(64));
    let other = format!("agw_{}", "b".repeat(64));
    let keys = vec![
        key("map", &token, "portainer"),
        key("other", &other, "status"),
    ];
    configure(&c, keys).await;
    let (base, task) = crate::router_tests::test_server(crate::build_router(c.clone())).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let admin = format!("{base}/api/portainer/2/topology");
    let guest = client.get(&admin).bearer_auth(&token).send().await.unwrap();
    assert_eq!(guest.status(), StatusCode::UNAUTHORIZED);
    let cookie = crate::cookie_header(&c, 1, false, false).unwrap();
    let get_page = |query: &str| {
        client
            .get(format!("{admin}{query}"))
            .header(header::COOKIE, cookie.split(';').next().unwrap())
    };
    for bad in ["?offset=100001", "?action=start", "?offset=0&offset=1"] {
        let reply = get_page(bad).send().await.unwrap();
        assert_eq!(reply.status(), StatusCode::BAD_REQUEST);
    }
    let reply = get_page("").send().await.unwrap();
    assert_eq!(reply.headers()[header::CACHE_CONTROL], "no-store");
    let page: Value = reply.json().await.unwrap();
    assert_eq!(page["total"], 3);
    let input = json!({"environment":2,"topology":true});
    for path in [MCP, REST] {
        let call = |secret, args| invoke(&client, &base, path, secret, TOOL, args);
        let (status, data) = call(&token, input.clone()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(data["items"], page["items"]);
        assert_eq!(data["executionAllowed"], false);
        assert!(!data.to_string().contains("private"));
        let mut forged = input.clone();
        forged["action"] = json!("restart");
        for (secret, args, expected) in [
            (&other, input.clone(), StatusCode::FORBIDDEN),
            (&token, forged, StatusCode::BAD_REQUEST),
        ] {
            let (status, denied) = call(secret, args).await;
            if path == MCP {
                assert_eq!(denied["error"]["code"], -32602);
            } else {
                assert_eq!(status, expected);
            }
            assert!(!denied.to_string().contains("frontend"));
        }
        let (_, failed) = call(&token, json!({"environment":3,"topology":true})).await;
        assert_eq!(failed["availability"], "unavailable");
        assert_eq!(failed["items"], json!([]));
        assert_eq!(failed["executionAllowed"], false);
    }
    configure(&c, Vec::new()).await;
    for path in [MCP, REST] {
        let (status, _) = invoke(&client, &base, path, &token, TOOL, input.clone()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    task.abort();
    provider.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
