//! Read-only addition choice discovery using the existing provider validators.
use super::*;

const ERRORS: ReadErrors = ReadErrors {
    transport: "ARR options unavailable",
    status: "ARR options rejected",
    json: "ARR options invalid",
};

fn validated(rows: &Value, field: &str, root: bool) -> Option<Vec<Value>> {
    let rows = rows.as_array()?;
    let choices = approvals::review_options(rows, field);
    if choices.len() != rows.len() {
        return None;
    }
    if !root {
        return Some(choices);
    }
    Some(
        choices
            .iter()
            .map(|choice| {
                let label = choice["name"]
                    .as_str()
                    .and_then(crate::gateway::arr_destination::label);
                json!({"id":choice["id"],"name":label})
            })
            .collect(),
    )
}

async fn fetch(client: &ArrClient<'_>, source: Source) -> Option<Value> {
    let (roots, quality, metadata) = match source {
        Source::Radarr | Source::Sonarr => {
            let (roots, profiles): (Value, Value) = tokio::try_join!(
                client.get_json("/api/v3/rootfolder", ERRORS),
                client.get_json("/api/v3/qualityprofile", ERRORS),
            )
            .ok()?;
            (roots, profiles, None)
        }
        Source::Lidarr => {
            let value = crate::app::lidarr::options::fetch(client).await.ok()?;
            (
                value["rootFolders"].clone(),
                value["qualityProfiles"].clone(),
                Some(validated(&value["metadataProfiles"], "name", false)?),
            )
        }
    };
    let roots = validated(&roots, "path", true)?;
    let quality = validated(&quality, "name", false)?;
    let choices_available = !roots.is_empty()
        && !quality.is_empty()
        && metadata.as_ref().is_none_or(|rows| !rows.is_empty());
    Some(json!({
        "rootFolders":roots,"qualityProfiles":quality,"metadataProfiles":metadata,
        "choicesAvailable":choices_available
    }))
}

pub(super) async fn read(
    c: &Shared,
    source: Source,
    name: &str,
    settings: crate::models::RadarrSettings,
) -> Value {
    let result = tokio::time::timeout(std::time::Duration::from_secs(25), async {
        let client = ArrClient::new(&settings, c.network_policy).await.ok()?;
        fetch(&client, source).await
    })
    .await
    .ok()
    .flatten();
    let current = match source {
        Source::Radarr => c.settings.read().await.clone(),
        Source::Sonarr => c.sonarr.read().await.clone(),
        Source::Lidarr => c.lidarr.read().await.clone(),
    };
    if let Some(mut value) = result.filter(|_| {
        current.as_ref().is_some_and(|current| {
            current.url == settings.url && current.api_key == settings.api_key
        })
    }) {
        value["availability"] = json!("confirmed");
        value["source"] = json!(name);
        value["configured"] = json!(true);
        value["readOnly"] = json!(true);
        value["rootLabelsArePaths"] = json!(false);
        value["executionAllowed"] = json!(false);
        return value;
    }
    json!({"source":name,"configured":true,"availability":"unavailable","readOnly":true,
        "choicesAvailable":null,"executionAllowed":false})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_reject_duplicate_and_invalid_ids_without_partial_results() {
        let rows = json!([{"id":1,"path":"/private/movies"},{"id":1,"path":"/other"}]);
        assert!(validated(&rows, "path", true).is_none());
        assert!(validated(&json!([{"id":0,"name":"HD"}]), "name", false).is_none());
        assert!(validated(&json!([{"id":1,"name":null}]), "name", false).is_none());
        assert!(validated(&json!([null]), "path", true).is_none());
        assert_eq!(validated(&json!([]), "path", true), Some(vec![]));
        let roots = validated(
            &json!([{"id":1,"path":"/private/movies","apiKey":"secret"},
                {"id":2,"path":"/different/movies"}]),
            "path",
            true,
        )
        .unwrap();
        assert_eq!(
            roots,
            vec![
                json!({"id":1,"name":"movies"}),
                json!({"id":2,"name":"movies"})
            ]
        );
    }

    #[tokio::test]
    async fn all_three_sources_discover_choices_without_writes_or_private_paths() {
        use axum::{routing::get, Router};

        let app = Router::new()
            .route(
                "/api/v3/rootfolder",
                get(|| async { Json(json!([{"id":1,"path":"/private/video"}])) }),
            )
            .route(
                "/api/v3/qualityprofile",
                get(|| async { Json(json!([{"id":2,"name":"HD"}])) }),
            )
            .route(
                "/api/v1/rootfolder",
                get(|| async { Json(json!([{"id":4,"path":"/private/audio"}])) }),
            )
            .route(
                "/api/v1/qualityprofile",
                get(|| async { Json(json!([{"id":5,"name":"Lossless"}])) }),
            )
            .route(
                "/api/v1/metadataprofile",
                get(|| async { Json(json!([{"id":6,"name":"Albums"}])) }),
            );
        let (url, task) = crate::router_tests::test_server(app).await;
        let c = crate::router_tests::test_state(&std::env::temp_dir());
        let settings = crate::models::RadarrSettings {
            url,
            api_key: "test-token".into(),
        };
        *c.settings.write().await = Some(settings.clone());
        *c.sonarr.write().await = Some(settings.clone());
        *c.lidarr.write().await = Some(settings);
        for source in ["radarr", "sonarr", "lidarr"] {
            let args = parse(json!({"source":source,"kind":"addOptions"})).unwrap();
            let result = read_profiles(c.clone(), args).await;
            assert_eq!(result["availability"], "confirmed");
            assert_eq!(result["source"], source);
            assert_eq!(result["choicesAvailable"], true);
            assert_eq!(result["executionAllowed"], false);
            let root = if source == "lidarr" { 4 } else { 1 };
            assert_eq!(result["rootFolders"][0]["id"], root);
            if source == "lidarr" {
                assert_eq!(result["metadataProfiles"][0]["id"], 6);
            } else {
                assert!(result["metadataProfiles"].is_null());
            }
            assert!(!result.to_string().contains("/private"));
            assert!(!result.to_string().contains("test-token"));
        }
        task.abort();
    }
}
