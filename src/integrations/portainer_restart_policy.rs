//! Historical receipt bindings and read-only risk classification.
use super::*;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

const POLICY: SettingsFile = SettingsFile {
    filename: "portainer-restart-policy.enc",
    purpose: b"portainer-restart-policy",
};

const DELEGATION: SettingsFile = SettingsFile {
    filename: "portainer-delegation.enc",
    purpose: b"portainer-delegation",
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub(super) enum NetworkConsent {
    Hosts,
    Resolver,
    Both,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Target {
    pub(super) environment: u64,
    pub(super) container_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) confirm_network_risk: Option<NetworkConsent>,
}

impl Target {
    fn valid(&self) -> bool {
        self.environment > 0 && valid_container_id(&self.container_id)
    }
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    binding: String,
    allowed: Vec<Target>,
}

fn binding(settings: &Settings) -> String {
    let identity = json!([settings.url, settings.api_key]);
    crate::security::crypto::lower_hex(&Sha256::digest(identity.to_string().as_bytes()))
}

fn valid_targets(targets: &[Target]) -> bool {
    targets.len() <= 100
        && targets.iter().all(Target::valid)
        && targets
            .iter()
            .map(|t| (t.environment, &t.container_id))
            .collect::<HashSet<_>>()
            .len()
            == targets.len()
}

pub(super) async fn load_for(c: &Shared, settings: &Settings, delegated: bool) -> Option<Policy> {
    let store = if delegated { DELEGATION } else { POLICY };
    let policy = store.load::<Policy>(c).await.ok()??;
    (policy.binding == binding(settings) && valid_targets(&policy.allowed)).then_some(policy)
}

pub(super) fn revision(c: &Shared, settings: &Settings, policy: Option<&Policy>) -> Option<String> {
    let key = crate::security::crypto::derive_subkey(
        c.access_token.as_deref()?,
        b"portainer-policy-revision",
    )?;
    let mut mac = <Hmac<Sha256> as hmac::KeyInit>::new_from_slice(&key).ok()?;
    mac.update(json!([settings, policy]).to_string().as_bytes());
    Some(crate::security::crypto::lower_hex(
        &mac.finalize().into_bytes(),
    ))
}

pub(super) async fn retired() -> ApiError {
    (
        StatusCode::GONE,
        Json(json!({"error":"Politique Portainer retirée","executionAllowed":false})),
    )
}

fn protected_name(value: &str) -> bool {
    let text = value.to_ascii_lowercase();
    [
        "portainer",
        "arrmanager",
        "vision",
        "cloudflared",
        "nginx",
        "traefik",
        "caddy",
        "dockerd",
        "dind",
        "docker-proxy",
        "docker-socket",
        "watchtower",
        "postgres",
        "mariadb",
        "mysql",
        "redis",
        "vault",
    ]
    .iter()
    .any(|token| text.contains(*token))
        || text.trim_start_matches('/').starts_with("docker")
        || text.contains("docker.sock")
}

fn protected_image(image: &str) -> bool {
    let leaf = image.rsplit('/').next().unwrap_or_default();
    let repository = leaf.split([':', '@']).next().unwrap_or_default();
    repository.is_empty() || protected_name(repository)
}

fn sensitive_path(path: &str) -> bool {
    let normalized = path.replace('\\', "/").to_ascii_lowercase();
    if !normalized.starts_with('/') || normalized.contains("//") || normalized.contains("/./") {
        return true;
    }
    let value = normalized.trim_end_matches('/');
    value.is_empty()
        || matches!(value, "/var" | "/var/lib")
        || value.ends_with(".sock")
        || value.contains("/../")
        || value.ends_with("/..")
        || [
            "/proc",
            "/sys",
            "/dev",
            "/run",
            "/var/run",
            "/etc",
            "/var/lib/docker",
            "/var/lib/containerd",
            "/root",
        ]
        .iter()
        .any(|root| value == *root || value.starts_with(&format!("{root}/")))
}

// Require explicit negative evidence for privileged mode and inspect all mount endpoints.
fn critical_reason(item: &Container, raw: &Value) -> Option<&'static str> {
    if raw["Id"].as_str() != Some(item.id.as_str())
        || item.names.is_empty()
        || item.image.is_empty()
        || raw["Name"].as_str().is_none_or(str::is_empty)
        || raw["Config"]["Image"].as_str().is_none_or(str::is_empty)
    {
        return Some("inspectionIncomplete");
    }
    if item.names.iter().any(|name| protected_name(name))
        || protected_image(&item.image)
        || raw["Name"].as_str().is_some_and(protected_name)
        || raw["Config"]["Image"].as_str().is_some_and(protected_image)
    {
        return Some("protectedInfrastructure");
    }
    let same_name = item.names.iter().any(|name| raw["Name"] == *name);
    if !same_name || raw["Config"]["Image"] != item.image {
        return Some("identityMismatch");
    }
    let host = &raw["HostConfig"];
    match host["Privileged"].as_bool() {
        Some(true) => return Some("privilegedContainer"),
        Some(false) => {}
        None => return Some("inspectionIncomplete"),
    }
    match host["PidMode"].as_str() {
        Some("") | Some("private") => {}
        Some(_) => return Some("sharedPidNamespace"),
        None => return Some("inspectionIncomplete"),
    }
    if !host["CapAdd"].is_null() {
        let Some(caps) = host["CapAdd"].as_array() else {
            return Some("inspectionIncomplete");
        };
        for cap in caps {
            let Some(name) = cap.as_str() else {
                return Some("inspectionIncomplete");
            };
            let name = name.to_ascii_uppercase();
            match name.strip_prefix("CAP_").unwrap_or(&name) {
                "CHOWN" | "SETUID" | "SETGID" | "NET_BIND_SERVICE" => {}
                _ => return Some("elevatedCapabilities"),
            }
        }
    }
    let Some(mounts) = raw["Mounts"].as_array() else {
        return Some("inspectionIncomplete");
    };
    let mut hosts = false;
    let mut resolver = false;
    for mount in mounts {
        if mount["RW"] == false && mount["Source"] == mount["Destination"] {
            match mount["Source"].as_str() {
                Some("/etc/hosts") => {
                    hosts = true;
                    continue;
                }
                Some("/etc/resolv.conf") => {
                    resolver = true;
                    continue;
                }
                Some("/etc/localtime" | "/etc/timezone") => continue,
                _ => {}
            }
        }
        for field in ["Source", "Destination"] {
            let Some(path) = mount[field].as_str() else {
                return Some("inspectionIncomplete");
            };
            if sensitive_path(path) {
                return Some("sensitiveMount");
            }
        }
    }
    match (hosts, resolver) {
        (true, true) => Some("networkBoth"),
        (true, false) => Some("networkHosts"),
        (false, true) => Some("networkResolver"),
        (false, false) => None,
    }
}

pub(super) fn preflight(
    policy: Option<&Policy>,
    target: &Target,
    item: &Container,
    raw: &Value,
) -> Value {
    let risk = if !target.valid() || target.container_id != item.id {
        Some("identityMismatch")
    } else {
        critical_reason(item, raw)
    };
    let network = match risk {
        Some("networkBoth") => Some(NetworkConsent::Both),
        Some("networkHosts") => Some(NetworkConsent::Hosts),
        Some("networkResolver") => Some(NetworkConsent::Resolver),
        _ => None,
    };
    let mut exact = target.clone();
    exact.confirm_network_risk = network;
    let allowed = policy.is_some_and(|p| p.allowed.contains(&exact));
    let reason = if network.is_some() {
        (!allowed).then_some("notExplicitlyAllowed")
    } else {
        risk.or((!allowed).then_some("notExplicitlyAllowed"))
    };
    let level = match risk {
        None => "standard",
        Some("inspectionIncomplete" | "identityMismatch") => "unknown",
        Some(_) if network.is_some() => "sensitive",
        Some(_) => "critical",
    };
    json!({"environment":target.environment,"containerId":target.container_id,
        "networkRisk":network,"riskLevel":level,"riskReason":risk,"authorized":allowed,
        "reviewEligible":reason.is_none(),"blockedReason":reason,
        "requiresHumanApproval":true,"executionAllowed":false,"readOnly":true})
}

#[cfg(test)]
#[path = "portainer_restart_policy_tests.rs"]
mod tests;
