//! Optional Sentinel notifications, independent of media import sources.
use super::super::{
    post_message,
    preferences::{preferences_file, NotificationPreferences},
};
use crate::{
    app::diagnostics::{check, current_settings_match},
    models::RadarrSettings,
    notification_delivery::DeliveryOutcome,
    storage::json_file::JsonFile,
    Service, Shared,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const STATE_FILE: &str = "gotify-sentinel-incidents.json";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Incident {
    signature: String,
    outcome: DeliveryOutcome,
}

type Incidents = BTreeMap<String, Incident>;

fn file(c: &Shared) -> JsonFile<Incidents> {
    JsonFile::new(c.gotify_file.with_file_name(STATE_FILE))
}

fn enabled(prefs: &NotificationPreferences) -> bool {
    prefs.enabled && prefs.delivery_enabled && prefs.sentinel_alerts && prefs.validate().is_ok()
}

/// Summarizes retained incidents without mutating reservations or probing providers.
pub(super) async fn report(c: &Shared, prefs: &NotificationPreferences) -> Value {
    let mut result = json!({"enabled":enabled(prefs),"readOnly":true,
        "scope":"retainedIncidents","deviceDeliveryVerified":false,
        "available":false,"serverAccepted":null,"uncertain":null,"failed":null,"pending":null});
    let Ok(incidents) = file(c).load_or_default().await else {
        return result;
    };
    let mut accepted = 0;
    let mut uncertain = 0;
    let mut failed = 0;
    let mut pending = 0;
    for incident in incidents.values() {
        match incident.outcome {
            DeliveryOutcome::Confirmed => accepted += 1,
            DeliveryOutcome::Sending | DeliveryOutcome::Uncertain => uncertain += 1,
            DeliveryOutcome::Failed => failed += 1,
            DeliveryOutcome::Pending => pending += 1,
        }
    }
    result["available"] = json!(true);
    result["serverAccepted"] = json!(accepted);
    result["uncertain"] = json!(uncertain);
    result["failed"] = json!(failed);
    result["pending"] = json!(pending);
    result
}

async fn active(c: &Shared, expected: &NotificationPreferences) -> Result<bool, &'static str> {
    let _guard = c.notification_preferences_lock.lock().await;
    let current = preferences_file(c)
        .load_or_default()
        .await
        .map_err(|_| "Sentinel preferences unavailable")?;
    Ok(current == *expected && enabled(&current))
}

async fn persist(c: &Shared, incidents: &Incidents) -> Result<(), &'static str> {
    if let Some(parent) = c.gotify_file.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|_| "Sentinel directory unavailable")?;
    }
    file(c)
        .save(incidents)
        .await
        .map_err(|_| "Sentinel incident save failed")
}

struct Alert {
    signature: String,
    body: String,
}

fn version_alert(name: &str, evidence: &Value, language: &str) -> Option<Alert> {
    if evidence["identity"] != "matched" {
        return None;
    }
    let review = evidence["advisoryStatus"] == "review";
    if !review && evidence["currency"] != "behindReference" {
        return None;
    }
    let version = evidence["version"].as_str()?;
    let reference = evidence["reference"]["version"].as_str()?;
    let date = evidence["reference"]["checkedOn"].as_str()?;
    let ids = evidence["advisories"]
        .as_array()?
        .iter()
        .filter_map(|advisory| advisory["id"].as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let signature = format!("{version}:{reference}:{ids}");
    let reason = crate::i18n::translate(
        language,
        if review {
            "sentinel.alert.review"
        } else {
            "sentinel.alert.version"
        },
    );
    let reference_label = crate::i18n::translate(language, "sentinel.alert.reference");
    let mut body = format!("{name} · {version}\n{reason}\n{reference_label}: {reference} ({date})");
    if !ids.is_empty() {
        body.push_str(&format!("\n{ids}"));
    }
    Some(Alert { signature, body })
}

// Unknown evidence must not clear a retained incident.
fn security_alert(name: &str, evidence: &Value, language: &str) -> Option<Alert> {
    if evidence["identity"] != "matched" || evidence["requestSucceeded"] != true {
        return None;
    }
    let (signature, key) = if evidence["credentialTransport"] == "cleartextHttp" {
        ("cleartextHttp".into(), "sentinel.alert.http")
    } else if evidence["credentialTransport"] == "validatedHttps"
        && evidence["certificateSource"] == "validatedPeerLeaf"
    {
        let expiry = evidence["certificateExpiresAt"].as_u64()?;
        let key = match evidence["certificateStatus"].as_str()? {
            "expiringSoon" => "sentinel.alert.expiring",
            "expired" => "sentinel.alert.expired",
            _ => return None,
        };
        (format!("certificate:{expiry}:{key}"), key)
    } else {
        return None;
    };
    let detail = crate::i18n::translate(language, key);
    Some(Alert {
        signature,
        body: format!("{name}\n{detail}"),
    })
}

fn security_recovered(evidence: &Value) -> bool {
    evidence["identity"] == "matched"
        && evidence["requestSucceeded"] == true
        && evidence["credentialTransport"] == "validatedHttps"
        && evidence["certificateSource"] == "validatedPeerLeaf"
        && evidence["certificateExpiresAt"].as_u64().is_some()
        && evidence["certificateStatus"] == "validBeyondWindow"
}

async fn deliver(
    c: &Shared,
    preferences: &NotificationPreferences,
    incidents: &mut Incidents,
    key: String,
    alert: Alert,
    language: &str,
) -> Result<(), &'static str> {
    if incidents
        .get(&key)
        .is_some_and(|incident| incident.signature == alert.signature)
    {
        return Ok(());
    }
    if !active(c, preferences).await? || c.gotify.read().await.is_none() {
        return Ok(());
    }
    incidents.insert(
        key.clone(),
        Incident {
            signature: alert.signature,
            outcome: DeliveryOutcome::Sending,
        },
    );
    // A durable reservation must precede the only attempted external write.
    persist(c, incidents).await?;
    let outcome = if active(c, preferences).await? {
        let title = crate::i18n::translate(language, "sentinel.alert.title");
        if post_message(c, &title, &alert.body, preferences.priority)
            .await
            .is_ok()
        {
            DeliveryOutcome::Confirmed
        } else {
            DeliveryOutcome::Uncertain
        }
    } else {
        DeliveryOutcome::Failed
    };
    if let Some(incident) = incidents.get_mut(&key) {
        incident.outcome = outcome;
    }
    persist(c, incidents).await
}

async fn inspect(
    c: &Shared,
    preferences: &NotificationPreferences,
    incidents: &mut Incidents,
    service: Service,
    settings: RadarrSettings,
    language: &str,
) -> Result<(), &'static str> {
    if !active(c, preferences).await? {
        return Ok(());
    }
    let row = check(c, service, Some(settings.clone())).await;
    if !current_settings_match(c, service, &settings).await || !active(c, preferences).await? {
        return Ok(());
    }
    let evidence = &row["sentinel"];
    let name = row["check"]
        .as_str()
        .ok_or("Sentinel identity unavailable")?;
    let probe_key = format!("{name}:probe");
    let version_key = format!("{name}:version");
    if row["status"] == "FAIL" && evidence["requestSucceeded"] == false {
        let detail = crate::i18n::translate(language, "sentinel.alert.probe");
        return deliver(
            c,
            preferences,
            incidents,
            probe_key,
            Alert {
                signature: "failedProbe".into(),
                body: format!("{name}\n{detail}"),
            },
            language,
        )
        .await;
    }
    if evidence["identity"] != "matched" {
        return Ok(());
    }
    if incidents.remove(&probe_key).is_some() {
        persist(c, incidents).await?;
    }
    if let Some(alert) = version_alert(name, evidence, language) {
        deliver(c, preferences, incidents, version_key, alert, language).await?;
    } else if matches!(
        evidence["currency"].as_str(),
        Some("sameAsReference" | "aheadOfReference")
    ) && incidents.remove(&version_key).is_some()
    {
        persist(c, incidents).await?;
    }
    let security_key = format!("{name}:transport");
    if let Some(alert) = security_alert(name, evidence, language) {
        deliver(c, preferences, incidents, security_key, alert, language).await?;
    } else if security_recovered(evidence) && incidents.remove(&security_key).is_some() {
        persist(c, incidents).await?;
    }
    Ok(())
}

/// Runs only from the single scheduled Gotify collector, never from diagnostic GETs.
pub(super) async fn scan(
    c: &Shared,
    preferences: &NotificationPreferences,
) -> Result<(), &'static str> {
    if !preferences.sentinel_alerts
        || !active(c, preferences).await?
        || c.gotify.read().await.is_none()
    {
        return Ok(());
    }
    let mut incidents = file(c)
        .load_or_default()
        .await
        .map_err(|_| "Sentinel incidents unavailable")?;
    let mut interrupted = false;
    for incident in incidents.values_mut() {
        if incident.outcome == DeliveryOutcome::Sending {
            incident.outcome = DeliveryOutcome::Uncertain;
            interrupted = true;
        }
    }
    if interrupted {
        persist(c, &incidents).await?;
    }
    let language = crate::i18n::notification_language(c).await;
    for (service, settings) in [
        (Service::Radarr, c.settings.read().await.clone()),
        (Service::Sonarr, c.sonarr.read().await.clone()),
        (Service::Prowlarr, c.prowlarr.read().await.clone()),
        (Service::Lidarr, c.lidarr.read().await.clone()),
    ] {
        if let Some(settings) = settings {
            inspect(c, preferences, &mut incidents, service, settings, &language).await?;
        }
    }
    inspect_nas(c, preferences, &mut incidents, &language).await
}

async fn inspect_nas(
    c: &Shared,
    preferences: &NotificationPreferences,
    incidents: &mut Incidents,
    language: &str,
) -> Result<(), &'static str> {
    use crate::downloads::nas_monitor::{capacity_evidence, CapacityEvidence};

    for (name, evidence) in capacity_evidence(c, crate::now()).await {
        if !active(c, preferences).await? {
            break;
        }
        let current = capacity_evidence(c, crate::now()).await;
        if !current.contains(&(name, evidence.clone())) {
            continue;
        }
        let key = format!("{name}:capacity");
        match evidence {
            CapacityEvidence::Low(binding, threshold) => {
                let detail = crate::i18n::translate(language, "sentinel.alert.nasCapacity")
                    .replace("{threshold}", &threshold.to_string());
                deliver(
                    c,
                    preferences,
                    incidents,
                    key,
                    Alert {
                        signature: format!("lowCapacity:{binding}"),
                        body: format!("{name}\n{detail}"),
                    },
                    language,
                )
                .await?;
            }
            CapacityEvidence::Healthy(_, _) => {
                if incidents.remove(&key).is_some() {
                    persist(c, incidents).await?;
                }
            }
            CapacityEvidence::Unknown => {}
        }
    }
    Ok(())
}

#[test]
fn transport_alerts_require_observed_evidence_and_known_recovery() {
    let mut evidence = json!({"identity":"matched","requestSucceeded":true,
        "credentialTransport":"validatedHttps","certificateSource":"validatedPeerLeaf",
        "certificateStatus":"expiringSoon","certificateExpiresAt":1801398896});
    let warning = security_alert("Sonarr", &evidence, "en").unwrap();
    assert!(warning.body.contains("30 days"));
    assert!(!security_recovered(&evidence));
    assert_eq!(
        warning.signature,
        security_alert("Sonarr", &evidence, "fr").unwrap().signature
    );
    evidence["certificateStatus"] = json!("expired");
    assert_ne!(
        warning.signature,
        security_alert("Sonarr", &evidence, "en").unwrap().signature
    );
    evidence["certificateStatus"] = json!("validBeyondWindow");
    assert!(security_alert("Sonarr", &evidence, "en").is_none());
    assert!(security_recovered(&evidence));
    evidence["certificateExpiresAt"] = Value::Null;
    assert!(!security_recovered(&evidence));
    evidence["certificateStatus"] = json!("expiringSoon");
    assert!(security_alert("Sonarr", &evidence, "en").is_none());
    evidence["credentialTransport"] = json!("cleartextHttp");
    let cleartext = security_alert("Sonarr", &evidence, "en").unwrap();
    assert!(cleartext.body.contains("HTTP"));
    assert!(!security_recovered(&evidence));
    evidence["identity"] = json!("mismatch");
    assert!(security_alert("Sonarr", &evidence, "en").is_none());
    evidence["identity"] = json!("matched");
    evidence["requestSucceeded"] = json!(false);
    assert!(security_alert("Sonarr", &evidence, "en").is_none());
}
