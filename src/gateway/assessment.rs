use super::*;
use axum::{
    extract::{Query, State},
    Extension,
};
use std::time::Duration;

#[path = "assessment_coverage.rs"]
mod coverage;
use coverage::integration_status;

const CONTEXT_TIMEOUT: Duration = Duration::from_secs(12);
const MAX_SIGNALS: usize = 12;

/// Restricts the global context to validated detail levels.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ContextQuery {
    pub(super) detail: Option<String>,
}

fn safe_finding(item: &Value) -> Value {
    json!({
        "kind":item.get("kind"),"severity":item.get("severity"),
        "confidence":item.get("confidence"),"availability":item.get("availability"),
        "code":item.get("code")
    })
}

fn signal(source: &str, kind: &str, description: &str, observed: &Value) -> Value {
    json!({
        "source":source, "kind":kind, "classification":"recommendation",
        "description":description, "evidence":observed,
        "executionAllowed":false, "requiresHumanApproval":true
    })
}

fn recommendations(trends: &Value) -> Vec<Value> {
    let mut findings = Vec::new();
    if trends["availability"] != "confirmed" {
        return findings;
    }
    for (field, kind, description) in [
        (
            "queues",
            "queue_pressure",
            "Examiner la file de téléchargement et ses tendances.",
        ),
        (
            "storage",
            "logical_storage_growth",
            "Examiner l'évolution du volume logique des bibliothèques.",
        ),
        (
            "sources",
            "playback_pressure",
            "Examiner les transcodages et les modes de lecture.",
        ),
    ] {
        if let Some(items) = trends[field].as_array() {
            for item in items {
                let pressure = item["coverage"] == "sufficient" && item["pressure"] == "review";
                let growth = field == "storage"
                    && item["coverage"] == "sufficient"
                    && item["direction"] == "growth_observed";
                if pressure || growth {
                    let source = item["source"].as_str().unwrap_or("vision");
                    findings.push(signal(source, kind, description, item));
                }
            }
        }
    }
    if trends["tdarr"]["coverage"] == "sufficient" && trends["tdarr"]["pressure"] == "review" {
        findings.push(signal(
            "tdarr",
            "tdarr_pressure",
            "Examiner l'accumulation observée des fichiers en attente.",
            &trends["tdarr"],
        ));
    }
    findings.truncate(MAX_SIGNALS);
    findings
}

fn section(source: &str, status: &str, collected_at: u64, data: Value) -> Value {
    json!({
        "source":source,
        "availability":status,
        "assembledAt":collected_at,
        "confidence":if status == "confirmed" { "source_reported" } else { "unknown" },
        "data":data
    })
}

fn overview(now: u64, integrations: Value, trends: Value, findings: Vec<Value>) -> Value {
    let trends_available = trends["availability"] == "confirmed";
    let integrations_status = integration_status(&integrations);
    let recommendations = recommendations(&trends);
    json!({
        "apiVersion":API_VERSION,
        "readOnly":true,
        "generatedAt":now,
        "partial":!trends_available || integrations_status != "confirmed",
        "sections":{
            "integrations":section("vision-config",integrations_status,now,integrations),
            "trends":section("vision-predictive",if trends_available {"confirmed"} else {"unavailable"},now,trends)
        },
        "findings":findings,
        "recommendations":recommendations
    })
}

async fn collect_section<F>(enabled: bool, future: F) -> Option<Value>
where
    F: std::future::Future<Output = Json<Value>>,
{
    if !enabled {
        return None;
    }
    Some(
        tokio::time::timeout(CONTEXT_TIMEOUT, future)
            .await
            .map(|Json(value)| value)
            .unwrap_or_else(|_| json!({"availability":"unavailable"})),
    )
}

fn aggregate_status(value: &Value, children: &[&str]) -> &'static str {
    if children.is_empty() {
        return match value["availability"].as_str() {
            Some("confirmed") => "confirmed",
            Some("partial") => "partial",
            _ => "unavailable",
        };
    }
    let confirmed = children
        .iter()
        .filter(|key| value[**key]["availability"] == "confirmed")
        .count();
    if confirmed == children.len() {
        "confirmed"
    } else if confirmed > 0
        || children
            .iter()
            .any(|key| value[*key]["availability"] == "partial")
    {
        "partial"
    } else {
        "unavailable"
    }
}

/// Produces a bounded context from existing projections without direct integrations writes.
pub(crate) async fn context(
    State(c): State<Shared>,
    Extension(scopes): Extension<super::auth::GrantedScopes>,
    Query(query): Query<ContextQuery>,
) -> Result<Json<Value>, ApiError> {
    let detail = query.detail.as_deref().unwrap_or("summary");
    if !matches!(detail, "summary" | "detailed") {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Niveau de détail Gateway invalide",
        ));
    }
    let allowed = |scope: &str| scopes.0.iter().any(|value| value == scope);
    let now = crate::security::session::now();
    let (
        integrations,
        trends,
        intelligence,
        objectives,
        downloads,
        playback,
        tdarr,
        libraries,
        storage,
    ) = tokio::join!(
        collect_section(
            allowed("integrations"),
            super::context::integrations(State(c.clone())),
        ),
        async {
            if allowed("trends") {
                tokio::time::timeout(CONTEXT_TIMEOUT, super::context::trends(State(c.clone())))
                    .await
                    .ok()
            } else {
                None
            }
        },
        async {
            if detail == "detailed" && allowed("intelligence") {
                tokio::time::timeout(
                    CONTEXT_TIMEOUT,
                    super::context::intelligence(State(c.clone())),
                )
                .await
                .ok()
                .map(|Json(value)| value)
            } else {
                None
            }
        },
        async {
            if allowed("objectives") {
                tokio::time::timeout(
                    CONTEXT_TIMEOUT,
                    super::extended::objectives(State(c.clone())),
                )
                .await
                .ok()
            } else {
                None
            }
        },
        collect_section(
            allowed("downloads"),
            super::context::downloads(State(c.clone())),
        ),
        collect_section(
            allowed("playback"),
            super::extended::playback(State(c.clone())),
        ),
        collect_section(allowed("tdarr"), super::extended::tdarr(State(c.clone())),),
        collect_section(
            allowed("libraries"),
            super::context::libraries(State(c.clone())),
        ),
        collect_section(
            allowed("storage"),
            super::extended::storage(State(c.clone())),
        ),
    );
    let integrations = integrations.unwrap_or(Value::Null);
    let trends = match trends {
        Some(Json(value)) => value,
        None => json!({"availability":"unavailable"}),
    };
    let findings = intelligence
        .as_ref()
        .and_then(|value| value["report"]["findings"].as_array())
        .map(|items| {
            items
                .iter()
                .take(20)
                .map(|item| {
                    json!({
                        "source":"vision-intelligence",
                        "classification":"source_finding",
                        "data":safe_finding(item)
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let mut output = overview(now, integrations, trends, findings);
    let objectives = match objectives {
        Some(Json(value)) => value,
        None => Value::Null,
    };
    let objectives_available = objectives["radarr"]["availability"] == "confirmed"
        && objectives["sonarr"]["availability"] == "confirmed";
    output["sections"]["objectives"] = section(
        "vision-objectives",
        if objectives_available {
            "confirmed"
        } else {
            "partial"
        },
        now,
        objectives,
    );
    let intelligence_available = intelligence.as_ref().is_some_and(|value| {
        value["availability"] == "confirmed" && value["report"]["incomplete"] == false
    });
    if detail == "detailed" {
        output["sections"]["intelligence"] = section(
            "vision-intelligence",
            if intelligence_available {
                "confirmed"
            } else {
                "partial"
            },
            now,
            json!({"sampleLimit":20,"totalFindings":intelligence.as_ref().and_then(|value| value.pointer("/report/totalFindings"))}),
        );
    }
    for scope in ["integrations", "trends", "objectives", "intelligence"] {
        if !allowed(scope) {
            if let Some(sections) = output["sections"].as_object_mut() {
                sections.remove(scope);
            }
        }
    }
    output["partial"] = json!(
        (allowed("integrations")
            && output["sections"]["integrations"]["availability"] != "confirmed")
            || (allowed("trends") && output["sections"]["trends"]["availability"] != "confirmed")
            || (allowed("objectives") && !objectives_available)
            || (detail == "detailed" && allowed("intelligence") && !intelligence_available)
    );
    for (name, value, children) in [
        ("downloads", downloads, &[][..]),
        ("playback", playback, &["plex", "quven"][..]),
        ("tdarr", tdarr, &["nodes", "resources"][..]),
        ("libraries", libraries, &["movies", "series", "music"][..]),
        ("storage", storage, &[][..]),
    ] {
        if let Some(mut value) = value {
            if name == "libraries" {
                for kind in ["movies", "series", "music"] {
                    if let Some(item) = value.get_mut(kind).and_then(Value::as_object_mut) {
                        item.remove("sample");
                    }
                }
            }
            let status = aggregate_status(&value, children);
            if status != "confirmed" {
                output["partial"] = json!(true);
            }
            output["sections"][name] = section(name, status, now, value);
        }
    }
    output["authorization"] = super::instructions::authorization_model();
    output["scopeRestricted"] = json!([
        "integrations",
        "trends",
        "objectives",
        "intelligence",
        "downloads",
        "playback",
        "tdarr",
        "libraries",
        "storage"
    ]
    .iter()
    .any(|scope| !allowed(scope)));
    Ok(Json(output))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unavailable_history_never_generates_pressure() {
        let result = overview(
            10,
            json!({"services":[]}),
            json!({"availability":"unavailable"}),
            vec![],
        );
        assert!(result["partial"].as_bool().unwrap());
        assert_eq!(result["recommendations"].as_array().unwrap().len(), 0);
    }
    #[test]
    fn finding_projection_drops_unexpected_sensitive_fields() {
        let projected = safe_finding(&json!({
            "kind":"anomaly","severity":"warning","code":"quality_review",
            "path":"/nas/private","apiKey":"secret","evidence":[{"nativeId":23}]
        }));
        assert_eq!(projected["code"], "quality_review");
        assert!(!projected.to_string().contains("/nas/private"));
        assert!(!projected.to_string().contains("secret"));
        assert!(projected.get("evidence").is_none());
    }
    #[test]
    fn source_specific_sufficient_signals_produce_non_executing_recommendations() {
        let trends = json!({
            "availability":"confirmed",
            "queues":[{"source":"radarr","coverage":"sufficient","pressure":"review"}],
            "storage":[{"source":"sonarr","coverage":"insufficient","direction":"growth_observed","pressure":"review"}],
            "tdarr":{"coverage":"stale","pressure":"review"}
        });
        let result = recommendations(&trends);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0]["source"], "radarr");
        assert_eq!(result[0]["executionAllowed"], false);
        assert_eq!(result[0]["requiresHumanApproval"], true);
    }
}
