//! Evidence for the administrator's existing ARR status requests.
use serde_json::{json, Value};
use std::time::Duration;

#[path = "sentinel_certificate.rs"]
mod certificate;

const MAX_STATUS_BYTES: usize = 64 * 1024;
const BODY_TIMEOUT: Duration = Duration::from_secs(1);

fn version(input: &str) -> Option<&str> {
    let valid = |part: &str| {
        !part.is_empty() && part.len() <= 9 && part.bytes().all(|b| b.is_ascii_digit())
    };
    let mut parts = input.split('.');
    ((3..=4).contains(&parts.clone().count()) && parts.all(valid)).then_some(input)
}

const CHECKED_ON: &str = "2026-12-22";

fn release(raw: &str) -> Option<[u32; 4]> {
    let mut parts = raw.split('.');
    let mut result = [0; 4];
    for part in &mut result {
        let field = parts.next()?;
        if field.len() > 1 && field.starts_with('0') {
            return None;
        }
        *part = field.parse().ok()?;
    }
    parts.next().is_none().then_some(result)
}

fn advisory(id: &str, fixed: &str, impact: &str) -> Value {
    json!({"id":id,"severity":"high","publishedOn":"2026-03-25","checkedOn":CHECKED_ON,
        "source":format!("https://github.com/Sonarr/Sonarr/security/advisories/{id}"),
        "fixedFrom":fixed,"impact":impact,"applicability":"versionRangeOnly",
        "recommendation":"reviewVendorPatchAndInstalledBuild","exploitabilityVerified":false})
}

fn compare(report: &mut Value, product: &str, observed: Option<&str>) {
    use std::cmp::Ordering;

    let Some(installed) = observed.and_then(release) else {
        return;
    };
    let latest = match product {
        "Radarr" => "7.1.2.11103",
        "Sonarr" => "4.0.20.3014",
        "Prowlarr" => "3.2.1.5871",
        _ => return,
    };
    let Some(reference) = release(latest) else {
        return;
    };
    let comparison = match installed.cmp(&reference) {
        Ordering::Less => "behindReference",
        Ordering::Equal => "sameAsReference",
        Ordering::Greater => "aheadOfReference",
    };
    report["currency"] = json!(comparison);
    report["reference"] = json!({"version":latest,"checkedOn":CHECKED_ON,
        "source":format!("https://github.com/{product}/{product}/releases/tag/v{latest}"),
        "live":false});
    if product != "Sonarr" || installed[0] != 4 {
        return;
    }
    let mut matches = Vec::new();
    if installed < [4, 0, 17, 2950] {
        matches.push(advisory(
            "GHSA-h393-v5hm-6h8f",
            "4.0.17.2950",
            "pathTraversal",
        ));
    }
    if installed < [4, 0, 16, 2942] {
        matches.push(advisory(
            "GHSA-h5qx-5hjf-7c9r",
            "4.0.16.2942",
            "authenticationBypass",
        ));
    }
    report["advisoryStatus"] = json!(if matches.is_empty() {
        "noMatchInSnapshot"
    } else {
        "review"
    });
    report["advisories"] = Value::Array(matches);
}

fn evidence(data: &Value, expected: &str, reached: bool) -> Value {
    let product = data["appName"].as_str().filter(|s| !s.trim().is_empty());
    let identity = match product {
        Some(name) if name.eq_ignore_ascii_case(expected) => "matched",
        Some(_) => "mismatch",
        None => "unknown",
    };
    let observed = data["version"]
        .as_str()
        .filter(|_| identity == "matched")
        .and_then(version);
    let mut report = json!({"source":"arrSystemStatus","observedAt":crate::security::session::now(),
        "identity":identity,"version":observed,"requestSucceeded":reached,
        "advisoryStatus":"unknown","certificateStatus":"unknown","currency":"unknown",
        "certificateExpiresAt":null,"credentialTransport":"unknown","configurationRisk":"unknown",
        "automaticAction":false,"readOnly":true,"advisories":[],"advisoryCoverageComplete":false});
    compare(&mut report, expected, observed);
    report
}

/// Records a failed probe without inferring an outage or a certificate failure.
pub(super) fn unavailable() -> Value {
    evidence(&Value::Null, "", false)
}

/// Projects selected response fields without changing the connection result.
pub(super) async fn observe(expected: &str, response: reqwest::Response) -> Value {
    let cleartext = response.url().scheme() == "http";
    let https = response.url().scheme() == "https";
    let expires_at = response
        .extensions()
        .get::<reqwest::tls::TlsInfo>()
        .and_then(reqwest::tls::TlsInfo::peer_certificate)
        .and_then(certificate::expires_at);
    let invalid = || crate::error(axum::http::StatusCode::BAD_GATEWAY, "État ARR illisible");
    let body = crate::http::bounded_body(response, MAX_STATUS_BYTES, invalid, invalid);
    let data = match tokio::time::timeout(BODY_TIMEOUT, body).await {
        Ok(Ok(bytes)) => serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        _ => Value::Null,
    };
    let mut report = evidence(&data, expected, true);
    if cleartext {
        report["credentialTransport"] = json!("cleartextHttp");
        report["configurationRisk"] = json!("review");
        report["certificateStatus"] = json!("notApplicable");
        report["configurationRecommendation"] = json!("reviewTrustedHttps");
    } else if https {
        report["credentialTransport"] = json!("validatedHttps");
        if let Some(expires_at) = expires_at {
            report["certificateExpiresAt"] = json!(expires_at);
            report["certificateStatus"] = json!(certificate::status(
                crate::security::session::now(),
                expires_at
            ));
            report["certificateSource"] = json!("validatedPeerLeaf");
        }
    }
    report
}

#[test]
fn ambiguous_version_labels_are_unavailable() {
    for label in ["latest", "1.2", "1.2.3-beta", "1.2.3.4.5", "1.2.3/private"] {
        assert!(version(label).is_none());
    }
    let missing = evidence(&json!({"version":"1.2.3"}), "Sonarr", true);
    assert!(missing["version"].is_null());
    assert_eq!(unavailable()["requestSucceeded"], false);
}

#[test]
fn dated_advisories_require_identity_and_use_numeric_patch_boundaries() {
    let observe = |product: &str, version: &str| {
        let data = json!({"appName":product,"version":version});
        evidence(&data, product, true)
    };
    let report = observe("Sonarr", "4.0.9.1000");
    assert_eq!(report["advisories"].as_array().map(Vec::len), Some(2));
    assert_eq!(report["currency"], "behindReference");
    assert_eq!(report["reference"]["checkedOn"], "2026-12-22");
    assert_eq!(report["advisoryStatus"], "review");
    assert_eq!(report["automaticAction"], false);
    let first = observe("Sonarr", "4.0.16.2942");
    assert_eq!(first["advisories"].as_array().map(Vec::len), Some(1));
    assert_eq!(first["advisories"][0]["id"], "GHSA-h393-v5hm-6h8f");
    assert_eq!(first["advisories"][0]["severity"], "high");
    assert_eq!(first["advisories"][0]["publishedOn"], "2026-03-25");
    let fixed = observe("Sonarr", "4.0.17.2950");
    assert_eq!(fixed["advisories"], json!([]));
    assert_eq!(fixed["advisoryStatus"], "noMatchInSnapshot");
    let same = observe("Sonarr", "4.0.20.3014");
    assert_eq!(same["currency"], "sameAsReference");
    let ahead = observe("Sonarr", "4.0.100.1");
    assert_eq!(ahead["currency"], "aheadOfReference");
    for version in ["4.0.16", "04.0.16.2", "latest", "4.0.16.1-rc1"] {
        let result = observe("Sonarr", version);
        assert_eq!(result["currency"], "unknown");
        assert_eq!(result["advisoryStatus"], "unknown");
    }
    let raw = json!({"appName":"Radarr","version":"4.0.9.1000"});
    let mismatch = evidence(&raw, "Sonarr", true);
    assert_eq!(mismatch["advisoryStatus"], "unknown");
    assert!(mismatch["reference"].is_null());
    let other = observe("Radarr", "4.0.9.1000");
    assert_eq!(other["advisoryStatus"], "unknown");
    assert_eq!(other["advisories"], json!([]));
}
