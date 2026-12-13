//! Read-only intelligence projections for the Gateway.
use super::*;
use std::time::Duration;

pub(super) async fn media_doctor(c: Shared) -> Value {
    let result = tokio::time::timeout(
        Duration::from_secs(12),
        crate::radarr_catalog::radarr_movies(State(c)),
    )
    .await;
    match result {
        Ok(Ok(Json(value))) => doctor_projection(&value),
        _ => doctor_projection(&Value::Null),
    }
}

fn doctor_projection(value: &Value) -> Value {
    let Some(movies) = value["movies"].as_array() else {
        return json!({"availability":"unavailable","source":"radarr","readOnly":true});
    };
    let report = crate::storage_domain::media_doctor::inspect_radarr(movies);
    let Ok(mut report) = serde_json::to_value(report) else {
        return json!({"availability":"unavailable","source":"radarr","readOnly":true});
    };
    if let Some(findings) = report["findings"].as_array_mut() {
        findings.truncate(50);
    }
    json!({"availability":"confirmed","source":"radarr","readOnly":true,
        "metadataOnly":true,"report":report,"findingLimit":50})
}

pub(super) async fn discovery(c: Shared) -> Value {
    match tokio::time::timeout(
        Duration::from_secs(30),
        crate::seerr::discovery_trending(State(c)),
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
    let matches: Vec<Value> = items
        .iter()
        .take(20)
        .map(|item| {
            json!({"id":item.get("id"),"title":item.get("title"),"name":item.get("name"),
                "mediaType":item.get("mediaType"),"category":item.get("discoveryCategory"),
                "reason":item.get("reason")})
        })
        .collect();
    let coverage = &value["catalogCoverage"];
    json!({"availability":"confirmed","matches":matches,"hasMore":items.len()>20,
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
        assert_eq!(result["catalogCoverage"]["radarr"], false);
        assert!(result["catalogCoverage"]["sonarr"].is_null());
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
        assert_eq!(result["report"]["byKind"]["zero_size"], 1);
    }
}
