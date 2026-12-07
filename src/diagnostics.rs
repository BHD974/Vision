use crate::downloads::{download_station, qbittorrent, transmission};
use crate::{integration_settings::check_integration_connection, Service, Shared};
use axum::{extract::State, Json};
use serde_json::{json, Value};
use std::future::Future;
use std::time::Duration;

#[path = "integrations/portainer.rs"]
pub(crate) mod portainer;

const CHECK_TIMEOUT: Duration = Duration::from_secs(10);

async fn check<F: Future<Output = bool>>(name: &str, configured: bool, action: F) -> Value {
    let status = if !configured {
        "SKIP"
    } else if matches!(tokio::time::timeout(CHECK_TIMEOUT, action).await, Ok(true)) {
        "PASS"
    } else {
        "FAIL"
    };
    let explanation = match status {
        "SKIP" => "Intégration non configurée",
        "PASS" => "Sonde de connexion réussie",
        _ => "Sonde échouée ou délai dépassé",
    };
    json!({"check":name,"status":status,"explanation":explanation})
}

async fn integration_checks(c: &Shared) -> Vec<Value> {
    let mut checks = vec![json!({"check":"Vision","status":"PASS"})];
    for (name, service, settings) in [
        ("Radarr", Service::Radarr, c.settings.read().await.clone()),
        ("Sonarr", Service::Sonarr, c.sonarr.read().await.clone()),
        (
            "Prowlarr",
            Service::Prowlarr,
            c.prowlarr.read().await.clone(),
        ),
        ("Lidarr", Service::Lidarr, c.lidarr.read().await.clone()),
    ] {
        checks.push(
            check(name, settings.is_some(), async {
                match settings {
                    Some(settings) => check_integration_connection(c, &settings, service)
                        .await
                        .is_ok(),
                    None => false,
                }
            })
            .await,
        );
    }
    checks.extend(extra::checks(c).await);
    checks
}

/// Runs authenticated read-only integration probes without disclosing secrets.
pub(crate) async fn validate(State(c): State<Shared>) -> Json<Value> {
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "mode": "read-only",
        "scope": "connection-probes",
        "checks": integration_checks(&c).await
    }))
}

/// Reports notification preferences and aggregate delivery states without media identities.
pub(crate) async fn notifications(State(c): State<Shared>) -> Json<Value> {
    let preferences = crate::gotify::preferences_status(State(c.clone())).await;
    let deliveries = crate::gotify::delivery_status(State(c)).await;
    match (preferences, deliveries) {
        (Ok(Json(settings)), Ok(Json(delivery))) => Json(json!({
            "status":"PASS",
            "configuration":{
                "enabled":settings.enabled,
                "deliveryEnabled":settings.delivery_enabled,
                "intervalMinutes":settings.interval_minutes,
                "sources":{"radarr":settings.sources.radarr,"sonarr":settings.sources.sonarr,"lidarr":settings.sources.lidarr},
                "upgrades":settings.notify_upgrades,
                "artwork":settings.include_artwork,
                "grouped":settings.group_notifications,
                "priority":settings.priority
            },
            "deliveries":delivery
        })),
        _ => Json(json!({"status":"FAIL","message":"État des notifications indisponible"})),
    }
}

#[path = "diagnostics/extra.rs"]
mod extra;

#[path = "diagnostics/discovery.rs"]
mod discovery;

pub(crate) use discovery::run as discovery_report;

#[path = "diagnostics/gateway.rs"]
mod gateway;

#[path = "diagnostics/seerr.rs"]
mod seerr;

pub(crate) use gateway::run as gateway_report;

/// Registers authenticated diagnostic endpoints; the parent router applies session protection.
pub(crate) fn routes() -> axum::Router<Shared> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route(
            "/api/settings/qbittorrent",
            get(qbittorrent::status).post(qbittorrent::save),
        )
        .route("/api/downloads/qbittorrent", get(qbittorrent::torrents))
        .merge(download_station::routes())
        .merge(transmission::routes())
        .merge(portainer::routes())
        .route(
            "/api/settings/qbittorrent/test",
            post(qbittorrent::test_connection),
        )
        .route("/api/settings/console/validate", get(validate))
        .route("/api/settings/console/notifications", get(notifications))
        .route("/api/settings/console/discovery", get(discovery_report))
        .route("/api/settings/console/gateway", get(gateway_report))
        .route("/api/settings/console/seerr", get(seerr::run))
}

/// Serves the fixed-command diagnostic console module.
pub(crate) async fn console_module_js() -> (
    [(axum::http::header::HeaderName, &'static str); 1],
    &'static str,
) {
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "text/javascript; charset=utf-8",
        )],
        include_str!("web/js/console.js"),
    )
}

pub(crate) async fn portainer_js() -> (
    [(axum::http::header::HeaderName, &'static str); 1],
    &'static str,
) {
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "text/javascript; charset=utf-8",
        )],
        include_str!("web/js/portainer.js"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn unconfigured_services_are_skipped() {
        let state = crate::router_tests::test_state(std::path::Path::new("/unused-test-config"));
        let report = validate(State(state)).await.0;
        assert_eq!(report["checks"][0]["status"], "PASS");
        for item in report["checks"].as_array().unwrap().iter().skip(1) {
            if item["check"] == "Deezer" {
                assert!(matches!(item["status"].as_str(), Some("PASS" | "FAIL")));
            } else {
                assert_eq!(item["status"], "SKIP");
            }
        }
    }
    #[tokio::test]
    async fn notifications_report_contains_no_credentials() {
        let state = crate::router_tests::test_state(std::path::Path::new("/unused-test-config"));
        let report = notifications(State(state)).await.0;
        assert_eq!(report["status"], "PASS");
        assert!(report.get("url").is_none());
        assert!(report.get("api_key").is_none());
    }
}
