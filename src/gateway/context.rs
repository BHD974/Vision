use super::*;
use axum::extract::{Path, State};
use std::time::Duration;

const READ_TIMEOUT: Duration = Duration::from_secs(12);

/// Describes the running release and explicitly confirms that writes are unavailable.
pub(crate) async fn status() -> Json<Value> {
    Json(
        json!({"apiVersion":API_VERSION,"version":env!("CARGO_PKG_VERSION"),"service":"arrmanager","readOnly":true}),
    )
}

/// Discovers bounded read scopes and non-executing action previews.
pub(crate) async fn capabilities() -> Json<Value> {
    Json(
        json!({"apiVersion":API_VERSION,"scopes":SCOPES,"actions":{"preview":true,"execute":false},"assistant":{"builtIn":false,"paidModelRequired":false},"providers":[{"name":"quven-mcp","discoveryPath":"/api/gateway/v1/quven-mcp","requiresScope":"mcp","executionAllowed":false}]}),
    )
}

/// Reports only configuration state, never integration URLs, tokens or passwords.
pub(crate) async fn integrations(State(c): State<Shared>) -> Json<Value> {
    let (radarr, sonarr, prowlarr, plex, quven, tdarr, seerr, lidarr, rdt, gotify, deezer) = tokio::join!(
        async { c.settings.read().await.is_some() },
        async { c.sonarr.read().await.is_some() },
        async { c.prowlarr.read().await.is_some() },
        async { c.plex.read().await.is_some() },
        async { c.quven.read().await.is_some() },
        async { c.tdarr.read().await.is_some() },
        async { c.seerr.read().await.is_some() },
        async { c.lidarr.read().await.is_some() },
        async { c.rdt.read().await.is_some() },
        async { c.gotify.read().await.is_some() },
        async { c.deezer.read().await.enabled },
    );
    Json(json!({"services":[
        {"name":"radarr","configured":radarr},{"name":"sonarr","configured":sonarr},
        {"name":"prowlarr","configured":prowlarr},{"name":"plex","configured":plex},
        {"name":"quven","configured":quven},{"name":"tdarr","configured":tdarr},
        {"name":"seerr","configured":seerr},{"name":"lidarr","configured":lidarr},
        {"name":"rdt","configured":rdt},{"name":"gotify","configured":gotify},
        {"name":"deezer","configured":deezer}
    ],"probesPerformed":false}))
}

/// Lists cached Quven tool discovery without sending secrets or invoking tools.
pub(crate) async fn quven_mcp(State(c): State<Shared>) -> Json<Value> {
    let saved = c.quven_mcp.read().await;
    let available = saved
        .as_ref()
        .is_some_and(|s| s.enabled && !s.url.is_empty());
    let tools: Vec<&str> = saved
        .as_ref()
        .filter(|_| available)
        .into_iter()
        .flat_map(|s| s.tools.iter())
        .map(String::as_str)
        .collect();
    Json(
        json!({"provider":"quven-mcp","available":available,"tools":tools,
        "readOnly":true,"discoveryOnly":true,"executionAllowed":false,
        "requiresScope":"mcp","source":"saved_verified_discovery","liveProbePerformed":false}),
    )
}

fn snapshot_item(item: &Value, kind: &str) -> Value {
    if kind == "movie" {
        json!({"id":item.get("id"),"title":item.get("title"),"year":item.get("year"),
            "hasFile":item.get("hasFile"),"quality":item.get("quality"),"videoCodec":item.get("videoCodec")})
    } else {
        json!({"id":item.get("id"),"title":item.get("title"),"year":item.get("year"),
            "seasonCount":item.get("seasonCount"),"status":item.get("status")})
    }
}

fn catalog_summary(
    result: Result<Result<Json<Value>, ApiError>, tokio::time::error::Elapsed>,
    key: &str,
    kind: &str,
) -> Value {
    match result {
        Ok(Ok(Json(value))) => {
            let items = value.get(key).and_then(Value::as_array);
            json!({"availability":if items.is_some(){"confirmed"}else{"partial"},
                "count":value.get("count"),"sample":items.map(|items| items.iter().take(50)
                    .map(|item| snapshot_item(item,kind)).collect::<Vec<_>>()),
                "sampleLimit":50,"sampleOnly":true,"absenceProvesMissing":false,"searchTool":"vision_search_media"})
        }
        _ => {
            json!({"availability":"unavailable","count":null,"sample":[],"sampleLimit":50,"sampleOnly":true,"absenceProvesMissing":false,"searchTool":"vision_search_media"})
        }
    }
}

/// Reuses Radarr and Sonarr read-only catalogs but exposes an explicit path-free projection.
pub(crate) async fn libraries(State(c): State<Shared>) -> Json<Value> {
    let (movies, series, music) = tokio::join!(
        tokio::time::timeout(
            READ_TIMEOUT,
            crate::radarr_catalog::radarr_movies(State(c.clone()))
        ),
        tokio::time::timeout(
            READ_TIMEOUT,
            crate::sonarr_catalog::sonarr_series(State(c.clone()))
        ),
        tokio::time::timeout(READ_TIMEOUT, crate::app::lidarr::gateway_library_summary(c)),
    );
    let music = match music {
        Ok(Ok(value)) => value,
        _ => json!({"availability":"unavailable","count":null,"unit":"artists"}),
    };
    Json(json!({"movies":catalog_summary(movies,"movies","movie"),
        "series":catalog_summary(series,"series","series"),
        "music":music,"readOnly":true}))
}

/// Reuses the bounded Intelligence Core report without exposing upstream credentials.
pub(crate) async fn intelligence(State(c): State<Shared>) -> Json<Value> {
    match tokio::time::timeout(
        READ_TIMEOUT,
        crate::dashboard::intelligence_summary(State(c)),
    )
    .await
    {
        Ok(Ok(Json(report))) => {
            let mut value =
                serde_json::to_value(report).unwrap_or_else(|_| json!({"incomplete":true}));
            if let Some(findings) = value.get_mut("findings").and_then(Value::as_array_mut) {
                findings.truncate(50);
            }
            Json(json!({"availability":"confirmed","report":value,"sampleLimit":50}))
        }
        _ => Json(json!({"availability":"unavailable","report":null})),
    }
}

/// Reads existing sanitized history, limited by the upstream read-only service.
pub(crate) async fn activity(State(c): State<Shared>) -> Json<Value> {
    let (arr, quven) = tokio::join!(
        tokio::time::timeout(
            READ_TIMEOUT,
            crate::dashboard::dashboard_activity(State(c.clone()))
        ),
        tokio::time::timeout(READ_TIMEOUT, crate::quven::history(State(c), Path(0)))
    );
    let coverage = match quven {
        Ok(Ok(Json(page))) => {
            let value = serde_json::to_value(page).unwrap_or(Value::Null);
            quven_history_context(&value)
        }
        _ => quven_history_context(&Value::Null),
    };
    match arr {
        Ok(Ok(Json(value))) => Json(
            json!({"availability":"confirmed","sources":value.get("sources"),"quvenHistory":coverage}),
        ),
        _ => Json(json!({"availability":"unavailable","sources":null,"quvenHistory":coverage})),
    }
}

fn quven_history_context(value: &Value) -> Value {
    let coverage = value.get("coverage").filter(|v| v.is_object());
    json!({
        "availability": if value.get("items").and_then(Value::as_array).is_some() {"partial"} else {"unavailable"},
        "reportedTotal": value.get("totalCount").and_then(Value::as_u64),
        "profileCount": coverage.and_then(|v| v.get("profileCount")).and_then(Value::as_u64),
        "importedCount": coverage.and_then(|v| v.get("importedCount")).and_then(Value::as_u64),
        "recordedCount": coverage.and_then(|v| v.get("recordedCount")).and_then(Value::as_u64),
        "globalUniquePlays": null,
        "absenceProvesUnwatched": false,
        "recommendation": "Review positive playback evidence only; do not infer deletion or storage savings.",
        "confidence": "limited"
    })
}

fn queue_projection(value: &Value) -> Value {
    let Some(items) = value.as_array() else {
        return json!({"availability":"unavailable","queues":null});
    };
    let queues = items
        .iter()
        .map(|item| {
            json!({
                "source":item.get("source"),
                "availability":item.get("availability"),
                "totalRecords":item.get("totalRecords")
            })
        })
        .collect::<Vec<_>>();
    let availability = if !items.is_empty() && items.iter().all(|item| item["availability"] == "ok")
    {
        "confirmed"
    } else if items
        .iter()
        .any(|item| item["availability"] == "ok" || item["availability"] == "partial")
    {
        "partial"
    } else {
        "unavailable"
    };
    json!({"availability":availability,"queues":queues})
}

/// Returns aggregate queue counts with source-specific availability and no torrent identifiers.
pub(crate) async fn downloads(State(c): State<Shared>) -> Json<Value> {
    match tokio::time::timeout(READ_TIMEOUT, crate::downloads::queues(State(c))).await {
        Ok(Json(value)) => {
            let encoded = serde_json::to_value(value).unwrap_or(Value::Null);
            Json(queue_projection(&encoded))
        }
        _ => Json(json!({"availability":"unavailable","queues":null})),
    }
}

/// Uses existing predictive processing but returns only bounded aggregate fields.
pub(crate) async fn trends(State(c): State<Shared>) -> Json<Value> {
    match tokio::time::timeout(
        READ_TIMEOUT,
        crate::monitoring::predictive_summary(State(c)),
    )
    .await
    {
        Ok(Ok(Json(value))) => Json(json!({"availability":"confirmed",
            "queues":value.get("queues"),"storage":value.get("storage"),
            "sources":value.get("sources"),"tdarr":value.get("tdarr")})),
        _ => Json(json!({"availability":"unavailable","queues":null,"tdarr":null})),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Preview {
    kind: String,
    title: String,
}

/// Produces a textual proposal only; there is deliberately no action execution endpoint.
pub(crate) async fn preview(Json(input): Json<Preview>) -> Result<Json<Value>, ApiError> {
    let title = input.title.trim();
    if title.is_empty() || title.chars().count() > 180 {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Titre de proposition invalide",
        ));
    }
    let (source, summary) = match input.kind.as_str() {
        "film_add" => (
            "radarr",
            "Vérifier la disponibilité, les profils et les objectifs avant toute demande.",
        ),
        "seerr_request" => (
            "seerr",
            "Vérifier l'identité du média et ses règles avant toute demande.",
        ),
        "quality_review" => (
            "vision",
            "Comparer les objectifs existants à la qualité observée.",
        ),
        "storage_review" => ("vision", "Examiner les métriques avant toute optimisation."),
        _ => {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "Type de proposition inconnu",
            ))
        }
    };
    Ok(Json(
        json!({"kind":input.kind,"title":title,"source":source,
        "summary":summary,"executionAllowed":false,"requiresHumanApproval":true,
        "nextStep":"Validation dans ArrManager par un administrateur"}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn previews_cannot_execute_and_validate_input() {
        let Json(output) = preview(Json(Preview {
            kind: "film_add".into(),
            title: "Exemple".into(),
        }))
        .await
        .unwrap();
        assert_eq!(output["executionAllowed"], false);
        assert_eq!(output["requiresHumanApproval"], true);
        assert!(preview(Json(Preview {
            kind: "delete".into(),
            title: "Exemple".into()
        }))
        .await
        .is_err());
    }
    #[test]
    fn queue_projection_distinguishes_partial_and_unavailable_sources() {
        let data = json!([
            {"source":"radarr","availability":"ok","totalRecords":4,
             "items":[{"downloadId":"secret","title":"private"}]},
            {"source":"sonarr","availability":"unavailable","totalRecords":null}
        ]);
        assert_eq!(queue_projection(&json!([]))["availability"], "unavailable");
        let projected = queue_projection(&data);
        assert_eq!(projected["availability"], "partial");
        assert_eq!(projected["queues"][0]["totalRecords"], 4);
        assert!(!projected.to_string().contains("secret"));
        assert!(!projected.to_string().contains("private"));
        assert_eq!(
            queue_projection(&json!([{"availability":"unavailable"}]))["availability"],
            "unavailable"
        );
        assert_eq!(
            queue_projection(&Value::Null)["availability"],
            "unavailable"
        );
    }

    #[test]
    fn quven_context_does_not_expose_profiles_or_claim_global_counts() {
        let value = json!({"items":[{"viewer":{"name":"private"}}],
            "totalCount":12,"coverage":{"profileCount":2,"importedCount":0}});
        let projected = quven_history_context(&value);
        assert_eq!(projected["profileCount"], 2);
        assert_eq!(projected["importedCount"], 0);
        assert_eq!(projected["globalUniquePlays"], Value::Null);
        assert_eq!(projected["absenceProvesUnwatched"], false);
        assert!(!projected.to_string().contains("private"));
        assert_eq!(
            quven_history_context(&Value::Null)["availability"],
            "unavailable"
        );
    }

    #[test]
    fn catalog_projection_drops_paths_and_identifiers() {
        let safe = snapshot_item(
            &json!({"id":1,"title":"Film","path":"/secret",
            "api_key":"private","downloadId":"hash","year":2026}),
            "movie",
        )
        .to_string();
        assert!(!safe.contains("/secret"));
        assert!(!safe.contains("private"));
        assert!(!safe.contains("hash"));
    }
}
