use super::*;
use axum::extract::State;
use std::time::Duration;

const READ_TIMEOUT: Duration = Duration::from_secs(12);

/// Reports aggregate Plex/Quven sessions without viewer, device, media paths or user identifiers.
pub(crate) async fn playback(State(c): State<Shared>) -> Json<Value> {
    let (plex, quven) = tokio::join!(
        tokio::time::timeout(READ_TIMEOUT, crate::plex::active_sessions(State(c.clone()))),
        tokio::time::timeout(READ_TIMEOUT, crate::quven::sessions(State(c.clone()))),
    );
    let plex = match plex {
        Ok(Ok(Json(value))) => json!({
            "availability":if value.get("configured").and_then(Value::as_bool)==Some(false){"unconfigured"}else if value.get("sessions").and_then(Value::as_array).is_some(){"confirmed"}else{"partial"},
            "activeSessions":value.get("sessions").and_then(Value::as_array).map(Vec::len)
        }),
        _ => json!({"availability":"unavailable","activeSessions":null}),
    };
    let quven = match quven {
        Ok(Ok(Json(value))) => {
            let value = serde_json::to_value(value).unwrap_or(Value::Null);
            json!({"availability":if value.get("items").and_then(Value::as_array).is_some(){"confirmed"}else{"partial"},"activeSessions":value.get("items").and_then(Value::as_array).map(Vec::len)})
        }
        _ => json!({"availability":"unavailable","activeSessions":null}),
    };
    Json(json!({"plex":plex,"quven":quven,"viewerDetails":false}))
}

#[path = "storage_volumes.rs"]
mod volumes;

/// Keeps the logical inventory separate from live capacity measurements.
pub(crate) async fn storage(State(c): State<Shared>) -> Json<Value> {
    let (Json(mut report), disks) = tokio::join!(inventory(c.clone()), volumes::read(&c));
    if report["availability"] == "unavailable" && disks["volumeCount"] != 0 {
        report["availability"] = json!("partial");
    }
    report["capacity"] = disks;
    Json(report)
}

async fn inventory(c: Shared) -> Json<Value> {
    match tokio::time::timeout(READ_TIMEOUT, crate::radarr_catalog::radarr_movies(State(c))).await {
        Ok(Ok(Json(value))) => {
            let inventory = value.get("storage").unwrap_or(&Value::Null);
            Json(
                json!({"availability":if inventory.is_object(){"confirmed"}else{"partial"},"source":"radarr","logicalOnly":true,
                "fileCount":inventory.get("fileCount"),"knownBytes":inventory.get("knownBytes"),
                "completeBytes":inventory.get("completeBytes"),"duplicateCount":inventory.get("duplicateCount"),
                "codecs":inventory.get("codecs"),"resolutions":inventory.get("resolutions")}),
            )
        }
        _ => Json(json!({"availability":"unavailable","source":"radarr","logicalOnly":true})),
    }
}

/// Reuses Tdarr Free read endpoints without passing raw worker or server metadata to assistants.
pub(crate) async fn tdarr(State(c): State<Shared>) -> Json<Value> {
    let (nodes, resources, ready, statistics) = tokio::join!(
        tokio::time::timeout(READ_TIMEOUT, crate::tdarr::nodes(State(c.clone()))),
        tokio::time::timeout(READ_TIMEOUT, crate::tdarr::resources(State(c.clone()))),
        tokio::time::timeout(READ_TIMEOUT, crate::tdarr::readiness(State(c.clone()))),
        tokio::time::timeout(READ_TIMEOUT, crate::tdarr::statistics(State(c))),
    );
    let nodes = match nodes {
        Ok(Ok(Json(value))) => {
            json!({"availability":"confirmed","registeredNodes":value.get("registeredNodes")})
        }
        _ => json!({"availability":"unavailable","registeredNodes":null}),
    };
    let resources = match resources {
        Ok(Ok(Json(value))) => {
            json!({"availability":"confirmed","cpuPercent":value.pointer("/os/cpuPerc"),
            "memoryUsedGB":value.pointer("/os/memUsedGB"),"memoryTotalGB":value.pointer("/os/memTotalGB")})
        }
        _ => json!({"availability":"unavailable"}),
    };
    let ready = match ready {
        Ok(Ok(Json(value))) => json!(value)["ready"].as_bool(),
        _ => None,
    };
    let metrics = match statistics {
        Ok(Ok(Json(rows))) => tdarr_metrics(&json!(rows)),
        _ => json!({"availability":"unavailable"}),
    };
    let processing = processing_evidence(&metrics);
    Json(
        json!({"nodes":nodes,"resources":resources,"dispatchReady":ready,
        "statistics":metrics,"processing":processing,"activeWorkers":null,"fileErrors":null,
        "workerDetailsAvailable":false,"fileErrorHistoryAvailable":false}),
    )
}

fn processing_evidence(statistics: &Value) -> Value {
    let staged = &statistics["metrics"]["live.staged"];
    let transcodes = &statistics["metrics"]["totals.transcodes"];
    let count = |metric: &Value| {
        metric["value"]
            .as_f64()
            .filter(|n| metric["status"] == "ok" && *n >= 0.0 && n.fract() == 0.0)
    };
    json!({"stagedFiles":count(staged),"stagedStatus":staged["status"],
        "totalTranscodes":count(transcodes),"transcodesStatus":transcodes["status"],
        "transcodesRange":"all","unobservedByFreeMetrics":[
            "activeWorkers","queueDepth","activeTranscodes","failedFiles"],
        "queueDepth":null,"activeTranscodes":null,"failedFiles":null})
}

#[cfg(test)]
#[test]
fn staging_is_not_a_queue_or_worker_count() {
    for value in [json!(null), json!(-1), json!(1.5)] {
        let data = json!({"metrics":{"live.staged":{"status":"ok","value":value}}});
        assert!(processing_evidence(&data)["stagedFiles"].is_null());
    }
    let data = json!({"metrics":{"live.staged":{"status":"ok","value":3}}});
    let report = processing_evidence(&data);
    assert_eq!(report["stagedFiles"], 3.0);
    assert!(report["totalTranscodes"].is_null());
    let totals = json!({"metrics":{"totals.transcodes":{"status":"ok","value":0}}});
    assert_eq!(processing_evidence(&totals)["totalTranscodes"], 0.0);
    assert!(report["queueDepth"].is_null());
    assert!(report["failedFiles"].is_null());
    assert!(report["activeTranscodes"].is_null());
}

fn tdarr_metrics(rows: &Value) -> Value {
    let mut metrics = serde_json::Map::new();
    let mut known = 0;
    for row in rows.as_array().into_iter().flatten() {
        let Some(id) = row["id"].as_str() else {
            continue;
        };
        let status = row["status"].as_str().unwrap_or("invalid");
        let sample = row["value"].as_f64();
        let value = sample.filter(|v| status == "ok" && *v >= 0.0);
        if value.is_some() {
            known += 1;
        }
        let unit = match row["unit"].as_str() {
            Some(u @ ("B" | "KB" | "MB" | "GB" | "TB" | "bytes" | "count")) => Some(u),
            _ => None,
        };
        let metric = json!({"status":status,"value":value,"unit":unit});
        metrics.insert(id.to_owned(), metric);
    }
    let availability = if known == 0 {
        "unavailable"
    } else if known == metrics.len() {
        "confirmed"
    } else {
        "partial"
    };
    json!({"availability":availability,"metrics":metrics,"source":"nativeCached"})
}

#[cfg(test)]
#[test]
fn tdarr_unavailable_metrics_are_not_zero_or_file_errors() {
    let report = tdarr_metrics(&json!([
        {"id":"totals.files","status":"ok","value":35,"path":"private"},
        {"id":"live.staged","status":"ok","value":0},
        {"id":"totals.healthChecks","status":"pro_required","value":5},
        {"id":"totals.transcodes","status":"error","value":42}
    ]));
    assert_eq!(report["availability"], "partial");
    assert_eq!(report["metrics"]["live.staged"]["value"], 0.0);
    assert!(report["metrics"]["totals.healthChecks"]["value"].is_null());
    assert!(report["metrics"]["totals.transcodes"]["value"].is_null());
    assert!(!report.to_string().contains("private"));
}

/// Preserves the first-page REST summary.
pub(crate) async fn requests(State(c): State<Shared>) -> Json<Value> {
    Json(requests_page(c, 1).await)
}

/// Accepts only an optional, bounded page number.
pub(super) fn request_page(args: &Value) -> Option<u32> {
    let fields = args.as_object()?;
    if fields.is_empty() {
        return Some(1);
    }
    let page = u32::try_from(fields.get("page")?.as_u64()?).ok()?;
    (fields.len() == 1 && (1..=crate::seerr::MAX_PAGE).contains(&page)).then_some(page)
}

fn request_status(value: &Value) -> &'static str {
    match value.as_u64() {
        Some(1) => "pending",
        Some(2) => "approved",
        Some(3) => "declined",
        Some(4) => "failed",
        Some(5) => "completed",
        _ => "unknown",
    }
}

fn request_item(item: &Value) -> Value {
    json!({
        "id":item["id"], "type":item["mediaType"], "mediaType":item["mediaType"],
        "tmdbId":item["tmdbId"], "status":item["status"],
        "statusLabel":request_status(&item["status"]), "is4k":item["is4k"],
        "seasons":item["seasons"],"seasonCoverageKnown":item["seasonCoverageKnown"] == true,
        "mediaStatus":item["mediaStatus"], "mediaStatus4k":item["mediaStatus4k"]
    })
}

/// Reads one page without forwarding requester accounts or service configuration.
pub(super) async fn requests_page(c: Shared, page: u32) -> Value {
    let fetch = async {
        if page == 1 {
            crate::seerr::gateway_page_one(c).await
        } else {
            crate::seerr::gateway_page(c, page).await
        }
    };
    match tokio::time::timeout(READ_TIMEOUT, fetch).await {
        Ok(Ok(value)) => {
            let items = value["results"]
                .as_array()
                .map(|rows| rows.iter().take(20).map(request_item).collect::<Vec<_>>());
            let more = value["hasMore"] == true && page < crate::seerr::MAX_PAGE;
            let next = more.then_some(page + 1);
            json!({"availability":"confirmed","results":items,"page":page,
                "hasMore":value["hasMore"],"sampleLimit":20,"nextPage":next,
                "total":value["total"],"totalPages":value["totalPages"]})
        }
        Ok(Err(_)) => json!({"availability":"unavailable","results":null}),
        Err(_) => json!({"availability":"unavailable","reason":"timeout","results":null}),
    }
}

/// Exposes only global quality groups, not per-library folder names or file paths.
pub(crate) async fn objectives(State(c): State<Shared>) -> Json<Value> {
    let (radarr, sonarr) = tokio::join!(
        crate::objectives::get_quality_objectives(State(c.clone())),
        crate::objectives::get_sonarr_objectives(State(c)),
    );
    let radarr = match radarr {
        Ok(Json(value)) => json!({"availability":"confirmed","groups":value.get("groups")}),
        _ => json!({"availability":"unavailable","groups":null}),
    };
    let sonarr = match sonarr {
        Ok(Json(value)) => json!({"availability":"confirmed","groups":value.get("groups")}),
        _ => json!({"availability":"unavailable","groups":null}),
    };
    Json(json!({"radarr":radarr,"sonarr":sonarr,"scope":"global"}))
}

#[cfg(test)]
mod request_tests {
    use super::*;

    #[test]
    fn keeps_identity_and_distinguishes_request_from_media() {
        let item = request_item(&json!({
            "mediaType":"tv","status":2,"mediaStatus":5,"tmdbId":123,
            "seasons":[{"seasonNumber":3,"status":2}],"seasonCoverageKnown":true,
            "requestedBy":{"email":"private"}
        }));
        assert_eq!(item["type"], "tv");
        assert_eq!(item["tmdbId"], 123);
        assert_eq!(item["statusLabel"], "approved");
        assert_eq!(item["mediaStatus"], 5);
        assert_eq!(item["seasons"][0]["seasonNumber"], 3);
        assert_eq!(item["seasonCoverageKnown"], true);
        assert!(!item.to_string().contains("private"));
        assert_eq!(request_status(&json!(5)), "completed");
        assert_eq!(request_status(&json!(99)), "unknown");
    }

    #[test]
    fn request_pages_are_bounded_and_strict() {
        assert_eq!(request_page(&json!({})), Some(1));
        assert_eq!(request_page(&json!({"page":2})), Some(2));
        for page in [json!(0), json!(501), json!("2"), Value::Null] {
            assert_eq!(request_page(&json!({"page":page})), None);
        }
        assert_eq!(request_page(&json!({"page":1,"user":2})), None);
    }
}
