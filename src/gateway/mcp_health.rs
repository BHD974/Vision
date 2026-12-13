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

pub(super) async fn inspect(c: Shared) -> Value {
    let (radarr, sonarr, plex, quven) = tokio::join!(
        async {
            let configured = c.settings.read().await.is_some();
            let ok = configured
                && tokio::time::timeout(
                    LIMIT,
                    crate::radarr_catalog::radarr_movies(State(c.clone())),
                )
                .await
                .is_ok_and(|r| r.is_ok());
            result("radarr", configured, configured, ok)
        },
        async {
            let configured = c.sonarr.read().await.is_some();
            let ok = configured
                && tokio::time::timeout(
                    LIMIT,
                    crate::sonarr_catalog::sonarr_series(State(c.clone())),
                )
                .await
                .is_ok_and(|r| r.is_ok());
            result("sonarr", configured, configured, ok)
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
    let (extra, network, external) = tokio::join!(
        extra::inspect(c.clone()),
        network::inspect(c.clone()),
        external::inspect(c.clone())
    );
    let mut services = vec![radarr, sonarr, plex, quven];
    services.extend(extra);
    services.extend(network);
    services.extend(external);
    json!({"services":services,"readOnly":true,"liveProbesPerformed":true,
        "probeScope":"elevenConfiguredIntegrations","timeoutPerProbeSeconds":8,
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
}
