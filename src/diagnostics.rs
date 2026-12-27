use crate::downloads::{download_station, qbittorrent, transmission};
use crate::{integration_settings::integration_response, Service, Shared};
use axum::{extract::State, Json};
use serde_json::{json, Value};
use std::time::Duration;

#[path = "integrations/portainer.rs"]
pub(crate) mod portainer;

const CHECK_TIMEOUT: Duration = Duration::from_secs(10);

#[path = "diagnostics/sentinel.rs"]
mod sentinel;

/// Checks whether a probe still belongs to the configured integration.
pub(crate) async fn current_settings_match(
    c: &Shared,
    service: Service,
    snapshot: &crate::models::RadarrSettings,
) -> bool {
    let current = match service {
        Service::Radarr => c.settings.read().await,
        Service::Sonarr => c.sonarr.read().await,
        Service::Prowlarr => c.prowlarr.read().await,
        Service::Lidarr => c.lidarr.read().await,
        Service::Plex
        | Service::Quven
        | Service::Tdarr
        | Service::Gotify
        | Service::Seerr
        | Service::Rdt
        | Service::HomeAssistant => return false,
    };
    current.as_ref().is_some_and(|settings| {
        settings.url == snapshot.url && settings.api_key == snapshot.api_key
    })
}

/// Performs a guarded read-only ARR status probe with redacted Sentinel evidence.
pub(crate) async fn check(
    c: &Shared,
    service: Service,
    settings: Option<crate::models::RadarrSettings>,
) -> Value {
    let name = service.label();
    let Some(settings) = settings else {
        return json!({"check":name,"status":"SKIP","explanation":"Intégration non configurée"});
    };
    let stale = || json!({"check":name,"status":"SKIP","explanation":"Configuration modifiée"});
    if !current_settings_match(c, service, &settings).await {
        return stale();
    }
    let request = integration_response(c, &settings, service);
    let row = match tokio::time::timeout(CHECK_TIMEOUT, request).await {
        Ok(Ok(response)) => {
            let evidence = sentinel::observe(name, response).await;
            json!({"check":name,"status":"PASS","explanation":"Sonde de connexion réussie",
                "sentinel":evidence})
        }
        _ => json!({"check":name,"status":"FAIL","explanation":"Sonde échouée ou délai dépassé",
            "sentinel":sentinel::unavailable()}),
    };
    if !current_settings_match(c, service, &settings).await {
        return stale();
    }
    row
}

async fn integration_checks(c: &Shared) -> Vec<Value> {
    let mut checks = vec![json!({"check":"Vision","status":"PASS"})];
    for (service, settings) in [
        (Service::Radarr, c.settings.read().await.clone()),
        (Service::Sonarr, c.sonarr.read().await.clone()),
        (Service::Prowlarr, c.prowlarr.read().await.clone()),
        (Service::Lidarr, c.lidarr.read().await.clone()),
    ] {
        checks.push(check(c, service, settings).await);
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
            "/api/portainer/:environment/topology",
            get(portainer::operational::map),
        )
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
    async fn sentinel_binds_status_evidence_to_the_configured_product() {
        use axum::{routing::get, Router};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let app = Router::new()
            .route(
                "/api/v3/system/status",
                get(move || async move {
                    counter.fetch_add(1, Ordering::SeqCst);
                    Json(json!({"appName":"Radarr","version":"5.4.3.2",
                        "branch":"private-branch","appData":"/private/path"}))
                }),
            )
            .route(
                "/api/v1/system/status",
                get(|| async { Json(json!({"appName":"Lidarr","version":"private-token"})) }),
            );
        let (url, task) = crate::router_tests::test_server(app).await;
        let dir = std::env::temp_dir().join(format!("sentinel-{}", std::process::id()));
        let c = crate::router_tests::test_state(&dir);
        c.deezer.write().await.enabled = false;
        let settings = crate::models::RadarrSettings {
            url,
            api_key: "private-key".into(),
        };
        *c.settings.write().await = Some(settings.clone());
        *c.sonarr.write().await = Some(settings.clone());
        *c.lidarr.write().await = Some(settings);
        let report = validate(State(c)).await.0;
        task.abort();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let checks = &report["checks"];
        assert_eq!(checks[1]["status"], "PASS");
        let evidence = &checks[1]["sentinel"];
        assert_eq!(evidence["version"], "5.4.3.2");
        assert_eq!(evidence["source"], "arrSystemStatus");
        assert_eq!(evidence["credentialTransport"], "cleartextHttp");
        assert_eq!(evidence["certificateStatus"], "notApplicable");
        assert!(evidence["certificateExpiresAt"].is_null());
        assert_eq!(evidence["configurationRisk"], "review");
        assert_eq!(evidence["automaticAction"], false);
        assert!(evidence["observedAt"].as_u64().unwrap() > 0);
        assert_eq!(evidence["advisoryStatus"], "unknown");
        assert_eq!(checks[2]["sentinel"]["identity"], "mismatch");
        assert!(checks[2]["sentinel"]["version"].is_null());
        assert_eq!(checks[3]["status"], "SKIP");
        assert!(checks[4]["sentinel"]["version"].is_null());
        assert!(!report.to_string().contains("private"));
    }

    #[tokio::test]
    async fn removed_integrations_do_not_generate_sentinel_alert_evidence() {
        use axum::{routing::get, Router};
        let app = Router::new().route(
            "/api/v3/system/status",
            get(|| async { Json(json!({"appName":"Sonarr","version":"4.0.9.1000"})) }),
        );
        let (url, task) = crate::router_tests::test_server(app).await;
        let c = crate::router_tests::test_state(std::path::Path::new("/unused-test-config"));
        let previous = crate::models::RadarrSettings {
            url,
            api_key: "old-key".into(),
        };
        let row = check(&c, Service::Sonarr, Some(previous)).await;
        task.abort();
        assert_eq!(row["status"], "SKIP");
        assert!(row.get("sentinel").is_none());
    }

    #[tokio::test]
    async fn changed_integration_during_probe_discards_sentinel_evidence() {
        use axum::{routing::get, Router};
        let c = crate::router_tests::test_state(std::path::Path::new("/unused-test-config"));
        let state = c.clone();
        let app = Router::new().route(
            "/api/v3/system/status",
            get(move || {
                let state = state.clone();
                async move {
                    if let Some(settings) = state.sonarr.write().await.as_mut() {
                        settings.api_key = "replacement-key".into();
                    }
                    Json(json!({"appName":"Sonarr","version":"4.0.9.1000"}))
                }
            }),
        );
        let (url, task) = crate::router_tests::test_server(app).await;
        let previous = crate::models::RadarrSettings {
            url,
            api_key: "old-key".into(),
        };
        *c.sonarr.write().await = Some(previous.clone());
        let row = check(&c, Service::Sonarr, Some(previous)).await;
        task.abort();
        assert_eq!(row["status"], "SKIP");
        assert!(row.get("sentinel").is_none());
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
