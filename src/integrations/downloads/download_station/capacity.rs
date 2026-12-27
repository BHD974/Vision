use super::request::{exchange, Failure, Kind, Service};
use super::*;

#[path = "capacity_settings.rs"]
mod settings;

/// Recovery needs the persisted schema without access to the settings routes.
#[cfg(target_os = "linux")]
pub(crate) use settings::Connection as DsmConnection;
pub(crate) use settings::{scheduled_capacity, DSM_SETTINGS};

/// Mounts independent DSM settings inside the protected download router.
pub(super) fn settings_routes() -> Router<Shared> {
    settings::routes()
}

const LIMIT: usize = 128;
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

/// Explicit one-shot consent, without client-provided connection fields.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Consent {
    use_download_station_account: bool,
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
enum Report {
    NotConfigured,
    Unsupported,
    Denied,
    Unavailable,
    Unknown,
    Changed,
    LogoutFailed,
    Measured {
        #[serde(rename = "observedAt")]
        observed_at: u64,
        data: Value,
    },
}

impl From<Failure> for Report {
    fn from(failure: Failure) -> Self {
        match failure.kind {
            Kind::Unsupported => Self::Unsupported,
            Kind::Denied => Self::Denied,
            Kind::Unavailable => Self::Unavailable,
        }
    }
}

fn project(page: &Value) -> Report {
    let (Some(total), Some(shares)) = (page["total"].as_u64(), page["shares"].as_array()) else {
        return Report::Unknown;
    };
    if page["offset"] != 0 || total < shares.len() as u64 || shares.len() > LIMIT {
        return Report::Unknown;
    }
    let rows: Vec<_> = shares.iter().map(redact).collect();
    if rows.iter().all(Value::is_null) {
        return Report::Unknown;
    }
    Report::Measured {
        observed_at: crate::now(),
        data: json!({"total":total,"shares":rows}),
    }
}

fn redact(share: &Value) -> Value {
    let status = &share["additional"]["volume_status"];
    let Some(total) = status["totalspace"].as_u64() else {
        return Value::Null;
    };
    let Some(free) = status["freespace"].as_u64() else {
        return Value::Null;
    };
    if total == 0 || free > total || total > MAX_SAFE_INTEGER {
        return Value::Null;
    }
    json!({"additional":{"volume_status":{
        "totalspace":total,"freespace":free,"readonly":status["readonly"].as_bool()
    }}})
}

async fn measure(config: &Shared, settings: &Settings) -> Result<Report, Failure> {
    let session = Session::open(config, settings, Service::Capacity).await?;
    let result = exchange::<Value>(
        session
            .client
            .post(format!("{}{}", session.base, session.task_api.0)),
        &[
            ("api", "SYNO.FileStation.List"),
            ("version", &session.task_api.1),
            ("method", "list_share"),
            ("offset", "0"),
            ("limit", &LIMIT.to_string()),
            ("additional", r#"["volume_status"]"#),
            ("_sid", &session.sid),
        ],
    )
    .await;
    let report = result.map(|page| page.as_ref().map_or(Report::Unknown, project));
    if session.end(Service::Capacity).await.is_err() {
        return Ok(Report::LogoutFailed);
    }
    report
}

async fn inspect(config: Shared) -> Result<Report, ApiError> {
    let Some(settings) = SETTINGS.load::<Settings>(&config).await? else {
        return Ok(Report::NotConfigured);
    };
    let report = measure(&config, &settings)
        .await
        .unwrap_or_else(Report::from);
    if SETTINGS.load::<Settings>(&config).await?.as_ref() != Some(&settings) {
        return Ok(Report::Changed);
    }
    Ok(report)
}

/// Reads a single share page without exposing names or retaining observations.
pub(super) async fn read(
    State(config): State<Shared>,
    Json(consent): Json<Consent>,
) -> Result<Json<Value>, ApiError> {
    if !consent.use_download_station_account {
        return Err(invalid("Accord de lecture DSM requis"));
    }
    let permit = config
        .dsm_capacity_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| error(StatusCode::CONFLICT, "Lecture DSM déjà en cours"))?;
    // The admission permit belongs to the detached worker, not the browser.
    let report = tokio::spawn(async move {
        let _permit = permit;
        inspect(config).await
    })
    .await
    .map_err(|_| error(StatusCode::BAD_GATEWAY, "Lecture DSM interrompue"))??;
    Ok(Json(json!(report)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router_tests::{test_server, test_state};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    fn rejects_invalid_pages_and_unsafe_byte_counts() {
        for page in [
            json!({"offset":0,"total":1,"shares":[{}]}),
            json!({"offset":1,"total":1,"shares":[]}),
            json!({"offset":0,"total":129,"shares":vec![Value::Null;129]}),
        ] {
            assert!(matches!(project(&page), Report::Unknown));
        }
        for (total, free) in [(0, 0), (1, 2), (MAX_SAFE_INTEGER + 1, 1)] {
            let item =
                json!({"additional":{"volume_status":{"totalspace":total,"freespace":free}}});
            assert!(redact(&item).is_null());
        }
    }

    #[tokio::test]
    async fn capacity_is_scoped_redacted_and_logged_out_even_on_denial() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let discovery = json!({"success":true,"data":{
            "SYNO.API.Auth":{"path":"entry.cgi","minVersion":1,"maxVersion":7},
            "SYNO.FileStation.List":{"path":"entry.cgi","minVersion":2,"maxVersion":3}
        }});
        let app = Router::new()
            .route(INFO, post(move || async move { Json(discovery) }))
            .route(
                "/webapi/entry.cgi",
                post(move |body: String| async move {
                    let args: HashMap<_, _> = url::form_urlencoded::parse(body.as_bytes())
                        .into_owned()
                        .collect();
                    let index = counter.fetch_add(1, Ordering::SeqCst);
                    if index % 3 == 1 {
                        assert_eq!(args["api"], "SYNO.FileStation.List");
                        assert_eq!(args["method"], "list_share");
                        assert_eq!(args["version"], "2");
                        assert_eq!(args["_sid"], "private");
                        assert_eq!(args["additional"], r#"["volume_status"]"#);
                        assert_eq!(args["limit"], "128");
                        assert_eq!(args["offset"], "0");
                        if index > 1 {
                            return Json(json!({"success":false,"error":{"code":407}}));
                        }
                        return Json(json!({"success":true,"data":{
                            "offset":0,"total":3,"shares":[null,{"path":"private","additional":{
                                "owner":"private","volume_status":{
                                    "totalspace":100,"freespace":0,"readonly":false
                                }
                            }}]
                        }}));
                    }
                    assert_eq!(args["session"], "FileStation");
                    if index % 3 == 2 {
                        assert_eq!(args["method"], "logout");
                        assert_eq!(args["_sid"], "private");
                        return Json(json!({"success":true}));
                    }
                    assert_eq!(args["method"], "login");
                    Json(json!({"success":true,"data":{"sid":"private"}}))
                }),
            );
        let (url, task) = test_server(app).await;
        let dir = std::env::temp_dir().join(format!("capacity-{}", std::process::id()));
        let config = test_state(&dir);
        let settings = Settings {
            url,
            username: "private".into(),
            password: "private".into(),
            destinations: vec!["private".into()],
        };
        SETTINGS.save(&config, &settings).await.unwrap();
        let result = json!(inspect(config.clone()).await.unwrap());
        assert_eq!(result["state"], "measured");
        assert!(!result.to_string().contains("private"));
        let shares = &result["data"]["shares"];
        assert!(shares[0].is_null());
        assert_eq!(shares[1]["additional"]["volume_status"]["freespace"], 0);
        assert!(matches!(inspect(config).await.unwrap(), Report::Denied));
        assert_eq!(calls.load(Ordering::SeqCst), 6);
        task.abort();
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[tokio::test]
    async fn concurrent_capacity_reads_are_rejected_until_logout() {
        use tokio::sync::Notify;
        use tokio::time::{timeout, Duration};

        let started = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let ended = Arc::new(Notify::new());
        let discoveries = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route(
                INFO,
                post({
                    let discoveries = discoveries.clone();
                    move || {
                        let discoveries = discoveries.clone();
                        async move {
                            if discoveries.fetch_add(1, Ordering::SeqCst) != 0 {
                                return Json(json!({"success":false,"error":{"code":107}}));
                            }
                            Json(json!({"success":true,"data":{
                                "SYNO.API.Auth":{"path":"entry.cgi","minVersion":1,"maxVersion":6},
                                "SYNO.FileStation.List":{"path":"entry.cgi","minVersion":2,"maxVersion":2}
                            }}))
                        }
                    }
                }),
            )
            .route(
                "/webapi/entry.cgi",
                post({
                    let started = started.clone();
                    let release = release.clone();
                    let ended = ended.clone();
                    move |body: String| {
                        let started = started.clone();
                        let release = release.clone();
                        let ended = ended.clone();
                        async move {
                            let args: HashMap<_, _> = url::form_urlencoded::parse(body.as_bytes())
                                .into_owned()
                                .collect();
                            match args["method"].as_str() {
                                "login" => Json(json!({"success":true,"data":{"sid":"fixture"}})),
                                "list_share" => {
                                    started.notify_one();
                                    release.notified().await;
                                    Json(json!({"success":true,"data":{"offset":0,"total":0,"shares":[]}}))
                                }
                                "logout" => {
                                    ended.notify_one();
                                    Json(json!({"success":true}))
                                }
                                _ => Json(json!({"success":false,"error":{"code":103}})),
                            }
                        }
                    }
                }),
            );
        let (url, task) = test_server(app).await;
        let dir = std::env::temp_dir().join(format!("capacity-concurrency-{}", std::process::id()));
        let config = test_state(&dir);
        SETTINGS
            .save(
                &config,
                &Settings {
                    url,
                    username: "fixture".into(),
                    password: "fixture".into(),
                    destinations: vec!["fixture".into()],
                },
            )
            .await
            .unwrap();
        let consent = || {
            Json(Consent {
                use_download_station_account: true,
            })
        };
        let first = tokio::spawn(read(State(config.clone()), consent()));
        timeout(Duration::from_secs(3), started.notified())
            .await
            .unwrap();
        first.abort();
        let _ = first.await;
        let second = timeout(
            Duration::from_secs(3),
            read(State(config.clone()), consent()),
        )
        .await;
        release.notify_one();
        timeout(Duration::from_secs(3), ended.notified())
            .await
            .unwrap();
        let second = second.unwrap().unwrap_err();
        assert_eq!(second.0, StatusCode::CONFLICT);
        assert_eq!(discoveries.load(Ordering::SeqCst), 1);
        task.abort();
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}
