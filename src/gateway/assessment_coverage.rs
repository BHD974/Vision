use super::*;

/// Reports configuration evidence without conflating unreadable and absent.
pub(super) fn integration_status(value: &Value) -> &'static str {
    let Some(services) = value["services"].as_array() else {
        return "unavailable";
    };
    let known = services
        .iter()
        .filter(|service| service["configured"].is_boolean())
        .count();
    if known == 0 {
        "unavailable"
    } else if known == services.len() {
        "confirmed"
    } else {
        "partial"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregate_coverage_does_not_hide_missing_sources() {
        let value =
            json!({"plex":{"availability":"confirmed"},"quven":{"availability":"unavailable"}});
        assert_eq!(aggregate_status(&value, &["plex", "quven"]), "partial");
        let partial = json!({"plex":{"availability":"partial"}});
        assert_eq!(aggregate_status(&partial, &["plex", "quven"]), "partial");
        assert_eq!(aggregate_status(&Value::Null, &["plex"]), "unavailable");
        assert_eq!(integration_status(&Value::Null), "unavailable");
        let mixed = json!({"services":[{"configured":false},{"configured":null}]});
        assert_eq!(integration_status(&mixed), "partial");
        let known = json!({"services":[{"configured":true},{"configured":false}]});
        assert_eq!(integration_status(&known), "confirmed");
    }

    #[tokio::test]
    async fn repeated_context_and_activity_reads_preserve_scope_and_recovery() {
        use crate::gateway::test_tools::{configure, invoke, key, MCP, REST};
        use axum::{routing::get, Router};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let reads = Arc::new(AtomicUsize::new(0));
        let counter = reads.clone();
        let provider = Router::new().route(
            "/api/v3/history",
            get(move || {
                let counter = counter.clone();
                async move {
                    if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                        (StatusCode::BAD_GATEWAY, Json(json!({})))
                    } else {
                        (
                            StatusCode::OK,
                            Json(json!({"records":[{"movieId":7,
                                "movie":{"title":"Example"},"sourceTitle":"/private/path"}]})),
                        )
                    }
                }
            }),
        );
        let (url, upstream) = crate::router_tests::test_server(provider).await;
        let dir = std::env::temp_dir();
        let c = crate::router_tests::test_state(&dir);
        *c.settings.write().await = Some(crate::models::RadarrSettings {
            url,
            api_key: "fixture".into(),
        });
        let token = format!("agw_{}", "a".repeat(64));
        let mut grant = key("context-test", &token, "context");
        grant.scopes.push("integrations".into());
        grant.scopes.push("activity".into());
        configure(&c, vec![grant]).await;
        let (base, server) = crate::router_tests::test_server(crate::build_router(c)).await;
        let client = reqwest::Client::new();
        for transport in [MCP, REST] {
            let (status, context) = invoke(
                &client,
                &base,
                transport,
                &token,
                "vision_context",
                json!({}),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(context["scopeRestricted"], true);
            assert_eq!(context["readOnly"], true);
            assert!(context["sections"]["integrations"].is_object());
            assert!(context["sections"].get("libraries").is_none());
        }
        for (transport, expected) in [(MCP, "unavailable"), (REST, "confirmed")] {
            let (status, activity) = invoke(
                &client,
                &base,
                transport,
                &token,
                "vision_activity",
                json!({}),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(activity["availability"], expected);
            assert!(!activity.to_string().contains("/private/path"));
        }
        assert_eq!(reads.load(Ordering::SeqCst), 2);
        server.abort();
        upstream.abort();
    }
}
