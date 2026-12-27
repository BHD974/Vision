//! Read-only intelligence projections for the Gateway.
use super::*;
use std::time::Duration;

pub(super) async fn media_doctor(c: Shared) -> Value {
    let result = tokio::time::timeout(
        Duration::from_secs(12),
        crate::radarr_catalog::doctor_catalog(c),
    )
    .await;
    match result {
        Ok(Ok(Json(value))) => doctor_projection(&value),
        _ => doctor_projection(&Value::Null),
    }
}

fn doctor_projection(value: &Value) -> Value {
    const LIMIT: usize = 50;
    let Some(movies) = value["movies"].as_array() else {
        return json!({"availability":"unavailable","source":"radarr","readOnly":true});
    };
    let report = crate::storage_domain::media_doctor::inspect_radarr(movies);
    let Ok(mut report) = serde_json::to_value(report) else {
        return json!({"availability":"unavailable","source":"radarr","readOnly":true});
    };
    let available = report["findings"].as_array().map(Vec::len);
    if let Some(findings) = report["findings"].as_array_mut() {
        findings.truncate(LIMIT);
        for finding in findings {
            let details = finding.get_mut("technical");
            if let Some(technical) = details.and_then(Value::as_object_mut) {
                technical.remove("audioLanguages");
                technical.remove("subtitles");
            }
        }
    }
    json!({"availability":"confirmed","source":"radarr","readOnly":true,
        "findingsBeforeGatewayLimit":available,"truncatedByGateway":available.map(|n| n > LIMIT),
        "metadataOnly":true,"report":report,"findingLimit":LIMIT})
}

pub(super) async fn discovery(c: Shared, scopes: &GrantedScopes) -> Value {
    let libraries = tool_allowed(scopes, "vision_search_media");
    let requests = tool_allowed(scopes, "vision_requests");
    match tokio::time::timeout(
        Duration::from_secs(14),
        crate::seerr::gateway_trends(c, libraries, requests),
    )
    .await
    {
        Ok(Ok(Json(value))) => discovery_projection(&value),
        _ => discovery_projection(&Value::Null),
    }
}

fn discovery_projection(value: &Value) -> Value {
    let Some(items) = value["results"].as_array() else {
        return json!({"availability":"unavailable","matches":[],"readOnly":true});
    };
    let mut seen = std::collections::HashSet::new();
    let matches: Vec<Value> = items
        .iter()
        .filter(|item| {
            matches!(item["mediaType"].as_str(), Some("movie" | "tv"))
                && item["id"].as_u64().is_some_and(|id| id > 0)
                && item["title"].as_str().is_some_and(|title| {
                    !title.trim().is_empty()
                        && title.chars().count() <= 180
                        && !title.chars().any(char::is_control)
                })
        })
        .filter(|item| seen.insert((item["mediaType"].as_str(), item["id"].as_u64())))
        .take(40)
        .map(|item| {
            json!({"id":item.get("id"),"title":item.get("title"),"availability":"unknown",
                "mediaType":item.get("mediaType"),"category":item.get("discoveryCategory"),
                "reason":"provider_trending"})
        })
        .collect();
    let coverage = &value["catalogCoverage"];
    let complete = ["radarr", "sonarr", "requests"]
        .iter()
        .all(|key| coverage[*key] == true)
        && value["trendsComplete"] == true
        && matches.len() == items.len()
        && value["animeDiscovery"]["completedWithinDeadline"] == true
        && value["deadlineReached"] == false;
    json!({"availability":if complete {"confirmed"} else {"partial"},
        "matches":matches,"hasMore":items.len()>40,
        "pagesRead":value["pagesRead"].as_u64(),"absenceEstablished":false,
        "animePagesRead":value["animeDiscovery"]["pagesRead"].as_u64(),
        "coverage":"boundedProviderTrends","historyUsed":false,
        "trendsComplete":value["trendsComplete"].as_bool(),
        "deadlineReached":value["deadlineReached"].as_bool(),
        "catalogCoverage":{"radarr":coverage["radarr"].as_bool(),
            "sonarr":coverage["sonarr"].as_bool(),"requests":coverage["requests"].as_bool()},
        "personalized":false,"readOnly":true})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_hides_history_and_preserves_partial_coverage() {
        let input = json!({"results":[{"id":1,"title":"Example","path":"SECRET"}],
            "historyProfile":{"viewer":"SECRET"},"catalogCoverage":{"radarr":false}});
        let result = discovery_projection(&input);
        assert_eq!(result["availability"], "partial");
        assert_eq!(result["catalogCoverage"]["radarr"], false);
        assert!(result["catalogCoverage"]["sonarr"].is_null());
        assert!(!result.to_string().contains("SECRET"));
    }

    #[test]
    fn trends_exclude_untrusted_evidence_and_unidentified_media() {
        let input = json!({"results":[
            {"id":5,"mediaType":"movie","title":"A","reason":"SECRET","name":"SECRET"},
            {"id":5,"mediaType":"movie","title":"Duplicate"},
            {"id":0,"mediaType":"movie","title":"B"},
            {"id":5,"mediaType":"episode","title":"C"}
        ],"pagesRead":2,"animeDiscovery":{"pagesRead":1}});
        let result = discovery_projection(&input);
        assert_eq!(result["matches"].as_array().unwrap().len(), 1);
        assert_eq!(result["matches"][0]["availability"], "unknown");
        assert_eq!(result["historyUsed"], false);
        assert_eq!(result["pagesRead"], 2);
        assert!(!result.to_string().contains("SECRET"));
    }

    #[test]
    fn unavailable_catalog_is_not_a_clean_report() {
        assert_eq!(
            doctor_projection(&Value::Null)["availability"],
            "unavailable"
        );
        let input = json!({"movies":[{"id":1,"title":"Example","hasFile":true,"size":0}]});
        let result = doctor_projection(&input);
        assert_eq!(result["metadataOnly"], true);
        assert_eq!(result["truncatedByGateway"], false);
        assert_eq!(result["report"]["byKind"]["zero_size"], 1);
    }
}

#[cfg(test)]
#[path = "media_doctor_boundary_tests.rs"]
mod media_doctor_boundary_tests;
