use crate::Shared;
use axum::{extract::State, Json};
use serde_json::{json, Value};
use std::time::Duration;

/// Seerr reports are strictly read-only; a successful connection does not
/// establish the availability of any particular film or television series.
fn check(name: &str, status: &str, explanation: &str) -> Value {
    json!({"check":name,"status":status,"explanation":explanation})
}

pub(super) fn project(configured: bool, gateway: &Value) -> Value {
    let identity = gateway["id"].as_u64().is_some_and(|id| id > 0);
    let reason = if !configured {
        "not_configured"
    } else if identity {
        "identity_resolved"
    } else {
        "identity_missing"
    };
    let status = if !configured {
        "SKIP"
    } else if identity {
        "PASS"
    } else {
        "WARN"
    };
    let [full, confirmation, unknown] = crate::seerr::diagnostic_guards();
    let guard_status = |passed| if passed { "PASS" } else { "FAIL" };
    json!({
        "schemaVersion":1,
        "mode":"read-only",
        "component":"Seerr Request Safety",
        "checks":[
            check(
                "Seerr authenticated account",
                status,
                "La connexion et l'identite du compte sont verifiees sans requete de media."
            ),
            check(
                "Media availability",
                "SKIP",
                "Verification par titre exact uniquement. Si mediaInfo est absent, controle complet des demandes et du registre des medias obligatoire ; une couverture incomplete bloque."
            ),
            check(
                "Full-series request enforcement",
                guard_status(full),
                "Simulation locale du corps de requete complet, sans envoi."
            ),
            check(
                "Human confirmation required",
                guard_status(confirmation),
                "Simulation locale : confirmation absente, valide et compte different."
            ),
            check(
                "Existing request detection",
                "SKIP",
                "Une absence de demande ne peut etre etablie sans titre cible et couverture complete."
            ),
            check("Unknown availability guard", guard_status(unknown), "Simulation locale : mediaInfo absent n’autorise pas une demande sans verification complementaire complete ; aucun titre reel teste.")
        ],
        "accountIdentityResolved":identity,
        "accountProbeReason":reason,
        "availabilityTested":false,
        "requestRegistryCoverage":"not_tested_without_target",
        "mediaRegistryCoverage":"not_tested_without_target",
        "requestSubmitted":false,
        "notes":"PASS des simulations locales ne prouve ni la disponibilite d’un titre reel ni l’exhaustivite des registres Seerr ; aucun envoi effectue."
    })
}

/// Uses only the existing authenticated Seerr account endpoint.
pub(crate) async fn run(State(config): State<Shared>) -> Json<Value> {
    let configured = config.seerr.read().await.is_some();
    if !configured {
        return Json(project(false, &Value::Null));
    }
    let report =
        tokio::time::timeout(Duration::from_secs(8), crate::seerr::account(State(config))).await;
    let (account, failure) = match report {
        Ok(Ok(Json(value))) => (value, None),
        Ok(Err(_)) => (Value::Null, Some("account_request_failed")),
        Err(_) => (Value::Null, Some("account_timeout")),
    };
    let mut result = project(true, &account);
    if let Some(reason) = failure {
        result["accountProbeReason"] = json!(reason);
    }
    Json(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_media_does_not_become_a_successful_availability_probe() {
        let report = project(true, &json!({"id": 2, "api_key":"SECRET"}));
        assert_eq!(report["checks"][0]["status"], "PASS");
        assert_eq!(report["checks"][1]["status"], "SKIP");
        assert_eq!(report["checks"][4]["status"], "SKIP");
        assert_eq!(report["requestSubmitted"], false);
        assert_eq!(
            report["requestRegistryCoverage"],
            "not_tested_without_target"
        );
        assert_eq!(report["mediaRegistryCoverage"], "not_tested_without_target");
        assert!(!report.to_string().contains("SECRET"));
        assert!(report["checks"][1]["explanation"]
            .as_str()
            .unwrap()
            .contains("registre des medias"));
        assert!(report["checks"][5]["explanation"]
            .as_str()
            .unwrap()
            .contains("verification complementaire"));
    }

    #[test]
    fn unresolved_identity_is_distinct_from_untested_registry() {
        let report = project(true, &json!({"id": 0}));
        assert_eq!(report["checks"][0]["status"], "WARN");
        assert_eq!(report["accountProbeReason"], "identity_missing");
        assert_eq!(report["checks"][4]["status"], "SKIP");
        assert_eq!(report["requestSubmitted"], false);
    }

    #[test]
    fn unconfigured_seerr_never_reports_available_media() {
        let report = project(false, &Value::Null);
        assert_eq!(report["checks"][0]["status"], "SKIP");
        assert_eq!(report["checks"][1]["status"], "SKIP");
    }
}
