//! Bounded, read-only integration probes. Probe failures never imply unconfigured services.
use super::*;

#[path = "mcp_health_external.rs"]
mod external;
#[path = "mcp_health_extra.rs"]
mod extra;
#[path = "mcp_health_network.rs"]
mod network;

pub(super) const LIMIT: std::time::Duration = std::time::Duration::from_secs(8);

pub(super) fn result(name: &str, configured: bool, attempted: bool, ok: bool) -> Value {
    json!({"name":name,"configured":configured,"probePerformed":attempted,
        "status":if !configured {"notConfigured"} else if !attempted {"notProbed"}
            else if ok {"reachable"} else {"unavailable"},
        "credentialsExposed":false})
}

// A status probe must not enumerate the media catalogue.
async fn arr_status(
    c: &Shared,
    settings: Option<crate::models::RadarrSettings>,
    service: Service,
    name: &str,
) -> Value {
    let configured = settings.is_some();
    let ok = if let Some(settings) = settings {
        tokio::time::timeout(
            LIMIT,
            crate::integration_settings::check_integration_connection(c, &settings, service),
        )
        .await
        .is_ok_and(|r| r.is_ok())
    } else {
        false
    };
    let mut report = result(name, configured, configured, ok);
    report["probeKind"] = json!("authenticatedSystemStatus");
    report["catalogueAccessVerified"] = json!(false);
    report
}

pub(super) async fn inspect(c: Shared) -> Value {
    let (radarr, sonarr, plex, quven) = tokio::join!(
        async {
            let settings = c.settings.read().await.clone();
            arr_status(&c, settings, Service::Radarr, "radarr").await
        },
        async {
            let settings = c.sonarr.read().await.clone();
            arr_status(&c, settings, Service::Sonarr, "sonarr").await
        },
        async {
            let configured = c.plex.read().await.is_some();
            let ok = configured
                && tokio::time::timeout(LIMIT, crate::plex::overview(State(c.clone())))
                    .await
                    .is_ok_and(|r| r.is_ok());
            result("plex", configured, configured, ok)
        },
        async {
            let configured = c.quven.read().await.is_some();
            let ok = configured
                && tokio::time::timeout(LIMIT, crate::quven::server(State(c.clone())))
                    .await
                    .is_ok_and(|r| r.is_ok());
            result("quven", configured, configured, ok)
        }
    );
    let (extra, network, external, managed) = tokio::join!(
        extra::inspect(c.clone()),
        network::inspect(c.clone()),
        external::inspect(c.clone()),
        inventory::inspect(&c, true)
    );
    let mut services = vec![radarr, sonarr, plex, quven];
    services.extend(extra);
    services.extend(network);
    services.extend(external);
    services.extend(managed);
    let attempted = services.iter().any(|row| row["probePerformed"] == true);
    json!({"services":services,"readOnly":true,"liveProbesPerformed":attempted,
        "probeScope":"configuredIntegrations","timeoutPerProbeSeconds":8,
        "probesAreNotContinuousMonitoring":true,"unprobedDoesNotMeanHealthy":true})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_and_unavailable_are_distinct() {
        assert_eq!(
            result("radarr", false, false, false)["status"],
            "notConfigured"
        );
        assert_eq!(result("radarr", true, false, false)["status"], "notProbed");
        assert_eq!(result("radarr", true, true, false)["status"], "unavailable");
        assert_eq!(result("radarr", true, true, true)["status"], "reachable");
    }

    #[tokio::test]
    async fn arr_health_uses_only_authenticated_status_endpoints() {
        use axum::{routing::get, Router};
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };

        let calls = Arc::new(AtomicUsize::new(0));
        let probe = calls.clone();
        let v3 = get(move |headers: axum::http::HeaderMap| {
            let probe = probe.clone();
            async move {
                probe.fetch_add(1, Ordering::SeqCst);
                if headers.get("X-Api-Key").and_then(|v| v.to_str().ok()) == Some("test-token") {
                    StatusCode::OK
                } else {
                    StatusCode::UNAUTHORIZED
                }
            }
        });
        let app = Router::new()
            .route("/api/v3/system/status", v3.clone())
            .route("/api/v1/system/status", v3);
        let (url, task) = crate::router_tests::test_server(app).await;
        let c = crate::router_tests::test_state(&std::env::temp_dir());
        let settings = crate::models::RadarrSettings {
            url,
            api_key: "test-token".into(),
        };
        for (service, name) in [
            (Service::Radarr, "radarr"),
            (Service::Sonarr, "sonarr"),
            (Service::Lidarr, "lidarr"),
            (Service::Prowlarr, "prowlarr"),
        ] {
            let row = arr_status(&c, Some(settings.clone()), service, name).await;
            assert_eq!(row["status"], "reachable");
            assert_eq!(row["catalogueAccessVerified"], false);
        }
        let mut denied = settings;
        denied.api_key = "wrong-token".into();
        let row = arr_status(&c, Some(denied), Service::Radarr, "radarr").await;
        assert_eq!(row["status"], "unavailable");
        let row = arr_status(&c, None, Service::Sonarr, "sonarr").await;
        assert_eq!(row["status"], "notConfigured");
        assert_eq!(row["probePerformed"], false);
        assert_eq!(calls.load(Ordering::SeqCst), 5);
        task.abort();
    }
}
